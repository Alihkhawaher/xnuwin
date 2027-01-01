// The memory of loader/filemem.c. Stacks: deep use of the main thread's and of other threads' (their lower part is a view of a
// file), many threads at once and one after the other, fork deep in a stack, and the child's stack as the parent left it.
// malloc's blocks of 40 KB (its 8 MB regions): what is written stays, in a fork's child too. A program in a folder
// x.framework has those regions in files, one elsewhere has not (kern.c, stays): run it from both.
//   stacks [rounds]      prints "stacks: ok" or what was wrong
#include <stddef.h>
typedef unsigned long pthread_t;
int printf(const char *, ...); int atoi(const char *); void _exit(int) __attribute__((noreturn));
int fork(void); int waitpid(int, int *, int); int getpid(void); int usleep(unsigned); long read(int, void *, size_t);
void *malloc(size_t); void *calloc(size_t, size_t); void free(void *);
int open(const char *, int, ...); int close(int);
int pthread_create(void **, const void *, void *(*)(void *), void *); int pthread_join(void *, void **);
static volatile int bad;

// Windows writes into pages nobody touched yet
static __attribute__((noinline)) void read_far(void) {
    char far[60000]; int f = open("/dev/zero", 0); long n = read(f, far, sizeof far); close(f);
    for (int i = 0; i < 60000; i += 999) if (far[i]) bad++;
    if (n != 60000) { printf("read into the stack: %ld\n", n); bad++; }
}
// Goes down `left` bytes in steps of 1 KB, each marked, and looks at the marks on the way back; at the bottom: fork, if asked
static __attribute__((noinline)) int deep(long left, int mark, int at_bottom) {
    volatile unsigned char a[1024];
    for (int i = 0; i < 1024; i++) a[i] = (unsigned char)(mark + i + left / 1024);
    int r = 0;
    if (left > 0) r = deep(left - 1100, mark, at_bottom);
    else if (at_bottom == 1) {
        int st = 0, p = fork();
        if (!p) return 100;                                  // the child climbs up through the parent's marks
        if (p < 0 || waitpid(p, &st, 0) != p || st != 100 << 8) { printf("fork at the bottom: pid %d, status 0x%x\n", p, st); bad++; }
    } else if (at_bottom == 2) read_far();
    for (int i = 0; i < 1024; i++) if (a[i] != (unsigned char)(mark + i + left / 1024)) { bad++; return r ? 99 : 0; }
    return r;
}
static void *thread(void *p) {
    long k = (long)p;
    int r = deep(k & 1 ? 330000 : 20000, (int)k, k % 7 == 3 ? 1 : k % 7 == 5 ? 2 : 0);
    if (r) _exit(bad ? 98 : r);
    return p;
}
enum { BLOCKS = 600, WORDS = 5000 };                        // 24 MB: three regions
static long *b[BLOCKS];
static int heap_bad(void) {
    int n = 0;
    for (int i = 0; i < BLOCKS; i++) for (int k = 0; b[i] && k < WORDS; k += 7) n += b[i][k] != i * 100000L + k;
    return n;
}
static void heap(void) {
    for (int i = 0; i < BLOCKS; i++) {
        b[i] = i & 1 ? malloc(WORDS * 8) : calloc(WORDS, 8);
        if (!(i & 1)) for (int k = 0; k < WORDS; k++) if (b[i][k]) { printf("calloc: not zero\n"); bad++; break; }
        for (int k = 0; k < WORDS; k++) b[i][k] = i * 100000L + k;
    }
    for (int i = 0; i < BLOCKS; i += 3) { free(b[i]); b[i] = 0; }
    int st = 0, p = fork();
    if (!p) {
        int n = heap_bad();
        for (int i = 0; i < BLOCKS; i += 3) { b[i] = malloc(WORDS * 8); for (int k = 0; k < WORDS; k++) b[i][k] = i * 100000L + k; }
        _exit(n || heap_bad() ? 1 : 42);
    }
    if (waitpid(p, &st, 0) != p || st != 42 << 8) { printf("heap in the child: status 0x%x\n", st); bad++; }
    if (heap_bad()) { printf("heap: changed\n"); bad++; }
    for (int i = 0; i < BLOCKS; i++) free(b[i]);
}
int main(int argc, char **argv) {
    int rounds = argc > 1 ? atoi(argv[1]) : 10, r;
    if ((r = deep(7000000, 1, 1))) _exit(bad ? 98 : r);
    if ((r = deep(3000000, 2, 2))) _exit(97);
    if (bad) printf("main thread: %d wrong\n", bad);
    heap(); heap();
    for (int n = 0; n < rounds; n++) {
        void *t[24], *v;
        for (long i = 0; i < 24; i++) if (pthread_create(&t[i], 0, thread, (void *)(i + 24L * n))) { printf("no thread\n"); return 1; }
        for (long i = 0; i < 24; i++) if (pthread_join(t[i], &v) || (long)v != i + 24L * n) { printf("join %ld\n", i); bad++; }
    }
    printf(bad ? "stacks: %d WRONG\n" : "stacks: ok\n", bad);
    return !!bad;
}
