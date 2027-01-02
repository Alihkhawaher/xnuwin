// holdwin.c: does the picture go on while the user holds the window (by its edge, title or menu)? Runs xnuwin-display on a desktop of its own that nobody sees, no Mac.
//   gcc -O2 -o holdwin.exe test/win/holdwin.c -luser32      holdwin.exe xnuwin-display.exe [--warp]
//   holdwin.exe --mac PID SECTION DESK      with a running Mac: its xnuwin-display's number, the number after --section in its command line, and the desktop it is on
//   (one nobody sits at: Windows' own loop moves the mouse pointer)
// It counts the pictures of a free second, of 3 s in which Windows' own move/size loop runs and the window gets other widths, and of a second after it;
// and it says how often macOS was told of a new size meanwhile (right: not while the window is held, the last size once it is let go).
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "../../common/display.h"
static xwd_header *d; static LONG was; static int seen;
static long long pictures(int ms, int *told, HWND w, int sizes) {
    long long v = d->vblank; uint32_t a = d->want_w, b = d->want_h; *told = 0;
    for (int i = 0; i < ms / 10; i++) {
        if (sizes && i % (ms / 10 / sizes) == 0) { PostMessageA(w, WM_KEYDOWN, VK_LEFT, 0); SetWindowPos(w, NULL, 0, 0, 900 + i, 600 + i / 2, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS); RECT q; GetClientRect(w, &q); if (q.right != was) { was = q.right; seen++; } }      // the arrow keys move the edge; a desktop nobody sees shows only its outline, so the widths are set as well
        Sleep(10); if (d->want_w != a || d->want_h != b) { ++*told; a = d->want_w; b = d->want_h; }
    }
    return d->vblank - v;
}
int main(int c, char **v) {
    if (c < 2) return puts("holdwin xnuwin-display.exe [--warp]"), 2;
    timeBeginPeriod(1); SetProcessDPIAware();
    HDESK k; PROCESS_INFORMATION p = { 0 }; int mac = c > 4 && !strcmp(v[1], "--mac");
    if (mac) {
        p.hProcess = OpenProcess(PROCESS_DUP_HANDLE | SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, FALSE, atoi(v[2])); HANDLE s = NULL;
        if (!DuplicateHandle(p.hProcess, (HANDLE)(uintptr_t)atoll(v[3]), GetCurrentProcess(), &s, 0, FALSE, DUPLICATE_SAME_ACCESS) || !(d = MapViewOfFile(s, FILE_MAP_READ, 0, 0, 0))) return printf("its picture cannot be opened: %lu\n", GetLastError()), 1;
        k = OpenDesktopA(v[4], 0, FALSE, GENERIC_ALL); SetThreadDesktop(k);
    } else {
        uint64_t size = xwd_section_size(1440, 900); char name[64], cmd[1024]; snprintf(name, sizeof name, "holdwin-%lu", GetCurrentProcessId());
        HANDLE s = CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, (DWORD)size, name); d = MapViewOfFile(s, FILE_MAP_ALL_ACCESS, 0, 0, 0);
        d->magic = XWD_MAGIC; d->version = XWD_VERSION; d->section_size = size; d->width = 1440; d->height = 900; d->row_bytes = xwd_row_bytes(1440); d->format = XWD_FMT_BGRA8; d->mode_gen = 1; d->follow = 1;
        k = CreateDesktopA("holdwin", NULL, NULL, 0, GENERIC_ALL, NULL); SetThreadDesktop(k);
        STARTUPINFOA si = { sizeof si }; si.lpDesktop = "holdwin"; SetEnvironmentVariableA("XNUWIN_SOUND", "0");
        snprintf(cmd, sizeof cmd, "\"%s\" --name %s %s", v[1], name, c > 2 ? v[2] : "");
        if (!CreateProcessA(NULL, cmd, NULL, NULL, TRUE, CREATE_NO_WINDOW, NULL, NULL, &si, &p)) return printf("not started: %lu\n", GetLastError()), 1;
    }
    HWND w = NULL; for (int i = 0; i < 100 && (!(w = FindWindowA("xnuwin-display", NULL)) || d->vblank < 10); i++) Sleep(100);
    int t; RECT r, r0; if (!w) return mac ? 0 : TerminateProcess(p.hProcess, 1), puts("no window"), 1;
    printf("free:       %lld pictures in 1 s\n", pictures(1000, &t, w, 0));
    PostMessageA(w, WM_SYSCOMMAND, SC_SIZE, 0); Sleep(100); GetClientRect(w, &r0); was = r0.right; PostMessageA(w, WM_KEYDOWN, VK_RIGHT, 0); GUITHREADINFO g = { sizeof g }; DWORD tid = GetWindowThreadProcessId(w, NULL); GetGUIThreadInfo(tid, &g);
    long long n = pictures(3000, &t, w, 20); printf("held:       %lld pictures in 3 s (Windows' loop: %s), the window had %d other widths, macOS was told of %d\n", n, g.flags & GUI_INMOVESIZE ? "yes" : "NO, the test is not valid", seen, t); int bad = n < 60 || t || seen < 5;
    PostMessageA(w, WM_KEYDOWN, VK_RETURN, 0); n = pictures(1000, &t, w, 0); GetClientRect(w, &r);
    printf("let go:     %lld pictures in 1 s, macOS told %d times: %ux%u, the window is %ldx%ld\n", n, t, d->want_w, d->want_h, r.right, r.bottom);
    bad |= n < 20 || d->want_w != (uint32_t)r.right || d->want_h != (uint32_t)r.bottom;
    if (!mac) { PostMessageA(w, WM_CLOSE, 0, 0); } if (!mac && WaitForSingleObject(p.hProcess, 5000)) { puts("it does not close"); TerminateProcess(p.hProcess, 1); bad = 1; }
    puts(bad ? "FAILED" : "ok"); return bad;
}
