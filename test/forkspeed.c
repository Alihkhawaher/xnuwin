// macOS x86_64 test program: what a fork costs a program with a heap (loader/fork.c).
//   forkspeed [MB] [forks] [block] [seconds]     (default 24 MB, 20 forks, blocks of 40000 bytes, 0 s): fills MB of malloc blocks, gives a third
//   back, and forks; each child checks every block. Prints the first fork, the middle one of the others, and the slowest, in
//   ms, from the call to its return and to the child's end. Exits 0 when all children found their data. seconds: it waits so long
// before the forks and after them, for a look at its memory (and to take it out of RAM: the forks must find it all the same).
// A program in a folder x.framework has malloc's regions in files, one elsewhere has not (kern.c, stays): run it from both.
typedef unsigned long size_t; typedef unsigned long long u64;
int printf(const char *, ...); int atoi(const char *); void _exit(int) __attribute__((noreturn));
int usleep(unsigned); int fork(void); int waitpid(int, int *, int); void *malloc(size_t); void free(void *);
u64 mach_absolute_time(void);              // ns here (commpage)
static int size = 40000, count;
static u64 **b;
static int wrong(void) {
    int n = 0;
    for (int i = 0; i < count; i++) for (int k = 0; b[i] && k < size / 8; k += 64) n += b[i][k] != (u64)i * 1000003 + (u64)k + 1;
    return n;
}
static double middle(double *t, int n) {   // sorts
    for (int i = 1; i < n; i++) for (int k = i; k && t[k] < t[k - 1]; k--) { double x = t[k]; t[k] = t[k - 1]; t[k - 1] = x; }
    return t[n / 2];
}
int main(int argc, char **argv) {
    int mb = argc > 1 ? atoi(argv[1]) : 24, forks = argc > 2 ? atoi(argv[2]) : 20, bad = 0;
    if (argc > 3) size = atoi(argv[3]);
    int wait = argc > 4 ? atoi(argv[4]) : 0;
    static double call[1000], all[1000];
    if (forks < 2 || forks > 1000) forks = 20;
    count = (int)(((u64)mb << 20) / (u64)size);
    b = malloc(sizeof *b * (size_t)count);
    for (int i = 0; i < count; i++) { b[i] = malloc((size_t)size); for (int k = 0; k < size / 8; k++) b[i][k] = (u64)i * 1000003 + (u64)k + 1; }
    for (int i = 0; i < count; i += 3) { free(b[i]); b[i] = 0; }
    if (wait) usleep((unsigned)wait * 1000000);
    for (int i = 0; i < forks; i++) {
        u64 t = mach_absolute_time();
        int st = 0, p = fork();
        if (!p) _exit(wrong() ? 1 : 0);
        call[i] = (double)(mach_absolute_time() - t) / 1e6;
        if (p < 0 || waitpid(p, &st, 0) != p || st) { printf("FAIL fork %d: pid %d, status 0x%x\n", i, p, st); bad = 1; }
        all[i] = (double)(mach_absolute_time() - t) / 1e6;
    }
    double c0 = call[0], a0 = all[0], c = middle(call + 1, forks - 1), a = middle(all + 1, forks - 1);
    printf("%s   %d MB, %d forks: first %.1f (with the child %.1f), middle %.1f (%.1f), slowest %.1f (%.1f) ms\n", bad ? "FAIL" : "ok", mb, forks,
           c0, a0, c, a, call[forks - 1], all[forks - 1]);
    if (wait) usleep((unsigned)wait * 1000000);
    return bad;
}
