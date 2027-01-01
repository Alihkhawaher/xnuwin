// A thread's exception ports can be asked for (none is set) and set, on the own thread and on another one: Spotlight's index does both
// on each of its threads and aborts when one fails (managedcorespotlightd; Photos' import waits for it).      clang -o threadexc threadexc.c
typedef unsigned u; extern int printf(const char *, ...), pthread_create(void **, void *, void *(*)(void *), void *); extern u mach_thread_self(void), pthread_mach_thread_np(void *), sleep(u);
extern int thread_get_exception_ports(u, u, u *, u *, u *, int *, int *), thread_set_exception_ports(u, u, u, int, int);
static void *rest(void *a) { sleep(60); return a; }
static int one(u t, const char *who) {
    u masks[32], n = 32, ports[32]; int behav[32], flav[32], g = thread_get_exception_ports(t, 0x22, masks, &n, ports, behav, flav), set = 0; char *ok;
    for (u i = 0; !g && i < n; i++) set += ports[i] != 0;
    int s = thread_set_exception_ports(t, 0x22, 0, (int)0x80000001, 6), bad = g || s || n > 32 || set; ok = bad ? "FAIL" : "ok  ";
    printf("%s %s: get %d (%u entries, %d ports), set %d\n", ok, who, g, n, set, s); return bad;
}
int main(void) { void *p; pthread_create(&p, 0, rest, 0); return one(mach_thread_self(), "own thread") | one(pthread_mach_thread_np(p), "another thread"); }
