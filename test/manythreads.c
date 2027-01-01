// A program that has made and joined many threads forks: does the child still get memory that was made after them?
//   manythreads [THREADS]     (default 10000; the loader's table of regions, which a fork copies, has 8192 places)
//   bash tools/xnuwin/macc.sh test/manythreads.c OUT; run it from a folder x.framework too (there a thread's stack has two parts)
// Exits 0 when the child has it. "memory region table full" from the loader: ended threads left their regions behind.
extern int printf(const char *, ...), atoi(const char *), pthread_create(void **, void *, void *(*)(void *), void *), pthread_join(void *, void **);
extern int fork(void), waitpid(int, int *, int);
extern void *mmap(void *, unsigned long, int, int, int, long), _exit(int);
static void *one(void *a) { volatile char on_stack[9000]; for (int i = 0; i < 9000; i += 100) on_stack[i] = 1; return (char *)a + on_stack[100]; }
int main(int c, char **v) {
    int n = c > 1 ? atoi(v[1]) : 10000, wrong = 0, st = -1;
    for (long i = 0; i < n; i++) { void *t, *r = 0; if (pthread_create(&t, 0, one, (void *)i)) { wrong++; continue; } pthread_join(t, &r); wrong += r != (char *)i + 1; }
    long *p[20];
    for (int k = 0; k < 20; k++) { p[k] = mmap(0, 0x40000, 3, 0x1002, -1, 0); for (int i = 0; i < 0x8000; i += 64) p[k][i] = k * 100000 + i; }
    int pid = fork();
    if (!pid) { int bad = 0; for (int k = 0; k < 20; k++) for (int i = 0; i < 0x8000; i += 64) bad += p[k][i] != k * 100000 + i; _exit(bad ? 1 : 0); }
    int w = pid > 0 ? waitpid(pid, &st, 0) : -1;
    int ok = !wrong && pid > 0 && w == pid && !st;
    printf("%s   %d threads, %d wrong; fork %d, the child's status 0x%x\n", ok ? "ok" : "FAIL", n, wrong, pid > 0, st);
    return !ok;
}
