// Tests of the loader's Windows side alone: the BSD file calls (loader/bsd.c and what it uses), called directly on a
// folder of their own. No macOS code runs, and no xnuwin-server is needed. Linked with the whole loader:
//   winfiles.exe FOLDER [test ...]      FOLDER is made if missing and used as the root; prints one line per check
#include "../loader/bsd.h"
#include <stdarg.h>
int bsd_syscall(uint32_t n, int64_t a1, int64_t a2, int64_t a3, int64_t a4, int64_t a5, int64_t a6, int64_t *val, int *err);
void bsd_init(const char *root_dir);

static int bad;
static void check(int ok, const char *fmt, ...) {
    va_list ap; va_start(ap, fmt);
    printf(ok ? "ok    " : "FAIL  "); vprintf(fmt, ap); printf("\n"); fflush(stdout);
    va_end(ap);
    if (!ok) bad++;
}
static int last_err;
static int64_t sys(uint32_t n, int64_t a1, int64_t a2, int64_t a3, int64_t a4, int64_t a5, int64_t a6) {   // -1 and last_err
    int64_t v = 0; int e = 0;
    if (!bsd_syscall(n, a1, a2, a3, a4, a5, a6, &v, &e)) e = 78;
    last_err = e;
    return e ? -1 : v;
}
#define S(p) ((int64_t)(intptr_t)(p))
#define O_CREAT_ 0x200
#define O_TRUNC_ 0x400
#define O_EVTONLY_ 0x8000
#define O_SYMLINK_ 0x200000

static void thread_init(void) {                            // what the loader gives each thread of a macOS process
    swapblk *b = VirtualAlloc(NULL, sizeof *b, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    b->mac = b->own_tsd;
    InitializeSRWLock(&b->io_lock);
    b->wake = CreateEventA(NULL, FALSE, FALSE, NULL);
    TlsSetValue(tls_idx, b);
}
static int64_t mk(const char *p, const char *text) {       // a new file with that text
    int64_t fd = sys(5, S(p), O_CREAT_ | O_TRUNC_ | 1, 0644, 0, 0, 0);
    if (fd >= 0) { sys(4, fd, S(text), (int64_t)strlen(text), 0, 0, 0); sys(6, fd, 0, 0, 0, 0, 0); }
    return fd;
}

// copyfile(3), 15.8: the file it opened must have the device, inode and type its path had
static void same(const char *p, int nofollow) {
    d_stat64 a, b, c;
    uint64_t xs = 0;
    int64_t r = sys(nofollow ? 342 : 341, S(p), S(&a), 0, S(&xs), 0, 0);
    check(r == 0, "%s: %s_extended (errno %d)", p, nofollow ? "lstat64" : "stat64", last_err);
    int64_t fd = sys(5, S(p), nofollow ? O_SYMLINK_ : 0, 0, 0, 0, 0);
    check(fd >= 0, "%s: open (errno %d)", p, last_err);
    if (fd < 0) return;
    sys(339, fd, S(&b), 0, 0, 0, 0);
    check(a.st_dev == b.st_dev && a.st_ino == b.st_ino && (a.st_mode & 0170000) == (b.st_mode & 0170000),
          "%s: path dev %x ino %llx mode %o, fd dev %x ino %llx mode %o", p, a.st_dev, (unsigned long long)a.st_ino, a.st_mode,
          b.st_dev, (unsigned long long)b.st_ino, b.st_mode);
    r = sys(nofollow ? 340 : 338, S(p), S(&c), 0, 0, 0, 0);
    check(r == 0 && (c.st_mode & 0170000) == (a.st_mode & 0170000), "%s: stat again, mode %o", p, c.st_mode);
    sys(6, fd, 0, 0, 0, 0, 0);
}
static void t_copy(void) {
    sys(136, S("/private"), 0755, 0, 0, 0, 0);
    sys(136, S("/private/d"), 0755, 0, 0, 0, 0);
    mk("/private/d/f", "hello");
    sys(57, S("f"), S("/private/d/l"), 0, 0, 0, 0);
    sys(57, S("nowhere"), S("/private/d/dangling"), 0, 0, 0, 0);
    sys(57, S("private"), S("/p"), 0, 0, 0, 0);
    same("/p/d", 0); same("/p/d/f", 0); same("/p/d", 1); same("/System/Volumes/Data/p/d", 0); same("/System/Volumes/Data/private/d", 0);
    sys(12, S("/private/d"), 0, 0, 0, 0, 0);
    same("f", 0); same(".", 0); same("..", 0); same("../d", 0);
    same("/private/d", 0); same("/private/d/f", 0); same("/private/d/l", 1); same("/private/d/dangling", 1); same("/private/d", 1);
}

// ---- EVFILT_VNODE on a kqueue fd ----
typedef struct { uint64_t ident; int16_t filter; uint16_t flags; uint32_t fflags; int64_t data; uint64_t udata; } kev;
static int64_t kq_ms(int64_t kq, const kev *ch, int nch, kev *ev, int nev, int ms) {
    int64_t ts[2] = { ms / 1000, (int64_t)(ms % 1000) * 1000000 };
    return sys(363, kq, S(ch), nch, S(ev), nev, S(ts));
}
static const char *notes(uint32_t f) {
    static char b[96]; static const char *n[] = { "DELETE", "WRITE", "EXTEND", "ATTRIB", "LINK", "RENAME", "REVOKE" };
    b[0] = 0;
    for (int i = 0; i < 7; i++) if (f >> i & 1) { if (b[0]) strcat(b, "|"); strcat(b, n[i]); }
    return b[0] ? b : "nothing";
}
static int64_t watch(int64_t kq, const char *p, int flags, uint32_t ff) {
    int64_t fd = sys(5, S(p), O_EVTONLY_, 0, 0, 0, 0);
    kev c = { (uint64_t)fd, -4, (uint16_t)(1 | flags), ff, 0, 0 };
    check(fd >= 0 && kq_ms(kq, &c, 1, NULL, 0, 0) == 0, "watch %s: fd %lld (errno %d)", p, (long long)fd, last_err);
    return fd;
}
// all that is told of fd until 400 ms pass with nothing
static void expect(int64_t kq, int64_t fd, uint32_t want, const char *what) {
    uint32_t got = 0; kev e[8]; int64_t n; ULONGLONG t0 = GetTickCount64(), t1 = 0;
    while ((n = kq_ms(kq, NULL, 0, e, 8, 400)) > 0)
        for (int64_t i = 0; i < n; i++) if ((int64_t)e[i].ident == fd) { got |= e[i].fflags; if (!t1) t1 = GetTickCount64(); }
    char w[96]; snprintf(w, sizeof w, "%s", notes(want));
    check(got == want, "%s: %s, want %s (%lld ms)", what, notes(got), w, (long long)(t1 ? t1 - t0 : 0));
}
static void put(int64_t fd, const char *t) { sys(4, fd, S(t), (int64_t)strlen(t), 0, 0, 0); }
#define ALL 0x7f
static int64_t watch_dirs(void) {
    sys(136, S("/private"), 0755, 0, 0, 0, 0); sys(136, S("/private/w"), 0755, 0, 0, 0, 0); sys(136, S("/private/w2"), 0755, 0, 0, 0, 0);
    return sys(362, 0, 0, 0, 0, 0, 0);
}
static void t_watchfile(void) {
    int64_t kq = watch_dirs();
    mk("/private/w/a", "one");
    int64_t a = watch(kq, "/private/w/a", 0x20, ALL);
    expect(kq, a, 0, "nothing done");
    int64_t f = sys(5, S("/private/w/a"), 1 | 8, 0, 0, 0, 0);
    put(f, "two"); expect(kq, a, 6, "append, writer still open");
    sys(199, f, 0, 0, 0, 0, 0); sys(6, f, 0, 0, 0, 0, 0); expect(kq, a, 0, "writer closes");
    f = sys(5, S("/private/w/a"), 2, 0, 0, 0, 0); put(f, "ONE"); expect(kq, a, 2, "overwrite in place"); sys(6, f, 0, 0, 0, 0, 0);
    sys(200, S("/private/w/a"), 1, 0, 0, 0, 0); expect(kq, a, 2 | 8, "truncate");
    sys(15, S("/private/w/a"), 0600, 0, 0, 0, 0); expect(kq, a, 8, "chmod");
    sys(236, S("/private/w/a"), S("user.x"), S("v"), 1, 0, 0); expect(kq, a, 8, "setxattr");
    sys(9, S("/private/w/a"), S("/private/w/a2"), 0, 0, 0, 0); expect(kq, a, 0x10, "link");
    sys(10, S("/private/w/a2"), 0, 0, 0, 0, 0); expect(kq, a, 0x10, "unlink its other name");
    sys(128, S("/private/w/a"), S("/private/w/b"), 0, 0, 0, 0); expect(kq, a, 0x20, "rename in the folder");
    sys(128, S("/private/w/b"), S("/private/w2/c"), 0, 0, 0, 0); expect(kq, a, 0x20, "rename to another folder");
    f = sys(5, S("/private/w2/c"), 1 | 8, 0, 0, 0, 0); put(f, "more"); sys(6, f, 0, 0, 0, 0, 0); expect(kq, a, 6, "append there");
    mk("/private/w2/new", "text"); sys(128, S("/private/w2/new"), S("/private/w2/c"), 0, 0, 0, 0);
    expect(kq, a, 1 | 0x10, "another file renamed over it");
    sys(6, a, 0, 0, 0, 0, 0);
}
static void t_watchdir(void) {
    int64_t kq = watch_dirs(), f;
    int64_t d = watch(kq, "/private/w", 0x20, ALL);
    expect(kq, d, 0, "folder: nothing done");
    mk("/private/w/x", "1"); expect(kq, d, 2, "folder: a file made");
    f = sys(5, S("/private/w/x"), 1 | 8, 0, 0, 0, 0); put(f, "2"); sys(6, f, 0, 0, 0, 0, 0); expect(kq, d, 0, "folder: a file in it written");
    sys(128, S("/private/w/x"), S("/private/w/y"), 0, 0, 0, 0); expect(kq, d, 2, "folder: a file renamed");
    sys(10, S("/private/w/y"), 0, 0, 0, 0, 0); expect(kq, d, 2, "folder: a file removed");
    sys(57, S("y"), S("/private/w/l"), 0, 0, 0, 0); expect(kq, d, 2, "folder: a link made"); sys(10, S("/private/w/l"), 0, 0, 0, 0, 0);
    expect(kq, d, 2, "folder: a link removed");
    sys(136, S("/private/w/s"), 0755, 0, 0, 0, 0); expect(kq, d, 2, "folder: a folder made");   // (XNU says LINK too)
    sys(137, S("/private/w/s"), 0, 0, 0, 0, 0); expect(kq, d, 2, "folder: a folder removed");
    sys(15, S("/private/w"), 0700, 0, 0, 0, 0); expect(kq, d, 8, "folder: chmod");
    sys(128, S("/private/w"), S("/private/w3"), 0, 0, 0, 0); expect(kq, d, 0x20, "folder: renamed");
    mk("/private/w3/z", "1"); expect(kq, d, 2, "folder: a file made after that"); sys(10, S("/private/w3/z"), 0, 0, 0, 0, 0); expect(kq, d, 2, "folder: and removed");
    sys(137, S("/private/w3"), 0, 0, 0, 0, 0); expect(kq, d, 1 | 0x10, "folder: removed");
    sys(6, d, 0, 0, 0, 0, 0);
}
static void t_watchflags(void) {
    int64_t kq = watch_dirs(), f;
    mk("/private/w2/o", "1");
    int64_t o = watch(kq, "/private/w2/o", 0x10, 2); kev e[4];
    f = sys(5, S("/private/w2/o"), 1 | 8, 0, 0, 0, 0); put(f, "2");
    int64_t n = kq_ms(kq, NULL, 0, e, 4, 1000); check(n == 1 && e[0].fflags == 2, "oneshot: %lld event, %s", (long long)n, notes(e[0].fflags));
    put(f, "3"); n = kq_ms(kq, NULL, 0, e, 4, 500); check(n == 0, "oneshot: no second one (%lld)", (long long)n);
    kev c = { (uint64_t)o, -4, 1, 2, 0, 0 };                // level: again and again until deleted
    kq_ms(kq, &c, 1, NULL, 0, 0); put(f, "4");
    n = kq_ms(kq, NULL, 0, e, 4, 1000); int64_t n2 = kq_ms(kq, NULL, 0, e, 4, 0); check(n == 1 && n2 == 1, "no EV_CLEAR: %lld, then %lld", (long long)n, (long long)n2);
    c.flags = 2; check(kq_ms(kq, &c, 1, NULL, 0, 0) == 0, "EV_DELETE"); check(kq_ms(kq, &c, 1, NULL, 0, 0) == -1 && last_err == 2, "EV_DELETE again: errno %d", last_err);
    kev bad1 = { 999, -4, 1, 2, 0, 0 }; check(kq_ms(kq, &bad1, 1, NULL, 0, 0) == -1 && last_err == 9, "a bad fd: errno %d", last_err);
    // many files, and what they cost at rest
    static int64_t many[300]; char p[64];
    for (int i = 0; i < 300; i++) { snprintf(p, sizeof p, "/private/w2/m%d", i); mk(p, "1"); many[i] = sys(5, S(p), O_EVTONLY_, 0, 0, 0, 0); kev k = { (uint64_t)many[i], -4, 0x21, ALL, 0, 0 }; kq_ms(kq, &k, 1, NULL, 0, 0); }
    FILETIME x, y, k0, u0, k1, u1; DWORD h0, h1; GetProcessTimes(GetCurrentProcess(), &x, &y, &k0, &u0); GetProcessHandleCount(GetCurrentProcess(), &h0);
    Sleep(4000);
    GetProcessTimes(GetCurrentProcess(), &x, &y, &k1, &u1);
    double ms = (double)((((uint64_t)k1.dwHighDateTime << 32 | k1.dwLowDateTime) - ((uint64_t)k0.dwHighDateTime << 32 | k0.dwLowDateTime)) +
                         (((uint64_t)u1.dwHighDateTime << 32 | u1.dwLowDateTime) - ((uint64_t)u0.dwHighDateTime << 32 | u0.dwLowDateTime))) / 1e4;
    for (int i = 0; i < 300; i++) sys(6, many[i], 0, 0, 0, 0, 0);
    GetProcessHandleCount(GetCurrentProcess(), &h1);
    check(1, "300 files watched: %.0f ms of CPU in 4 s; %lu handles, %lu after closing them", ms, h0, h1);
    sys(6, o, 0, 0, 0, 0, 0); sys(6, f, 0, 0, 0, 0, 0); sys(6, kq, 0, 0, 0, 0, 0);
}

static const struct { const char *name; void (*fn)(void); } tests[] = { { "copy", t_copy }, { "watchfile", t_watchfile }, { "watchdir", t_watchdir }, { "watchflags", t_watchflags } };
int main(int argc, char **argv) {
    if (argc < 2) { fprintf(stderr, "winfiles FOLDER [test ...]\n"); return 2; }
    SetEnvironmentVariableA("XNUWIN_NO_MOUNTS", "1");
    char m[LD_PATH];                                       // a root with xnuwin's own links, not Windows symlinks
    CreateDirectoryA(argv[1], NULL);
    snprintf(m, sizeof m, "%s\\.xnuwin", argv[1]); CreateDirectoryA(m, NULL);
    strcat(m, "\\shim-links"); CloseHandle(CreateFileA(m, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
    tls_idx = TlsAlloc();
    thread_init();
    bsd_init(argv[1]);
    for (size_t i = 0; i < sizeof tests / sizeof *tests; i++) {
        int run = argc == 2;
        for (int k = 2; k < argc; k++) if (!strcmp(argv[k], tests[i].name)) run = 1;
        if (run) { printf("-- %s\n", tests[i].name); tests[i].fn(); }
    }
    printf("%d failed\n", bad);
    fflush(stdout);
    ExitProcess(bad != 0);
}
