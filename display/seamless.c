// xnuwin-display's seamless mode: each macOS window as a window of its own on the Windows desktop, instead of the
// whole screen in one window. WindowServer still composites everything into the framebuffer; xnuwin-winlist
// (display/winlist.c, a macOS program) writes WindowServer's list of on-screen windows to a file, and here each
// one gets a borderless Windows window at the same place, showing that rectangle of the framebuffer. macOS has
// already drawn overlapping windows over each other, so mirroring the stacking order is enough.
// Mouse and keys go into the same input ring as the full-screen window's, at framebuffer coordinates (the
// framebuffer's top left is the primary monitor's). The desktop picture, Finder's desktop icons and anything
// else below layer 0 is left out, so the Windows desktop shows through; so is the cursor's layer (macOS draws
// its cursor into the framebuffer too, so over a macOS window that is the one that shows, and Windows' is hidden).
// The menu bar is not across the top of the Windows screen but a strip on the front app's window, as wide as the app's
// menus are, and only while a Mac window has the keyboard. Its menus open under it: they are shown as far beside the place
// where macOS drew them as the strip is, and what they cover in the framebuffer stays as it was in the other windows' pictures.
// An app's windows carry its icon (xnuwin-winlist writes it, xnuwin-icons/<pid>.ico next to the list) and an
// AppUserModelID of their own, so the taskbar shows each app as itself, not as xnuwin-display.
#define _WIN32_WINNT 0x0A00                 // GetDpiForWindow
#define WIN32_LEAN_AND_MEAN
#define COBJMACROS
#include <windows.h>
#include <propsys.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "../common/display.h"
#include "seamless.h"

#define MAXW 64
typedef struct { int id, layer, x, y, w, h, pid; char owner[128]; } mwin;
typedef struct { int id; HWND hw; int layer, x, y, w, h, rounded, pid, iconed, ox, oy; } proxy;   // x, y: where macOS has it; ox, oy: how far beside it Windows shows it
typedef struct { int pid; char owner[128]; HICON big, small; } appicon;

static WCHAR list_path[MAX_PATH];
static FILETIME list_time;
static xwd_header *hdr;
static uint8_t *view;
static seamless_push_fn push;
static proxy px[MAXW];
static int npx;
static ATOM cls;
static WCHAR icon_dir[MAX_PATH];
static appicon icons[MAXW];
static int nicons;

// the app's icon, as xnuwin-winlist wrote it (none yet: NULLs, and asked again with the next list)
static appicon *icon_of(int pid, const char *owner, HWND h) {
    appicon *a = NULL;
    for (int i = 0; i < nicons; i++) if (icons[i].pid == pid) a = &icons[i];
    if (a && strcmp(a->owner, owner)) {                // the pid is another program's now
        if (a->big) DestroyIcon(a->big);
        if (a->small) DestroyIcon(a->small);
        a->big = a->small = NULL;
    }
    if (!a) {
        if (nicons == MAXW) { if (icons[0].big) DestroyIcon(icons[0].big); if (icons[0].small) DestroyIcon(icons[0].small); icons[0] = icons[--nicons]; }
        a = &icons[nicons++];
        a->big = a->small = NULL;
    }
    a->pid = pid;
    snprintf(a->owner, sizeof a->owner, "%s", owner);
    if (!a->big) {
        WCHAR f[MAX_PATH];
        _snwprintf(f, MAX_PATH, L"%ls/%d.ico", icon_dir, pid);
        f[MAX_PATH - 1] = 0;
        UINT dpi = GetDpiForWindow(h);
        int big = GetSystemMetricsForDpi(SM_CXICON, dpi), small = GetSystemMetricsForDpi(SM_CXSMICON, dpi);
        a->big = (HICON)LoadImageW(NULL, f, IMAGE_ICON, big, big, LR_LOADFROMFILE);
        a->small = a->big ? (HICON)LoadImageW(NULL, f, IMAGE_ICON, small, small, LR_LOADFROMFILE) : NULL;
    }
    return a;
}

// the taskbar's identity for an app's windows: "xnuwin.<owner name>", so its windows group as that app, apart from
// other apps' (all are xnuwin-display's windows) and with its icon. Its name ("Safari - 1 running window", not
// "xnuwin-display.exe") is the relaunch display name, which Windows takes only with a relaunch command; a pinned
// button can't start a macOS app yet, so pinning is turned off and the command is only this program.
static void set_app_id(HWND h, const char *owner) {
    static HRESULT (WINAPI *get_store)(HWND, REFIID, void **);
    if (!get_store) {
        HMODULE sh = LoadLibraryW(L"shell32.dll");
        get_store = sh ? (void *)GetProcAddress(sh, "SHGetPropertyStoreForWindow") : NULL;
        if (!get_store) return;
    }
    static const GUID iid_store = { 0x886d8eeb, 0x8cf2, 0x4446, { 0x8d, 0x02, 0xcd, 0xba, 0x1d, 0xbd, 0xcf, 0x99 } };
    static const PROPERTYKEY key_id = { { 0x9F4C2855, 0x9F79, 0x4B39, { 0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3 } }, 5 };
    WCHAR id[128] = L"xnuwin.";
    int n = 7;
    for (const char *c = owner; *c && n < 127; c++)   // letters and digits (an AppUserModelID has no spaces)
        if ((*c >= 'A' && *c <= 'Z') || (*c >= 'a' && *c <= 'z') || (*c >= '0' && *c <= '9')) id[n++] = (WCHAR)*c;
    id[n] = 0;
    static const PROPERTYKEY key_cmd  = { { 0x9F4C2855, 0x9F79, 0x4B39, { 0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3 } }, 2 };
    static const PROPERTYKEY key_name = { { 0x9F4C2855, 0x9F79, 0x4B39, { 0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3 } }, 4 };
    static const PROPERTYKEY key_nopin = { { 0x9F4C2855, 0x9F79, 0x4B39, { 0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3 } }, 9 };
    WCHAR name[128], cmd[MAX_PATH + 2];
    if (!MultiByteToWideChar(CP_UTF8, 0, owner, -1, name, 128)) name[0] = 0;
    cmd[0] = L'"';
    DWORD k = GetModuleFileNameW(NULL, cmd + 1, MAX_PATH);
    cmd[k + 1] = L'"'; cmd[k + 2] = 0;
    IPropertyStore *ps = NULL;
    if (FAILED(get_store(h, &iid_store, (void **)&ps)) || !ps) return;
    PROPVARIANT v;
    memset(&v, 0, sizeof v);
    if (name[0]) {
        v.vt = VT_LPWSTR; v.pwszVal = cmd;   IPropertyStore_SetValue(ps, &key_cmd, &v);
        v.vt = VT_LPWSTR; v.pwszVal = name;  IPropertyStore_SetValue(ps, &key_name, &v);
        memset(&v, 0, sizeof v);
        v.vt = VT_BOOL; v.boolVal = VARIANT_TRUE; IPropertyStore_SetValue(ps, &key_nopin, &v);
        memset(&v, 0, sizeof v);
    }
    v.vt = VT_LPWSTR; v.pwszVal = id;
    IPropertyStore_SetValue(ps, &key_id, &v);
    IPropertyStore_Commit(ps);
    IPropertyStore_Release(ps);
}

// ---- what Windows asks of a Mac window: xnuwin-winlist reads it from xnuwin-front, next to the list, and does it ----
static WCHAR front_path[MAX_PATH], min_path[MAX_PATH];
static int front_id;                                    // the Mac window in front, by the last list
static char min_ask[96]; static HWND min_hw; static ULONGLONG min_at;   // was that click on the yellow button? (xnuwin-min says so)
static void ask(const proxy *q, int what, int x, int y) {   // 0: to the front, 1: its close button pressed, 2: a click there
    char s[96]; DWORD n = (DWORD)snprintf(s, sizeof s, what == 2 ? "%d %d %llu %d %d %d\n" : "%d %d %llu %d\n", q->id, q->pid, (unsigned long long)GetTickCount64(), what, x, y), w;
    if (what == 2) { memcpy(min_ask, s, sizeof s); min_hw = q->hw; min_at = GetTickCount64(); }
    HANDLE f = CreateFileW(front_path, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, CREATE_ALWAYS, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return;
    WriteFile(f, s, n, &w, NULL); CloseHandle(f);
}
static void press(uint32_t sc, int down) { push(XWD_EV_KEY, sc, 0, 0, 0, 0, (uint32_t)down); }

// ---- a window dragged by its title bar ----
// macOS moves it in the framebuffer, and the list tells where some ticks later: shown so, the window would shake. So from
// the button's press until the mouse moves its picture is kept, and once macOS says it moves with the mouse, the Windows
// window follows the mouse with that picture; let go, it is live again as soon as macOS's place for it is the same.
static struct { int id, phase, dx, dy, w, h; POINT at; HDC dc; HBITMAP bm; ULONGLONG t; } drag;   // phase 1 pressed, 2 the mouse moved, 3 follows it, 4 let go
static void blit(HDC dc, const proxy *q);
static void drag_picture(const proxy *q) {
    if (!drag.dc || drag.w != q->w || drag.h != q->h) {
        if (drag.dc) { DeleteDC(drag.dc); DeleteObject(drag.bm); }
        HDC s = GetDC(NULL); drag.dc = CreateCompatibleDC(s); drag.bm = CreateCompatibleBitmap(s, q->w, q->h); ReleaseDC(NULL, s);
        SelectObject(drag.dc, drag.bm); drag.w = q->w; drag.h = q->h;
    }
    blit(drag.dc, q);
}

static int bare_pid;
static HWND proxy_window(int id) {
    for (int i = 0; i < npx; i++) if (px[i].id == id) return px[i].hw;
    return NULL;
}
static proxy *proxy_of(HWND h) {
    for (int i = 0; i < npx; i++) if (px[i].hw == h) return &px[i];
    return NULL;
}

// ---- the menu bar's strip ----
#define MENU_BAR 24                                     // the layers of the menu bar and of open menus (kCGMainMenuWindowLevel, kCGPopUpMenuWindowLevel)
#define MENU 101
static struct { int id, x, w, ox, oy, open, seen; ULONGLONG t, looked; } bar;   // x, w: the part with the app's menus; open: a menu of it is, or is on its way (seen: it is there)
// The framebuffer as it was before the strip's menu opened: macOS draws the menu at its own place, over some window; until
// it is closed the windows are shown from this
static uint8_t *bar_before; static size_t bar_before_n;
static void bar_keep(void) {
    size_t n = (size_t)hdr->row_bytes * hdr->height;
    if (n != bar_before_n) { free(bar_before); bar_before = malloc(n); bar_before_n = bar_before ? n : 0; }
    if (bar_before) memcpy(bar_before, view + XWD_FB_OFFSET, n);
}
static int bar_px(int x, int y) { return *(const int *)(view + XWD_FB_OFFSET + (size_t)y * hdr->row_bytes + (size_t)x * 4) & 0xFFFFFF; }
static int bar_ink(int x, int h, int ground) {          // does something stand in this column?
    for (int y = 3; y < h - 3; y++) { int a = bar_px(x, y); for (int s = 0; s < 24; s += 8) { int d = (a >> s & 255) - (ground >> s & 255); if (d > 24 || d < -24) return 1; } }
    return 0;
}
static void bar_look(const mwin *m) {                   // from the Apple menu's right to the last menu's end
    int w = m->w, h = m->h; if (m->x || m->y || w > (int)hdr->width || h > (int)hdr->height || h < 8) return;
    int ground = bar_px(w - 1, h / 2), end = w - 1, x = 0;
    while (end > 0 && !bar_ink(end, h, ground)) end--;
    while (x < end && !bar_ink(x, h, ground)) x++;       // the apple
    int gap = 0; while (x < end && gap < 9) { gap = bar_ink(x, h, ground) ? 0 : gap + 1; x++; }
    while (x < end && !bar_ink(x, h, ground)) x++;       // the app's name
    if (end - x < 20) return;                           // not drawn yet
    bar.x = x > 12 ? x - 12 : 0; bar.w = end + 14 - bar.x; if (bar.x + bar.w > w) bar.w = w - bar.x;
}

// a point on the Windows desktop -> framebuffer pixels (clamped)
static void to_fb(const proxy *q, POINT p, int32_t *x, int32_t *y) {
    int moved = bar.open || (q && q->id == bar.id);     // the bar and its menus are beside their place; while one is open, all is seen from there
    *x = p.x - (moved ? bar.ox : 0); *y = p.y - (moved ? bar.oy : 0);
    if (*x < 0) *x = 0;
    if (*y < 0) *y = 0;
    if (hdr->width && *x >= (int32_t)hdr->width) *x = (int32_t)hdr->width - 1;
    if (hdr->height && *y >= (int32_t)hdr->height) *y = (int32_t)hdr->height - 1;
}

// the window's rectangle of the framebuffer
static void blit(HDC dc, const proxy *q) {
    uint32_t fw = hdr->width, fh = hdr->height, row = hdr->row_bytes;
    if (!fw || !fh || !row) return;
    int sx = q->x < 0 ? 0 : q->x, sy = q->y < 0 ? 0 : q->y;      // the part of the window on the framebuffer
    int w = q->w - (sx - q->x), hh = q->h - (sy - q->y);
    if (sx + w > (int)fw) w = (int)fw - sx;
    if (sy + hh > (int)fh) hh = (int)fh - sy;
    if (w <= 0 || hh <= 0) return;
    BITMAPINFO bi = {0};
    bi.bmiHeader.biSize = sizeof bi.bmiHeader;
    bi.bmiHeader.biWidth = (LONG)(row / 4);
    bi.bmiHeader.biHeight = -hh;                     // top-down, starting at the window's first row
    bi.bmiHeader.biPlanes = 1; bi.bmiHeader.biBitCount = 32; bi.bmiHeader.biCompression = BI_RGB;
    const uint8_t *bits = (bar.open && bar_before && !q->ox && !q->oy ? bar_before : view + XWD_FB_OFFSET) + (size_t)sy * row;
    StretchDIBits(dc, sx - q->x, sy - q->y, w, hh, sx, 0, w, hh, bits, &bi, DIB_RGB_COLORS, SRCCOPY);
}

static LRESULT CALLBACK proxy_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    int32_t x, y;
    POINT p;
    switch (m) {
    case WM_PAINT: {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(h, &ps);
        proxy *q = proxy_of(h);
        if (q && drag.phase >= 3 && drag.id == q->id) BitBlt(dc, 0, 0, drag.w, drag.h, drag.dc, 0, 0, SRCCOPY);
        else if (q) blit(dc, q);
        EndPaint(h, &ps);
        return 0;
    }
    case WM_ERASEBKGND: return 1;
    case WM_MOUSEACTIVATE: return MA_ACTIVATE;
    // The cursor: macOS draws its own into the framebuffer (there is no hardware cursor), so over a macOS window the
    // Windows one is hidden. When the mouse leaves a window, macOS's cursor goes where the Windows one is now, which
    // is on the Windows desktop, outside every macOS window: no stale copy stays at the window's edge.
    case WM_SETCURSOR:
        if (LOWORD(lp) == HTCLIENT) { SetCursor(NULL); return TRUE; }
        break;
    case WM_MOUSEMOVE: {
        TRACKMOUSEEVENT t = { sizeof t, TME_LEAVE, h, 0 };
        TrackMouseEvent(&t);
        p.x = (short)LOWORD(lp); p.y = (short)HIWORD(lp); ClientToScreen(h, &p); to_fb(proxy_of(h), p, &x, &y);
        if (drag.phase == 1 && (p.x != drag.at.x || p.y != drag.at.y)) drag.phase = 2;
        if (drag.phase == 3) { SetWindowPos(h, NULL, p.x - drag.dx, p.y - drag.dy, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); drag.at = p; }
        push(XWD_EV_MOVE, 0, x, y, 0, 0, 0);
        return 0;
    }
    case WM_MOUSELEAVE:
        if (GetCapture() != h && GetCursorPos(&p)) { to_fb(proxy_of(h), p, &x, &y); push(XWD_EV_MOVE, 0, x, y, 0, 0, 0); }
        return 0;
    case WM_LBUTTONDOWN: case WM_LBUTTONUP: case WM_RBUTTONDOWN: case WM_RBUTTONUP: case WM_MBUTTONDOWN: case WM_MBUTTONUP: {
        uint32_t b = (m == WM_LBUTTONDOWN || m == WM_LBUTTONUP) ? 0 : (m == WM_RBUTTONDOWN || m == WM_RBUTTONUP) ? 1 : 2;
        int down = m == WM_LBUTTONDOWN || m == WM_RBUTTONDOWN || m == WM_MBUTTONDOWN;
        if (down) SetCapture(h); else ReleaseCapture();        // a drag (a window's title bar) keeps going outside
        p.x = (short)LOWORD(lp); p.y = (short)HIWORD(lp); ClientToScreen(h, &p); to_fb(proxy_of(h), p, &x, &y);
        proxy *q = proxy_of(h);
        if (down && q && q->id == bar.id) { if (!bar.open) bar_keep(); bar.open = 1; bar.seen = 0; bar.t = GetTickCount64(); }
        else if (down && !bar.seen) { bar.open = 0; to_fb(q, p, &x, &y); }      // no menu came
        if (m == WM_LBUTTONDOWN && q && !q->layer && !bar.open) { drag.id = q->id; drag.phase = 1; drag.at = p; drag_picture(q); }
        if (m == WM_LBUTTONUP && drag.phase == 1 && q && !q->layer && x - q->x < 100 && y - q->y < 60) ask(q, 2, x, y);
        if (m == WM_LBUTTONUP) { drag.phase = drag.phase == 3 ? 4 : 0; drag.t = GetTickCount64(); }
        push(XWD_EV_MOVE, 0, x, y, 0, 0, 0);
        push(XWD_EV_BUTTON, b, x, y, 0, 0, (uint32_t)down);
        return 0;
    }
    case WM_MOUSEWHEEL: case WM_MOUSEHWHEEL: {
        int d = (short)HIWORD(wp);
        p.x = (short)LOWORD(lp); p.y = (short)HIWORD(lp); to_fb(proxy_of(h), p, &x, &y);   // screen coordinates already
        push(XWD_EV_SCROLL, 0, x, y, m == WM_MOUSEHWHEEL ? d : 0, m == WM_MOUSEWHEEL ? d : 0, 0);
        return 0;
    }
    case WM_KEYDOWN: case WM_KEYUP: case WM_SYSKEYDOWN: case WM_SYSKEYUP: {
        uint32_t sc = (uint32_t)(lp >> 16) & 0xFF;
        if (lp & (1 << 24)) sc |= 0xE000;
        push(XWD_EV_KEY, sc, 0, 0, 0, 0, m == WM_KEYDOWN || m == WM_SYSKEYDOWN);
        return 0;
    }
    case WM_SETFOCUS: case WM_KILLFOCUS: push(XWD_EV_FOCUS, 0, 0, 0, 0, 0, m == WM_SETFOCUS); break;
    // From the taskbar, Alt+Tab, another window's closing: this Mac window to the front in macOS too
    case WM_ACTIVATE: {
        proxy *q = proxy_of(h);
        if (LOWORD(wp) != WA_INACTIVE && q && !q->layer && q->id != front_id) ask(q, 0, 0, 0);
        break;                                                 // (Windows gives it the keyboard)
    }
    case WM_CLOSE: {                                           // Alt+F4, the taskbar's Close: the window's own button, so that the app may ask to save
        proxy *q = proxy_of(h);
        if (q && !q->layer) ask(q, 1, 0, 0);
        if (q && q->id == bar.id && bare_pid) { proxy a = *q; a.pid = bare_pid; ask(&a, 3, 0, 0); }
        return 0;
    }
    }
    return DefWindowProcW(h, m, wp, lp);
}

int seamless_init(const char *path, xwd_header *h, uint8_t *v, seamless_push_fn fn) {
    MultiByteToWideChar(CP_UTF8, 0, path, -1, list_path, MAX_PATH);
    hdr = h; view = v; push = fn;
    wcscpy(icon_dir, list_path);                        // xnuwin-icons, next to the list
    WCHAR *slash = wcsrchr(icon_dir, L'\\'), *fwd = wcsrchr(icon_dir, L'/');
    if (fwd > slash) slash = fwd;
    wcscpy(slash ? slash + 1 : icon_dir, L"xnuwin-front"); wcscpy(front_path, icon_dir);
    wcscpy(slash ? slash + 1 : icon_dir, L"xnuwin-min"); wcscpy(min_path, icon_dir);
    wcscpy(slash ? slash + 1 : icon_dir, L"xnuwin-icons");
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = proxy_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"xnuwin-seamless"; wc.style = CS_DROPSHADOW;
    wc.hCursor = NULL;                                         // macOS's cursor, drawn in the framebuffer, shows instead
    cls = RegisterClassW(&wc);
    fprintf(stderr, "xnuwin-display: seamless, windows from %s\n", path);
    return cls != 0;
}

static int bare_pid; static char bare_name[128];        // the app in front, if it has no window, only menus (layer -1 in the list)
// the list file, if it changed: the windows, front to back
static int read_list(mwin *out, int max, int *changed) {
    WIN32_FILE_ATTRIBUTE_DATA a;
    *changed = 0;
    if (!GetFileAttributesExW(list_path, GetFileExInfoStandard, &a)) return -1;
    if (!CompareFileTime(&a.ftLastWriteTime, &list_time)) return 0;
    HANDLE f = CreateFileW(list_path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return -1;
    static char buf[65536];
    DWORD got = 0;
    ReadFile(f, buf, sizeof buf - 1, &got, NULL);
    CloseHandle(f);
    buf[got] = 0;
    list_time = a.ftLastWriteTime;
    *changed = 1;
    int n = 0; bare_pid = 0;
    for (char *line = buf; *line && n < max;) {
        char *nl = strchr(line, '\n');
        if (nl) *nl = 0;
        mwin *w = &out[n];
        int used = 0;
        if (sscanf(line, "%d %d %d %d %d %d %d %n", &w->id, &w->layer, &w->x, &w->y, &w->w, &w->h, &w->pid, &used) >= 7) {
            snprintf(w->owner, sizeof w->owner, "%s", line + used);
            if (w->layer == -1 && !w->id) { bare_pid = w->pid; snprintf(bare_name, sizeof bare_name, "%s", w->owner); }
            if (w->layer >= 0 && w->layer < 2147483630) n++;  // not below 0 (the desktop picture and icons), nor the cursor (Windows draws its own)
        }
        if (!nl) break;
        line = nl + 1;
    }
    return n;
}

// where the strip is now, and whether; a menu left open when the keyboard went to a Windows program is closed
static void bar_tick(const mwin *list, int n) {
    const mwin *m = NULL, *f = NULL; int menus = 0;
    for (int i = 0; i < n; i++) {
        if (list[i].id == bar.id) m = &list[i];
        if (!f && !list[i].layer) f = &list[i];
        if (list[i].layer >= MENU) menus++;
    }
    for (int i = 0; f && i < n; i++) {                   // a dialog inside its app's window: the strip stays on that one
        const mwin *a = &list[i];
        if (!a->layer && a->pid == f->pid && a != f && a->x <= f->x && a->y <= f->y && a->x + a->w >= f->x + f->w && a->y + a->h >= f->y + f->h) { f = a; break; }
    }
    DWORD p = 0; HWND g = GetForegroundWindow(); GetWindowThreadProcessId(g, &p);
    int ours = !g || p == GetCurrentProcessId(); ULONGLONG now = GetTickCount64();
    static int esc;
    if (!menus) esc = 0; else if (!ours && g && !esc) { esc = 1; press(1, 1); press(1, 0); }
    if (bar.open) { if (menus) { bar.t = now; bar.seen = 1; } else if (now - bar.t > (bar.seen ? 250 : 3000)) bar.open = 0; }   // (an app's first menu takes a second or two)
    HWND h = bar.id ? proxy_window(bar.id) : NULL; proxy *q = h ? proxy_of(h) : NULL;
    if (!q) return;
    if (m && !bar.open && now - bar.looked > 150) { bar.looked = now; bar_look(m); }
    // An app that has no window (Preview without a document): its menus are the window, with a button on the taskbar
    static int bare; static ULONGLONG bare_since;
    if (!bare_pid) bare_since = 0; else if (!bare_since) bare_since = now;
    int alone = bare_pid && m && bar.w && now - bare_since > 1500 ? bare_pid : 0;      // (not one whose window is on its way)
    if (alone != bare && !bar.open) {
        bare = alone; ShowWindow(h, SW_HIDE); SetWindowLongPtrW(h, GWL_EXSTYLE, alone ? WS_EX_APPWINDOW : WS_EX_TOOLWINDOW | WS_EX_TOPMOST);
        if (alone) {
            WCHAR t[128]; MultiByteToWideChar(CP_UTF8, 0, bare_name, -1, t, 128); SetWindowTextW(h, t); set_app_id(h, bare_name);
            appicon *a = icon_of(alone, bare_name, h); if (a->big) { SendMessageW(h, WM_SETICON, ICON_BIG, (LPARAM)a->big); SendMessageW(h, WM_SETICON, ICON_SMALL, (LPARAM)(a->small ? a->small : a->big)); }
            SetWindowPos(h, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        } else SetWindowTextW(h, L"Window Server");
    }
    if (bare) {
        if (IsIconic(h)) return;
        if (!bar.open) { bar.ox = ((int)hdr->width - bar.w) / 2 - bar.x; bar.oy = (int)hdr->height / 3; }
        q->x = m->x + bar.x; q->y = m->y; q->w = bar.w; q->h = m->h; q->ox = bar.ox; q->oy = bar.oy;
        SetWindowRgn(h, NULL, FALSE);
        int shown = IsWindowVisible(h); SetWindowPos(h, HWND_TOP, q->x + q->ox, q->y + q->oy, q->w, q->h, SWP_SHOWWINDOW | (shown ? SWP_NOZORDER | SWP_NOACTIVATE : 0));
        return;
    }
    HWND fh = f ? proxy_window(f->id) : NULL;
    if (!m || !f || !fh || !ours || !bar.w || IsIconic(fh)) { if (IsWindowVisible(h)) ShowWindow(h, SW_HIDE); return; }
    if (!bar.open) { RECT r; GetWindowRect(fh, &r); bar.ox = r.left - bar.x; bar.oy = r.top - m->h - m->y; }   // (its bottom on the window's top)
    static int rw;
    if (rw != bar.w) { rw = bar.w; SetWindowRgn(h, CreateRoundRectRgn(0, 0, bar.w + 1, m->h + 21, 20, 20), FALSE); }
    q->x = m->x + bar.x; q->y = m->y; q->w = bar.w; q->h = m->h; q->ox = bar.ox; q->oy = bar.oy;
    SetWindowPos(h, HWND_TOPMOST, q->x + q->ox, q->y + q->oy, q->w, q->h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
}

void seamless_tick(void) {
    static mwin list[MAXW];
    static int nlist = -1;
    int changed = 0;
    int n = read_list(list, MAXW, &changed);
    if (changed) {
        nlist = n;
        // windows that went away
        for (int i = 0; i < npx;) {
            int keep = 0;
            for (int j = 0; j < nlist; j++) if (list[j].id == px[i].id) keep = 1;
            if (keep) { i++; continue; }
            DestroyWindow(px[i].hw);
            px[i] = px[--npx];
        }
        // The stacking order, front to back, but only when macOS changed it: the Mac's windows share the desktop with
        // Windows' own, and an app that only moves or redraws must not come over those. A new one in front does.
        static int order[MAXW], norder;
        int same = 0, fresh = 0, first = 0, no = 0, now[MAXW];
        for (int j = 0; j < nlist; j++) if (!list[j].layer) { if (!first) { first = list[j].id; fresh = !proxy_window(first); } now[no++] = list[j].id; }
        same = no == norder && !memcmp(now, order, sizeof(int) * (size_t)no);
        memcpy(order, now, sizeof(int) * (size_t)no); norder = no;
        DWORD fp = 0; GetWindowThreadProcessId(GetForegroundWindow(), &fp);
        int ours = fp == GetCurrentProcessId();
        front_id = first;
        HWND after = ours || fresh ? HWND_TOP : NULL;          // NULL: the first one stays where it is, the others go behind it
        bar.id = 0;
        for (int j = 0; j < nlist; j++) if (list[j].layer == MENU_BAR && list[j].w >= (int)hdr->width - 2 && !strcmp(list[j].owner, "Window Server")) bar.id = list[j].id;
        for (int j = 0; j < nlist; j++) {
            mwin *w = &list[j];
            if (w->layer >= MENU_BAR && w->layer < MENU && !strcmp(w->owner, "Window Server") && w->id != bar.id) continue;   // what else belongs to the bar
            HWND h = proxy_window(w->id);
            int top = w->layer > 0;                            // the menu bar, the Dock, menus: over the apps
            if (!h && npx < MAXW) {
                WCHAR title[160];
                MultiByteToWideChar(CP_UTF8, 0, w->owner, -1, title, 160);
                h = CreateWindowExW((top ? WS_EX_TOOLWINDOW | WS_EX_TOPMOST : WS_EX_APPWINDOW), L"xnuwin-seamless", title,
                                    WS_POPUP | (top ? 0 : WS_SYSMENU | WS_MINIMIZEBOX), w->x, w->y, w->w, w->h, NULL, NULL, GetModuleHandleW(NULL), NULL);
                px[npx++] = (proxy){ w->id, h, w->layer, w->x, w->y, w->w, w->h, 0, w->pid, 0, 0, 0 };
                if (bar.open && w->layer >= MENU) { px[npx - 1].ox = bar.ox; px[npx - 1].oy = bar.oy; }
                if (w->id == bar.id) continue;                 // bar_tick shows it
                if (!top) set_app_id(h, w->owner);             // before it shows, so the taskbar groups it so
                ShowWindow(h, SW_SHOWNOACTIVATE);
            }
            if (!h) continue;
            proxy *q = proxy_of(h);
            if (!top && (q->w != w->w || q->h != w->h || !q->rounded)) {   // an app's window: macOS's rounded corners
                SetWindowRgn(h, CreateRoundRectRgn(0, 0, w->w + 1, w->h + 1, 20, 20), FALSE);   // (10 points)
                q->rounded = 1;
            }
            if (w->id == bar.id) { q->x = w->x; q->y = w->y; q->w = w->w; q->h = w->h; q->layer = w->layer; continue; }
            if (w->layer >= MENU && (q->w != w->w || q->h != w->h || !q->rounded)) { SetWindowRgn(h, CreateRoundRectRgn(0, 0, w->w + 1, w->h + 1, 12, 12), FALSE); q->rounded = 1; }
            if (!top && !q->iconed) {                           // its app's icon, once xnuwin-winlist wrote it
                appicon *a = icon_of(w->pid, w->owner, h);
                if (a->big) {
                    SendMessageW(h, WM_SETICON, ICON_BIG, (LPARAM)a->big);
                    SendMessageW(h, WM_SETICON, ICON_SMALL, (LPARAM)(a->small ? a->small : a->big));
                    q->iconed = 1;
                }
            }
            int moved = q->x != w->x || q->y != w->y, sized = q->w != w->w || q->h != w->h, mine = drag.phase && drag.id == w->id;
            if (mine && sized) drag.phase = 0;
            if (mine && drag.phase == 2 && moved) {            // it goes with the mouse: from here on without waiting for macOS
                drag.phase = 3; drag.dx = drag.at.x - q->x; drag.dy = drag.at.y - q->y;
            }
            q->x = w->x; q->y = w->y; q->w = w->w; q->h = w->h; q->layer = w->layer;
            if (IsIconic(h)) continue;                         // minimized on the taskbar: macOS still has it open
            UINT keep = SWP_NOACTIVATE | (mine && drag.phase >= 3 ? SWP_NOMOVE | SWP_NOSIZE : 0);
            if (top) SetWindowPos(h, HWND_TOPMOST, w->x + q->ox, w->y + q->oy, w->w, w->h, keep);
            else {
                SetWindowPos(h, after, w->x, w->y, w->w, w->h, keep | (same || !after ? SWP_NOZORDER : 0));
                after = h;
            }
        }
    }
    if (nlist >= 0) bar_tick(list, nlist);
    if (drag.phase == 1) for (int i = 0; i < npx; i++) if (px[i].id == drag.id) drag_picture(&px[i]);
    if (drag.phase == 4) for (int i = 0; i < npx; i++) if (px[i].id == drag.id) {      // let go: until macOS has it there too
        RECT r; GetWindowRect(px[i].hw, &r); int there = r.left == px[i].x && r.top == px[i].y;
        if (there || GetTickCount64() - drag.t > 400) { drag.phase = 0; SetWindowPos(px[i].hw, NULL, px[i].x, px[i].y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); }
    }
    if (min_hw) {                                           // the yellow button: to the taskbar (macOS minimizes into the Dock, which isn't there)
        char s[96] = ""; DWORD got = 0; HANDLE f = CreateFileW(min_path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL);
        if (f != INVALID_HANDLE_VALUE) { ReadFile(f, s, sizeof s - 1, &got, NULL); CloseHandle(f); }
        if (got && !strcmp(s, min_ask)) { ShowWindow(min_hw, SW_MINIMIZE); min_hw = NULL; }
        else if (GetTickCount64() - min_at > 8000) min_hw = NULL;       // (an app just opened answers late)
    }
    for (int i = 0; i < npx; i++) { InvalidateRect(px[i].hw, NULL, FALSE); UpdateWindow(px[i].hw); }
}
