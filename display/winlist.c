// macOS x86_64 program: WindowServer's list of on-screen windows, for xnuwin-display's seamless mode.
// Every 50 ms it asks WindowServer for the windows on screen (CGWindowListCopyWindowInfo, the public API any Mac
// program can use) and, when the list changed, writes it to a file, front to back, one window a line:
//   <window id> <layer> <x> <y> <width> <height> <owner pid> <owner name>
// x, y, width and height are in points, from the top left of the display (here 1 point = 1 framebuffer pixel).
// The file is written whole and renamed into place, so a reader never sees half of it.
//   xnuwin-winlist [file]          default /private/var/run/xnuwin-windows
//   xnuwin-winlist --apps DIR FOLDER...    no list of windows: the apps in these folders, DIR/apps.txt, one a line:
//                                  <number> TAB <path> TAB <name>, and each one's icon, DIR/<number>.ico (for Windows shortcuts)
// It also does what xnuwin-display asks for in xnuwin-front, next to the list ("<window id> <pid> <counter>"): that window and its
// app to the front, as a click on it would. (That takes the entitlement com.apple.private.skylight.unconditional-activation.)
// It runs as a WindowServer client: start it once WindowServer is up.
// Each app's icon, for its windows on the Windows side: the first time a pid shows up with a window, its program's
// bundle (.../Foo.app/Contents/MacOS/Foo) is opened with CFBundle, its CFBundleIconFile (an .icns in
// Contents/Resources) read with ImageIO, drawn at the sizes Windows uses and written as a Windows .ico,
// xnuwin-icons/<pid>.ico next to the list, before the list that first names the pid. An app with its icon only in
// Assets.car gets none.
typedef unsigned long size_t;
typedef long ssize_t;
typedef const void *CFTypeRef;
typedef long CFIndex;
typedef struct { double x, y, w, h; } CGRect;
int snprintf(char *, size_t, const char *, ...);
size_t strlen(const char *);
int strcmp(const char *, const char *);
int strncmp(const char *, const char *, size_t);
void *dlopen(const char *, int);
void *dlsym(void *, const char *);
long write(int, const void *, size_t);

#define F(ret, name, ...) static ret (*name)(__VA_ARGS__)
F(CFTypeRef, list_windows, unsigned, unsigned);                       // CGWindowListCopyWindowInfo
F(int, rect_from_dict, CFTypeRef, CGRect *);                          // CGRectMakeWithDictionaryRepresentation
F(CFIndex, array_count, CFTypeRef);
F(CFTypeRef, array_get, CFTypeRef, CFIndex);
F(CFTypeRef, dict_get, CFTypeRef, CFTypeRef);
F(int, number_get, CFTypeRef, int, void *);                           // CFNumberGetValue
F(int, string_get, CFTypeRef, char *, CFIndex, unsigned);             // CFStringGetCString
F(void, cf_release, CFTypeRef);
F(int, open_, const char *, int, ...);
F(int, close_, int);
F(int, rename_, const char *, const char *);
F(int, usleep_, unsigned);
F(int, mkdir_, const char *, int);
F(int, unlink_, const char *);
F(int, pidpath, int, void *, unsigned);                               // proc_pidpath
F(CFTypeRef, url_from_path, CFTypeRef, const char *, CFIndex, int);   // CFURLCreateFromFileSystemRepresentation
F(CFTypeRef, bundle_create, CFTypeRef, CFTypeRef);                    // CFBundleCreate
F(CFTypeRef, bundle_value, CFTypeRef, CFTypeRef);                     // CFBundleGetValueForInfoDictionaryKey
F(CFTypeRef, bundle_resource, CFTypeRef, CFTypeRef, CFTypeRef, CFTypeRef);   // CFBundleCopyResourceURL
F(CFTypeRef, string_create, CFTypeRef, const char *, unsigned);       // CFStringCreateWithCString
F(unsigned long, type_id, CFTypeRef);                                 // CFGetTypeID
F(unsigned long, string_type_id, void);                               // CFStringGetTypeID
F(CFTypeRef, source_create, CFTypeRef, CFTypeRef);                    // CGImageSourceCreateWithURL
F(size_t, source_count, CFTypeRef);                                   // CGImageSourceGetCount
F(CFTypeRef, source_image, CFTypeRef, size_t, CFTypeRef);             // CGImageSourceCreateImageAtIndex
F(size_t, image_width, CFTypeRef);                                    // CGImageGetWidth
F(CFTypeRef, rgb_space, void);                                        // CGColorSpaceCreateDeviceRGB
F(CFTypeRef, bitmap_create, void *, size_t, size_t, size_t, size_t, CFTypeRef, unsigned);   // CGBitmapContextCreate
F(void, set_quality, CFTypeRef, int);                                 // CGContextSetInterpolationQuality
F(void, draw_image, CFTypeRef, CGRect, CFTypeRef);                    // CGContextDrawImage

static char cur[65536], last[65536];

// ---- app icons ----
#define UTF8 0x08000100
static const int sizes[] = { 16, 20, 24, 32, 40, 48, 64, 256 };
#define NSIZES (int)(sizeof sizes / sizeof sizes[0])
static unsigned char ico[6 + 16 * NSIZES + 400000];   // header, directory, then per size: BITMAPINFOHEADER, BGRA, mask
static unsigned px[256 * 256];
static int seen[1024], nseen;
static char icon_dir[1024];

static void put16(unsigned char *p, unsigned v) { p[0] = (unsigned char)v; p[1] = (unsigned char)(v >> 8); }
static void put32(unsigned char *p, unsigned v) { put16(p, v & 0xFFFF); put16(p + 2, v >> 16); }

// the icon macOS itself shows for an app, as an NSImage: for those that keep it in an asset catalogue (Calendar, System
// Settings) or in a form ImageIO does not draw
static CFTypeRef shown;
static int no_shown;                                    // without the rest of macOS its icon service is not there, and all it gives is an empty frame
static void *(*msg)(void *, void *, ...), *(*sel)(const char *);
static CFTypeRef icon_shown(const char *app) {
    static void *space; static void *(*cls)(const char *);
    if (!space) {
        dlopen("/System/Library/Frameworks/AppKit.framework/AppKit", 1);
        msg = dlsym((void *)-2, "objc_msgSend"); sel = dlsym((void *)-2, "sel_registerName"); cls = dlsym((void *)-2, "objc_getClass");
        if (!msg || !sel || !cls || !cls("NSWorkspace")) return 0;
        msg(msg(cls("NSAutoreleasePool"), sel("alloc")), sel("init"));
        space = msg(cls("NSWorkspace"), sel("sharedWorkspace"));
    }
    return space ? msg(space, sel("iconForFile:"), string_create(0, app, UTF8)) : 0;
}

// the image of the icon best for size s: the smallest at least that big, or else the biggest
static CFTypeRef pick(CFTypeRef src, int s) {
    if (shown) {
        CGRect want = { 0, 0, s, s }; CFTypeRef (*retain)(CFTypeRef) = dlsym((void *)-2, "CFRetain");
        CFTypeRef im = msg((void *)shown, sel("CGImageForProposedRect:context:hints:"), &want, (void *)0, (void *)0);
        return im && retain ? retain(im) : 0;
    }
    size_t n = source_count(src), best = (size_t)-1, bw = 0;
    for (size_t i = 0; i < n; i++) {
        CFTypeRef im = source_image(src, i, 0);
        if (!im) continue;
        size_t w = image_width(im);
        cf_release(im);
        int better = best == (size_t)-1 || (bw < (size_t)s ? w > bw : (w >= (size_t)s && w < bw));
        if (better) { best = i; bw = w; }
    }
    return best == (size_t)-1 ? 0 : source_image(src, best, 0);
}

// a .ico of the image at url (anything ImageIO reads: .icns, .png), with 32-bit BMP entries; its length, or 0
static size_t make_ico(CFTypeRef url) {                 // url 0: of the NSImage in shown
    CFTypeRef src = url ? source_create(url, 0) : 0;
    if (url && !src) return 0;
    if (url && !source_count(src)) { cf_release(src); return 0; }
    unsigned any = 0;
    CFTypeRef cs = rgb_space();
    size_t o = 6 + 16 * NSIZES;
    put16(ico, 0); put16(ico + 2, 1); put16(ico + 4, NSIZES);
    for (int k = 0; k < NSIZES; k++) {
        int s = sizes[k];
        CFTypeRef im = pick(src, s);
        for (int i = 0; i < s * s; i++) px[i] = 0;
        if (im) {      // premultiplied BGRA in memory, row 0 the top
            CFTypeRef ctx = bitmap_create(px, s, s, 8, s * 4, cs, 2 | (2 << 12));   // PremultipliedFirst | 32Little
            if (ctx) { set_quality(ctx, 3); draw_image(ctx, (CGRect){ 0, 0, s, s }, im); cf_release(ctx); }
            cf_release(im);
        }
        for (int i = 0; i < s * s; i++) any |= px[i] >> 24;
        unsigned mask_row = ((s + 31) / 32) * 4, len = 40 + s * s * 4 + mask_row * s;
        unsigned char *d = ico + 6 + 16 * k, *b = ico + o;
        d[0] = (unsigned char)(s == 256 ? 0 : s); d[1] = d[0]; d[2] = 0; d[3] = 0;
        put16(d + 4, 1); put16(d + 6, 32); put32(d + 8, len); put32(d + 12, (unsigned)o);
        for (unsigned i = 0; i < 40; i++) b[i] = 0;
        put32(b, 40); put32(b + 4, s); put32(b + 8, s * 2); put16(b + 12, 1); put16(b + 14, 32);
        unsigned char *p = b + 40, *m = p + s * s * 4;
        for (int y = 0; y < s; y++) {                       // bottom-up, the alpha not premultiplied
            const unsigned *row = px + (s - 1 - y) * s;
            for (int x = 0; x < s; x++) {
                unsigned v = row[x], a = v >> 24, c[3] = { v & 255, (v >> 8) & 255, (v >> 16) & 255 };
                for (int j = 0; j < 3; j++) {
                    unsigned u = a ? (c[j] * 255 + a / 2) / a : 0;
                    *p++ = (unsigned char)(u > 255 ? 255 : u);
                }
                *p++ = (unsigned char)a;
            }
        }
        for (unsigned i = 0; i < mask_row * s; i++) m[i] = 0;   // the AND mask: all drawn (the alpha decides)
        o += len;
    }
    cf_release(cs);
    if (src) cf_release(src);
    return any ? o : 0;
}

// the icon of the app bundle whose path is the first `end` bytes of path, as the file b, if it has one
static void bundle_icon(char *path, int end, const char *b) {
    CFTypeRef burl = url_from_path(0, path, end, 1), bundle = burl ? bundle_create(0, burl) : 0, url = 0;
    if (burl) cf_release(burl);
    if (!bundle) return;
    static CFTypeRef k_icon, k_icns;
    if (!k_icon) { k_icon = string_create(0, "CFBundleIconFile", UTF8); k_icns = string_create(0, "icns", UTF8); }
    CFTypeRef name = bundle_value(bundle, k_icon);      // Info.plist, binary or XML; not ours to release
    if (name && type_id(name) == string_type_id()) {
        url = bundle_resource(bundle, name, 0, 0);      // "Foo.icns"
        if (!url) url = bundle_resource(bundle, name, k_icns, 0);   // "Foo"
    }
    {
        size_t len = url ? make_ico(url) : 0;
        if (url) cf_release(url);
        if (!len && !no_shown) {
            char app[1024]; snprintf(app, sizeof app, "%.*s", end, path);
            if ((shown = icon_shown(app))) { len = make_ico(0); shown = 0; }
        }
        char tmp[1100];
        snprintf(tmp, sizeof tmp, "%s.new", b);
        int fd = len ? open_(tmp, 0x1 | 0x200 | 0x400, 0644) : -1;
        if (fd >= 0) {
            long w = write(fd, ico, len);
            close_(fd);
            if (w == (long)len) rename_(tmp, b);
        }
    }
    cf_release(bundle);
}

// the icon of the app pid runs, as icon_dir/<pid>.ico
static void write_icon(int pid) {
    char path[1024], b[1024];
    snprintf(b, sizeof b, "%s/%d.ico", icon_dir, pid);
    unlink_(b);                                         // not an earlier process's
    int n = pidpath(pid, path, sizeof path);
    if (n <= 0) return;
    path[n < (int)sizeof path ? n : (int)sizeof path - 1] = 0;
    int end = -1;                                       // the bundle: the path through ".app" before /Contents/MacOS/
    for (int i = 0; path[i]; i++)
        if (!__builtin_memcmp(path + i, ".app/Contents/MacOS/", 20)) end = i + 4;
    if (end >= 0) bundle_icon(path, end, b);
}

// ---- the apps in some folders, for the choice of shortcuts ----
static int apps(int n, char **v) {
    void *(*opendir_)(const char *) = dlsym((void *)-2, "opendir$INODE64"), *(*readdir_)(void *) = dlsym((void *)-2, "readdir$INODE64");
    if (!opendir_ || !readdir_) { write(2, "xnuwin-winlist: no readdir\n", 27); return 1; }
    char f[1024]; mkdir_(v[0], 0755);
    snprintf(f, sizeof f, "%s/apps.new", v[0]);
    int fd = open_(f, 0x1 | 0x200 | 0x400, 0644);
    if (fd < 0) return 1;
    for (int i = 1; i < n; i++) {
        void *d = opendir_(v[i]); char *e;
        while (d && (e = readdir_(d))) {
            const char *name = e + 21;                  // struct dirent: ino, seekoff, reclen, namlen, type, name
            size_t l = strlen(name);
            if (l < 5 || name[0] == '.' || strcmp(name + l - 4, ".app")) continue;
            char path[1024], b[1024], line[2300];
            int end = snprintf(path, sizeof path, "%s/%s", v[i], name);
            if (end >= (int)sizeof path) continue;
            snprintf(b, sizeof b, "%s/%.*s.ico", v[0], (int)l - 4, name);     // (one that is there already stays if there is no new one)
            bundle_icon(path, end, b);
            int k = snprintf(line, sizeof line, "%s\t%.*s\n", path, (int)l - 4, name);
            write(fd, line, (size_t)k);
        }
    }
    close_(fd);
    char to[1024]; snprintf(to, sizeof to, "%s/apps.txt", v[0]);
    return rename_(f, to) ? 1 : 0;
}

// ---- xnuwin-front: a window and its app to the front, or closed ----
// Window number, pid, a time, and 0, 1 (close), 3 (end the app), or 2 X Y: a click there; if it was on the window's minimize button, which does
// nothing without the Dock, the line is written to xnuwin-min, and the display program minimizes the window in Windows. To raise one window of an app that is in front already, and to press a
// window's close button, there is only the Accessibility interface: the app itself does it, as if clicked.
static CFTypeRef *k_true;                               // kCFBooleanTrue
static CFTypeRef (*ax_app)(int);
static int (*ax_copy)(CFTypeRef, CFTypeRef, CFTypeRef *), (*ax_do)(CFTypeRef, CFTypeRef), (*ax_wait)(CFTypeRef, float), (*ax_id)(CFTypeRef, unsigned *);
static int (*ax_value)(CFTypeRef, int, void *);
static int ax_num(CFTypeRef e, const char *name, int type, double *v) {   // a point or a size of an element
    CFTypeRef k = string_create(0, name, UTF8), x = 0; int r = ax_copy(e, k, &x); cf_release(k);
    if (!r && x) { r = ax_value && ax_value(x, type, v) ? 0 : -3; cf_release(x); }
    return r;
}
static int ax(int pid, unsigned wid, int shut, int px_, int py_) {
    if (!ax_app || !ax_copy || !ax_do || !ax_wait || !ax_id) return -1;
    static CFTypeRef k_windows, k_raise, k_close, k_press;
    if (!k_windows) { k_windows = string_create(0, "AXWindows", UTF8); k_raise = string_create(0, "AXRaise", UTF8); k_close = string_create(0, "AXCloseButton", UTF8); k_press = string_create(0, "AXPress", UTF8); }
    CFTypeRef app = ax_app(pid), all = 0, button = 0; int r = -1;
    if (!app) return -1;
    ax_wait(app, 1.5f);                                 // an app that hangs must not stop the list
    r = ax_copy(app, k_windows, &all);
    if (!r && all) {
        r = -2;
        for (CFIndex i = 0; i < array_count(all); i++) {
            CFTypeRef w = array_get(all, i); unsigned id = 0;
            if (ax_id(w, &id) || id != wid) continue;
            ax_wait(w, 1.5f);
            if (shut == 2) {
                static CFTypeRef k_min; if (!k_min) k_min = string_create(0, "AXMinimizeButton", UTF8);
                double at[2], sz[2];
                if ((r = ax_copy(w, k_min, &button)) || !button) break;
                ax_wait(button, 1.5f);
                if (!(r = ax_num(button, "AXPosition", 1, at)) && !(r = ax_num(button, "AXSize", 2, sz)))
                    r = px_ >= at[0] - 1 && px_ <= at[0] + sz[0] + 1 && py_ >= at[1] - 1 && py_ <= at[1] + sz[1] + 1 ? 0 : 1;
                cf_release(button);
            }
            else if (!shut) r = ax_do(w, k_raise);
            else if (!(r = ax_copy(w, k_close, &button)) && button) { ax_wait(button, 1.5f); r = ax_do(button, k_press); cf_release(button); }
            break;
        }
        cf_release(all);
    }
    cf_release(app);
    return r;
}
static int (*psn_for)(int, unsigned *), (*set_front)(const unsigned *, unsigned, unsigned), (*post_event)(const unsigned *, const unsigned char *);
static void front(const char *file) {
    static char last_ask[96];
    char s[96];
    ssize_t (*read_)(int, void *, size_t) = dlsym((void *)-2, "read");
    int fd = open_(file, 0);
    if (fd < 0) return;
    ssize_t n = read_(fd, s, sizeof s - 1);
    close_(fd);
    if (n <= 0 || s[n - 1] != '\n') return;             // not written yet
    s[n] = 0;
    if (!strcmp(s, last_ask)) return;
    for (int i = 0; i <= n; i++) last_ask[i] = s[i];
    unsigned wid = 0, pid = 0; int i = 0;
    while (s[i] >= '0' && s[i] <= '9') wid = wid * 10 + (unsigned)(s[i++] - '0');
    if (s[i] == ' ') i++;
    while (s[i] >= '0' && s[i] <= '9') pid = pid * 10 + (unsigned)(s[i++] - '0');
    if (s[i] == ' ') i++;
    while (s[i] >= '0' && s[i] <= '9') i++;
    int shut = s[i] == ' ' ? s[i + 1] - '0' : 0, r3, at[2] = { 0, 0 };
    if (shut == 3) {                                    // an app without a window: asked to end
        int (*kill_)(int, int) = dlsym((void *)-2, "kill"); if (kill_ && pid > 1) kill_((int)pid, 15);
        return;
    }
    if (shut == 2) {
        i += 2;                                         // (the display program's own numbers)
        for (int k = 0; k < 2; k++) { if (s[i] == ' ') i++; while (s[i] >= '0' && s[i] <= '9') at[k] = at[k] * 10 + (s[i++] - '0'); }
        if (ax((int)pid, wid, 2, at[0], at[1])) return;
        char to[1024]; snprintf(to, sizeof to, "%.*smin", (int)strlen(file) - 5, file);      // xnuwin-front -> xnuwin-min
        int o = open_(to, 0x1 | 0x200 | 0x400, 0644);
        if (o >= 0) { write(o, s, (size_t)n); close_(o); }
        return;
    }
    unsigned psn[2] = { 0, 0 };
    if (shut) {
        r3 = ax((int)pid, wid, 1, 0, 0);
        char l[96]; write(2, l, (size_t)snprintf(l, sizeof l, "xnuwin-winlist: window %u of %u closed: %d\n", wid, pid, r3));
        return;
    }
    int r1 = pid && psn_for ? psn_for((int)pid, psn) : -1, r2 = !r1 && set_front ? set_front(psn, wid, 0x200) : -1;   // kSLPSUserGenerated
    if (r1 || !post_event) return;
    unsigned char e[0xF8] = { 0 };                      // and the app's key window: what WindowServer sends for a click on it
    e[4] = 0xF8; e[0x3A] = 0x10;
    for (int k = 0; k < 4; k++) e[0x3C + k] = (unsigned char)(wid >> (8 * k));
    for (int k = 0x20; k < 0x30; k++) e[k] = 0xFF;
    e[8] = 1; post_event(psn, e);
    e[8] = 2; post_event(psn, e);
    r3 = ax((int)pid, wid, 0, 0, 0);
    char l[96]; write(2, l, (size_t)snprintf(l, sizeof l, "xnuwin-winlist: window %u of %u to the front: %d %d %d\n", wid, pid, r1, r2, r3));
}

// The app in front, if it has had no window so far (Preview without a document): one of the apps' folders' or the user's
// programs, which says itself that it is in front
static int (*pname)(int, char *, unsigned);
static int menu_icon[32], nmenu;
static int find_bare(void) {
    static int (*all)(int *, int), pids[4096], other[2048], nother;       // other: programs that are no apps
    static CFTypeRef k_front;
    if (!all) { all = dlsym((void *)-2, "proc_listallpids"); k_front = string_create(0, "AXFrontmost", UTF8); }
    int n = all && pidpath && ax_app && ax_copy ? all(pids, sizeof pids) : 0;
    for (int i = 0; i < n && i < 4096; i++) {
        int p = pids[i], k = 0; char f[4096];
        while (k < nseen && seen[k] != p) k++;
        if (k < nseen) continue;                        // has or had a window
        for (k = 0; k < nother && other[k] != p; k++) {}
        if (k < nother) continue;
        int l = pidpath(p, f, sizeof f - 1), app = 0; f[l > 0 ? l : 0] = 0;
        if (!strncmp(f, "/System/Applications/", 21) || !strncmp(f, "/Applications/", 14) || !strncmp(f, "/Users/", 7))
            for (int c = 0; f[c]; c++) if (!strncmp(f + c, ".app/", 5)) { app = !strncmp(f + c, ".app/Contents/MacOS/", 20); break; }
        if (!app) { if (l > 0 && nother < 2048) other[nother++] = p; continue; }
        CFTypeRef a = ax_app(p), v = 0; if (!a) continue;
        ax_wait(a, 1.0f);
        int front = !ax_copy(a, k_front, &v) && v && v == *k_true; if (v) cf_release(v); cf_release(a);
        if (front) return p;
    }
    return 0;
}

// --quit PID: an app that shows no window any more. 0: it has none, and was asked to end; 1: it has (hidden: shown again,
// there is no Dock to do it; or not yet on the screen); 2: it does not answer
static int quit(int pid) {
    int (*set)(CFTypeRef, CFTypeRef, CFTypeRef) = 0, (*kill_)(int, int) = dlsym((void *)-2, "kill");
    void *hi = dlopen("/System/Library/Frameworks/ApplicationServices.framework/Versions/A/Frameworks/HIServices.framework/Versions/A/HIServices", 1);
    if (hi) set = dlsym(hi, "AXUIElementSetAttributeValue");
    CFTypeRef app = ax_app ? ax_app(pid) : 0, all = 0; if (!app || !kill_) return 2;
    ax_wait(app, 3.0f);
    int r = ax_copy(app, string_create(0, "AXWindows", UTF8), &all);
    if (r || !all) return kill_(pid, 0) ? 0 : 2;
    if (array_count(all)) {
        void *cf = dlopen("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation", 1); CFTypeRef *no = cf ? dlsym(cf, "kCFBooleanFalse") : 0;
        if (set && no) set(app, string_create(0, "AXHidden", UTF8), *no);
        return 1;
    }
    return kill_(pid, 15) ? 0 : 0;
}

// Apple's mark of a program that runs before the login, as loginwindow has: on a Mac that is set up, WindowServer's library lets no
// other connect until then ("not permitted to connect to or launch Window Server before login").
__attribute__((used, section("__CGPreLoginApp,__cgpreloginapp"))) static const char before_login[4] = "yes";

int main(int argc, char **argv) {
    const char *path = argc > 1 ? argv[1] : "/private/var/run/xnuwin-windows";
    void *cg = dlopen("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics", 1);
    void *cf = dlopen("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation", 1);
    if (!cg || !cf) { write(2, "xnuwin-winlist: no CoreGraphics\n", 32); return 1; }
    list_windows = dlsym(cg, "CGWindowListCopyWindowInfo"); rect_from_dict = dlsym(cg, "CGRectMakeWithDictionaryRepresentation");
    array_count = dlsym(cf, "CFArrayGetCount"); array_get = dlsym(cf, "CFArrayGetValueAtIndex");
    dict_get = dlsym(cf, "CFDictionaryGetValue"); number_get = dlsym(cf, "CFNumberGetValue");
    string_get = dlsym(cf, "CFStringGetCString"); cf_release = dlsym(cf, "CFRelease");
    open_ = dlsym((void *)-2, "open"); close_ = dlsym((void *)-2, "close");
    rename_ = dlsym((void *)-2, "rename"); usleep_ = dlsym((void *)-2, "usleep");
    CFTypeRef k_num = *(CFTypeRef *)dlsym(cg, "kCGWindowNumber"), k_layer = *(CFTypeRef *)dlsym(cg, "kCGWindowLayer");
    CFTypeRef k_bounds = *(CFTypeRef *)dlsym(cg, "kCGWindowBounds"), k_pid = *(CFTypeRef *)dlsym(cg, "kCGWindowOwnerPID");
    CFTypeRef k_owner = *(CFTypeRef *)dlsym(cg, "kCGWindowOwnerName"), k_alpha = *(CFTypeRef *)dlsym(cg, "kCGWindowAlpha");
    void *io = dlopen("/System/Library/Frameworks/ImageIO.framework/ImageIO", 1);
    mkdir_ = dlsym((void *)-2, "mkdir"); unlink_ = dlsym((void *)-2, "unlink"); pidpath = dlsym((void *)-2, "proc_pidpath");
    url_from_path = dlsym(cf, "CFURLCreateFromFileSystemRepresentation"); bundle_create = dlsym(cf, "CFBundleCreate");
    bundle_value = dlsym(cf, "CFBundleGetValueForInfoDictionaryKey"); bundle_resource = dlsym(cf, "CFBundleCopyResourceURL");
    string_create = dlsym(cf, "CFStringCreateWithCString"); type_id = dlsym(cf, "CFGetTypeID");
    string_type_id = dlsym(cf, "CFStringGetTypeID");
    if (io) {
        source_create = dlsym(io, "CGImageSourceCreateWithURL"); source_count = dlsym(io, "CGImageSourceGetCount");
        source_image = dlsym(io, "CGImageSourceCreateImageAtIndex");
    }
    image_width = dlsym(cg, "CGImageGetWidth"); rgb_space = dlsym(cg, "CGColorSpaceCreateDeviceRGB");
    bitmap_create = dlsym(cg, "CGBitmapContextCreate"); set_quality = dlsym(cg, "CGContextSetInterpolationQuality");
    draw_image = dlsym(cg, "CGContextDrawImage");
    int icons = source_create && source_count && source_image && pidpath && mkdir_ && unlink_ && url_from_path && bundle_create;
    if (argc > 3 && (!strcmp(argv[1], "--apps") || !strcmp(argv[1], "--apps-only"))) {      // --apps-only: the rest of macOS is not running
        no_shown = argv[1][6] != 0;
        return icons ? apps(argc - 2, argv + 2) : 1;
    }
    void *hi = dlopen("/System/Library/Frameworks/ApplicationServices.framework/Versions/A/Frameworks/HIServices.framework/Versions/A/HIServices", 1);
    void *sl = dlopen("/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight", 1);
    if (hi) {
        psn_for = dlsym(hi, "GetProcessForPID"); ax_app = dlsym(hi, "AXUIElementCreateApplication"); ax_copy = dlsym(hi, "AXUIElementCopyAttributeValue");
        ax_do = dlsym(hi, "AXUIElementPerformAction"); ax_wait = dlsym(hi, "AXUIElementSetMessagingTimeout"); ax_id = dlsym(hi, "_AXUIElementGetWindow");
        ax_value = dlsym(hi, "AXValueGetValue");
    }
    if (argc > 2 && !strcmp(argv[1], "--quit")) { int p = 0; for (const char *c = argv[2]; *c >= '0' && *c <= '9'; c++) p = p * 10 + (*c - '0'); return p ? quit(p) : 2; }
    if (sl) { set_front = dlsym(sl, "SLPSSetFrontProcessWithOptions"); post_event = dlsym(sl, "SLPSPostEventRecordTo"); }
    k_true = dlsym(cf, "kCFBooleanTrue"); pname = dlsym((void *)-2, "proc_name");
    char ask[1024];
    {   // the icons' folder, next to the list
        size_t n = strlen(path);
        while (n && path[n - 1] != '/') n--;
        snprintf(icon_dir, sizeof icon_dir, "%.*sxnuwin-icons", (int)n, path);
        if (icons) mkdir_(icon_dir, 0755);
        snprintf(ask, sizeof ask, "%.*sxnuwin-front", (int)n, path);
        unlink_(ask);
    }
    char tmp[1024];
    snprintf(tmp, sizeof tmp, "%s.new", path);
    for (;;) {
        CFTypeRef arr = list_windows(1 | 16, 0);          // kCGWindowListOptionOnScreenOnly | ExcludeDesktopElements
        size_t o = 0;
        cur[0] = 0;
        for (CFIndex i = 0; arr && i < array_count(arr); i++) {
            CFTypeRef d = array_get(arr, i), v;
            int num = 0, layer = 0, pid = 0;
            double alpha = 1;
            CGRect r = { 0, 0, 0, 0 };
            char owner[128] = "";
            if ((v = dict_get(d, k_num))) number_get(v, 3, &num);          // kCFNumberSInt32Type
            if ((v = dict_get(d, k_layer))) number_get(v, 3, &layer);
            if ((v = dict_get(d, k_pid))) number_get(v, 3, &pid);
            if ((v = dict_get(d, k_alpha))) number_get(v, 13, &alpha);     // kCFNumberDoubleType
            if ((v = dict_get(d, k_bounds))) rect_from_dict(v, &r);
            if ((v = dict_get(d, k_owner))) string_get(v, owner, sizeof owner, 0x08000100);   // UTF-8
            for (char *c = owner; *c; c++) if (*c == '\n' || *c == '\r') *c = ' ';
            if (alpha <= 0 || r.w < 1 || r.h < 1) continue;
            if (icons && layer == 0 && pid > 0) {              // an app's window: its icon, once per pid
                int k = 0;
                while (k < nseen && seen[k] != pid) k++;
                if (k == nseen && nseen < (int)(sizeof seen / sizeof seen[0])) { seen[nseen++] = pid; write_icon(pid); }
            }
            int w = snprintf(cur + o, sizeof cur - o, "%d %d %d %d %d %d %d %s\n", num, layer, (int)r.x, (int)r.y, (int)r.w, (int)r.h, pid, owner);
            if (w < 0 || (size_t)w >= sizeof cur - o) break;
            o += (size_t)w;
        }
        if (arr) cf_release(arr);
        static int bare, turn;                                 // in front without a window, only with menus: a line with layer -1
        if (turn++ % 8 == 0) bare = find_bare();
        if (bare) {
            char name[128] = ""; int k = 0;
            pname(bare, name, sizeof name);
            while (k < nmenu && menu_icon[k] != bare) k++;
            if (icons && k == nmenu && nmenu < 32) { menu_icon[nmenu++] = bare; write_icon(bare); }
            int w = snprintf(cur + o, sizeof cur - o, "0 -1 0 0 0 0 %d %s\n", bare, name);
            if (w > 0 && (size_t)w < sizeof cur - o) o += (size_t)w;
        }
        if (strcmp(cur, last)) {
            int fd = open_(tmp, 0x1 | 0x200 | 0x400, 0644);  // O_WRONLY | O_CREAT | O_TRUNC
            if (fd >= 0) {
                write(fd, cur, o);
                close_(fd);
                rename_(tmp, path);
                for (size_t i = 0; i <= o; i++) last[i] = cur[i];
            }
        }
        for (int i = 0; i < 5; i++) { front(ask); usleep_(10000); }
    }
}
