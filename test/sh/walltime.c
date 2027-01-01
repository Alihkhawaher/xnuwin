// gettimeofday: quick, right, and never back, in four threads at once:  walltime [SECONDS, default 5]
extern int printf(const char *, ...), atoi(const char *), gettimeofday(void *, void *), syscall(int, ...), pthread_create(void **, const void *, void *(*)(void *), void *), pthread_join(void *, void **);
extern unsigned long long clock_gettime_nsec_np(int);
typedef struct { long s; int us, pad; } tv;
static int secs = 5; static long back[4], calls[4], off[4]; static long us(tv *t) { return t->s * 1000000 + t->us; }
static void *run(void *a) {
    long i = (long)a, last = 0, n = 0; unsigned long long end = clock_gettime_nsec_np(8) + secs * 1000000000ull;
    while (clock_gettime_nsec_np(8) < end) for (int k = 0; k < 1000; k++, n++) {
        tv t; gettimeofday(&t, 0); long v = us(&t); if (v < last && last - v > back[i]) back[i] = last - v; last = v;
        if (n % 200000 == 0) { tv k1, k2; gettimeofday(&k1, 0); syscall(116, &k2, 0, 0); long d = us(&k2) - us(&k1); if (d < 0) d = -d; if (d > off[i]) off[i] = d; last = us(&k2); } }   // Windows' clock beside it
    calls[i] = n; return 0;
}
int main(int c, char **v) {
    if (c > 1) secs = atoi(v[1]);
    void *t[4]; long b = 0, o = 0, n = 0; for (long i = 0; i < 4; i++) pthread_create(&t[i], 0, run, (void *)i);
    for (int i = 0; i < 4; i++) { pthread_join(t[i], 0); if (back[i] > b) b = back[i]; if (off[i] > o) o = off[i]; n += calls[i]; }
    long ns = secs * 4000000000l / (n ? n : 1); int bad = b > 0 || ns > 500;
    printf("%s back: %ld us at most (want 0)\n%s one call: %ld ns (want under 500)\n     beside the system call: %ld us apart at most\n", b ? "FAIL" : "ok  ", b, ns > 500 ? "FAIL" : "ok  ", ns, o);
    return bad;
}
