// Windows libraries with static thread storage are loaded while other threads run macOS code (as a graphics driver does,
// minutes after its start). Windows then gives every thread a new array at TEB+0x58 and frees the old one: that field must
// never hold, or get back, anything of ours. Before: "loader crashed ... ntdll.dll+0x5498A" (Xcode). tlsload [threads]
extern int printf(const char *, ...), atoi(const char *), usleep(unsigned), getppid(void), pthread_create(void **, void *, void *(*)(void *), void *), pthread_join(void *, void **); extern long syscall(int, ...);
static volatile int stop; static volatile long turns;
static void *spin(void *a) {                                   // in macOS code nearly always, now and then in Windows'
    unsigned long x = (unsigned long)a + 1;
    while (!stop) { for (int i = 0; i < 200000; i++) x = x * 6364136223846793005ul + 1; getppid(); __sync_fetch_and_add(&turns, 1); }
    return (void *)(x | 1);
}
int main(int c, char **v) {
    static const char *dll[] = { "oleaut32.dll", "shell32.dll", "windows.storage.dll", "msctf.dll", "crypt32.dll", "cryptnet.dll", "shcore.dll", "dxcore.dll", "dwmapi.dll",
        "d3d11.dll", "dxgi.dll", "d2d1.dll", "dwrite.dll", "mfplat.dll", "wininet.dll", "urlmon.dll", "propsys.dll", "uiautomationcore.dll", "comctl32.dll", "winhttp.dll", "msxml6.dll", "taskschd.dll" };
    int n = c > 1 ? atoi(v[1]) : 24, got = 0; void *t[256];
    for (int i = 0; i < n; i++) pthread_create(&t[i], 0, spin, (void *)(long)i);
    usleep(100000);
    for (unsigned i = 0; i < sizeof dll / sizeof *dll; i++) {
        if (syscall(1000, 1, dll[i]) != -1) got++;
        usleep(5000);
        void *s; pthread_create(&s, 0, (void *(*)(void *))getppid, 0); pthread_join(s, 0);      // a thread that comes and goes meanwhile
    }
    long before = turns; usleep(300000);
    int alive = turns > before; stop = 1;
    for (int i = 0; i < n; i++) pthread_join(t[i], 0);
    printf("%s  %d threads, %d libraries loaded meanwhile\n", alive && got > 10 ? "ok" : "FAIL", n, got);
    return !(alive && got > 10);
}
