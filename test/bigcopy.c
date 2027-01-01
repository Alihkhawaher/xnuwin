// macOS x86_64 test program: a big block of data as XPC sends it, in one program: vm_copy, a memory entry that is a copy, a
// mapping with copy, vm_copy again; then writes on every side, a fork, and pieces given back (loader/bsd.c, "copies").
// Twice: with plain memory, and with memory aligned as malloc's regions are.
//   bigcopy [MB] [/usr/sbin/]     (default 9). Prints one line per check, exits 0 when all are right. With /usr/sbin/ in its
//   command line it counts as a daemon (loader/kern.c, stays), whose aligned memory is a view of a file (loader/filemem.c).
typedef unsigned long size_t;
typedef unsigned long long u64;
typedef struct FILE FILE;
extern FILE *__stderrp;
int fprintf(FILE *, const char *, ...);
int atoi(const char *);
void _exit(int) __attribute__((noreturn));
extern unsigned mach_task_self_;
int mach_vm_allocate(unsigned, u64 *, u64, int);
int mach_vm_deallocate(unsigned, u64, u64);
int mach_vm_copy(unsigned, u64, u64, u64);
int mach_vm_protect(unsigned, u64, u64, int, int);
int mach_make_memory_entry_64(unsigned, u64 *, u64, int, unsigned *, unsigned);
int mach_vm_map(unsigned, u64 *, u64, u64, int, unsigned, u64, int, int, int, unsigned);
int fork(void);
int waitpid(int, int *, int);
#define ME mach_task_self_
#define W(p, i) ((volatile u64 *)(p))[(i) / 8]
static int bad;
static void check(const char *what, int ok) { fprintf(__stderrp, "%s %s\n", ok ? "ok  " : "FAIL", what); if (!ok) bad = 1; }
static u64 n;
static int same(u64 p, u64 salt) {                 // every word but those at 3 MB + 64, which the tests change
    for (u64 i = 0; i < n; i += 8) if (i != 0x300040 && W(p, i) != i * 0x9E3779B97F4A7C15ull + salt) return 0;
    return 1;
}
static u64 mask;
static u64 fresh(void) {
    u64 p = 0;
    if (mask ? mach_vm_map(ME, &p, n, mask, 1, 0, 0, 0, 3, 7, 1) : mach_vm_allocate(ME, &p, n, 1)) _exit(2);
    return p;
}

static void all(void) {
    u64 src = fresh(), a = fresh();
    for (u64 i = 0; i < n; i += 8) W(src, i) = i * 0x9E3779B97F4A7C15ull + 1;
    check("vm_copy", !mach_vm_copy(ME, src, n, a) && same(a, 1));
    unsigned e = 0; u64 sz = n, m = 0, b = fresh();
    check("memory entry, a copy", !mach_make_memory_entry_64(ME, &sz, a, 0x200043, &e, 0) && sz == n);
    check("mapped with copy", !mach_vm_map(ME, &m, n, 0, 1, e, 0, 1, 3, 7, 1) && same(m, 1));
    check("vm_copy of the mapping", !mach_vm_copy(ME, m, n, b) && same(b, 1));
    W(a, 0x300040) = 11; W(m, 0x300040) = 22; W(b, 0x300040) = 33;
    check("each write stays where it was made", W(a, 0x300040) == 11 && W(m, 0x300040) == 22 && W(b, 0x300040) == 33 && W(src, 0x300040) == 0x300040 * 0x9E3779B97F4A7C15ull + 1);
    int pid = fork(), st = -1;
    if (!pid) {
        int ok = same(src, 1) && same(a, 1) && same(m, 1) && same(b, 1) && W(a, 0x300040) == 11 && W(m, 0x300040) == 22 && W(b, 0x300040) == 33;
        for (u64 i = 0; i < n; i += 0x80000) W(b, i) = 7;   // written before the fork and not
        for (u64 i = 0; i < n; i += 0x80000) ok &= W(b, i) == 7 && W(m, i) != 7;
        _exit(ok ? 0 : 1);
    }
    waitpid(pid, &st, 0);
    check("a fork child sees and writes its own", st == 0);
    check("the child's writes are not here", same(b, 1) && same(m, 1) && same(a, 1));
    check("a piece given back", !mach_vm_deallocate(ME, b + 0x400000, 0x100000) && W(b, 0x3ffff8) == 0x3ffff8 * 0x9E3779B97F4A7C15ull + 1 && W(b, 0x500000) == 0x500000 * 0x9E3779B97F4A7C15ull + 1);
    check("read-only and back, then written", !mach_vm_protect(ME, m, n, 0, 1) && !mach_vm_protect(ME, m, n, 0, 3) && (W(m, 0x300040) = 44) == 44 && same(m, 1));
    check("all given back", !mach_vm_deallocate(ME, m, n) && !mach_vm_deallocate(ME, a, n) && same(src, 1));
}

int main(int argc, char **argv) {
    n = (u64)(argc > 1 ? atoi(argv[1]) : 9) << 20;
    all();
    fprintf(__stderrp, "-- aligned to 1 MB\n");
    mask = 0xfffff;
    all();
    _exit(bad);
}
