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

static const struct { const char *name; void (*fn)(void); } tests[] = { { "copy", t_copy } };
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
