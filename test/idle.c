// macOS x86_64 test program: idle workqueue threads end, and what they kept in thread-specific data goes (loader/workq.c).
//   idle [seconds] [rounds]: eight blocks at once on eight threads, each thread with 16 MB of its own (as SkyLight's threads
//   keep a renderer); after seconds (default 8) at least six of the eight must have given it back. Then rounds (default 20)
//   of eight blocks about a second apart, for XNUWIN_WORKER_IDLE=1: work that arrives as threads end is not lost.
typedef unsigned long size_t;
typedef unsigned long long uint64_t;
typedef long long int64_t;
typedef struct FILE FILE;
extern FILE *__stderrp;
int fprintf(FILE *, const char *, ...);
#define say(...) fprintf(__stderrp, __VA_ARGS__)
void *dlopen(const char *, int);
void *dlsym(void *, const char *);
void _exit(int) __attribute__((noreturn));
int atoi(const char *);
int pthread_key_create(unsigned long *, void (*)(void *));
int pthread_setspecific(unsigned long, const void *);
void *pthread_getspecific(unsigned long);
void *malloc(size_t);
void free(void *);
int usleep(unsigned);
#define N 8
#define SIZE (16 << 20)

static unsigned long key;
static volatile int made, gone, in, done;
static void give_back(void *p) { free(p); __sync_add_and_fetch(&gone, 1); }
static void work(void *ctx) {
    (void)ctx;
    if (!pthread_getspecific(key)) {
        char *p = malloc(SIZE);
        for (int i = 0; i < SIZE; i += 4096) p[i] = 1;
        pthread_setspecific(key, p);
        __sync_add_and_fetch(&made, 1);
    }
    __sync_add_and_fetch(&in, 1);
    for (int i = 0; i < 2000 && in < N; i++) usleep(1000);   // all at once: a thread each
    __sync_add_and_fetch(&done, 1);
}

int main(int argc, char **argv) {
    int secs = argc > 1 ? atoi(argv[1]) : 8, rounds = argc > 2 ? atoi(argv[2]) : 20, bad = 0;
    void *sys = dlopen("/usr/lib/libSystem.B.dylib", 1);
    void *(*queue_create)(const char *, void *) = dlsym(sys, "dispatch_queue_create");
    void (*async)(void *, void *, void (*)(void *)) = dlsym(sys, "dispatch_async_f");
    if (!queue_create || !async || pthread_key_create(&key, give_back)) { say("setup failed\n"); _exit(2); }
    void *q[N];
    for (int i = 0; i < N; i++) q[i] = queue_create("idle", 0);   // serial queues of their own: overcommit, a thread each
    for (int r = 0; r <= rounds; r++) {
        in = done = 0;
        for (int i = 0; i < N; i++) async(q[i], 0, work);
        for (int i = 0; i < 5000 && done < N; i++) usleep(1000);
        if (done < N) { say("FAIL round %d: %d of %d blocks ran\n", r, done, N); bad = 1; break; }
        if (!r) {
            say("%d threads made theirs\n", made);
            for (int s = 1; s <= secs; s++) { usleep(1000000); say("%d s: %d given back\n", s, gone); }
            if (gone < made - 2) { say("FAIL: %d of %d given back\n", gone, made); bad = 1; }
        } else usleep(960000 + r % 10 * 8000);
    }
    say("%s: %d made, %d given back, %d rounds\n", bad ? "FAIL" : "ok", made, gone, rounds);
    _exit(bad);
}
