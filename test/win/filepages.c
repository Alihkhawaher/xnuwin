// Windows alone: can a program tell which pages of its view of a sparse file were ever written, without reading them? (loader/fork.c)
//   filepages FILE     (made, and deleted at the end). x86_64-w64-mingw32-clang -O1 -o filepages.exe test/win/filepages.c -lpsapi
// Yes: NTFS gives the file space for a page when it is first touched in a view that may be written to, by reading too, in steps
// of 64 KB (FSCTL_QUERY_ALLOCATED_RANGES), not when it is written back. The working set alone forgets pages that went out.
#include <windows.h>
#include <winioctl.h>
#include <psapi.h>
#include <stdio.h>
#define SIZE (8u << 20)
#define PAGES (SIZE >> 12)
static HANDLE f; static unsigned char *v; static int bad;
static PSAPI_WORKING_SET_EX_INFORMATION ws[PAGES];
static double ms(void) { LARGE_INTEGER c, q; QueryPerformanceCounter(&c); QueryPerformanceFrequency(&q); return 1e3 * (double)c.QuadPart / (double)q.QuadPart; }
static double rss(void) { PROCESS_MEMORY_COUNTERS m; GetProcessMemoryInfo(GetCurrentProcess(), &m, sizeof m); return (double)m.WorkingSetSize / 1048576; }
static void trim(void) { SetProcessWorkingSetSize(GetCurrentProcess(), (SIZE_T)-1, (SIZE_T)-1); }
static int look(const char *what, int lo, int hi) {        // pages [lo, hi) were written; how many of them, and of the others, look used
    static unsigned char used[PAGES]; int in = 0, space = 0, miss = 0, extra = 0;
    double t = ms();
    memset(used, 0, sizeof used);
    for (int i = 0; i < PAGES; i++) ws[i].VirtualAddress = v + ((size_t)i << 12);
    QueryWorkingSetEx(GetCurrentProcess(), ws, sizeof ws);
    for (int i = 0; i < PAGES; i++) {
        if (ws[i].VirtualAttributes.Valid) in++;
    }
    FILE_ALLOCATED_RANGE_BUFFER q = { .Length.QuadPart = SIZE }, r[64]; DWORD n = 0;
    if (!DeviceIoControl(f, FSCTL_QUERY_ALLOCATED_RANGES, &q, sizeof q, r, sizeof r, &n, NULL)) printf("ranges: error %lu\n", GetLastError());
    for (DWORD k = 0; k < n / sizeof *r; k++)
        for (LONGLONG a = r[k].FileOffset.QuadPart >> 12; a < (r[k].FileOffset.QuadPart + r[k].Length.QuadPart) >> 12; a++) { used[a] = 1; space++; }
    t = ms() - t;
    for (int i = 0; i < PAGES; i++) if (i >= lo && i < hi) miss += !used[i]; else extra += used[i];
    printf("%s %-46s written %4d: missed %d, others taken for used %d   (working set %d, file space %d; %.2f ms)\n",
           miss ? "FAIL" : "ok  ", what, hi - lo, miss, extra, in, space, t);
    bad |= miss;
    return extra;
}
int main(int argc, char **argv) {
    if (argc < 2) return 2;
    DWORD n; LARGE_INTEGER sz = { .QuadPart = SIZE };
    f = CreateFileA(argv[1], GENERIC_READ | GENERIC_WRITE | DELETE, 7, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_TEMPORARY | FILE_FLAG_DELETE_ON_CLOSE, NULL);
    DeviceIoControl(f, FSCTL_SET_SPARSE, NULL, 0, NULL, 0, &n, NULL); SetFilePointerEx(f, sz, NULL, FILE_BEGIN); SetEndOfFile(f);
    HANDLE s = CreateFileMappingA(f, NULL, PAGE_READWRITE, 0, 0, NULL);
    v = MapViewOfFile(s, FILE_MAP_WRITE, 0, 0, 0);
    if (!v) return printf("no view: %lu\n", GetLastError()), 2;
    look("nothing written", 0, 0);
    for (int i = 100; i < 300; i++) v[i << 12] = 1;
    look("200 pages written", 100, 300);
    trim(); look("out of the working set", 100, 300);
    v[150 << 12] = 2; trim(); look("one written again, out again", 100, 300);
    FlushViewOfFile(v, 0); FlushFileBuffers(f); trim(); look("written to the file", 100, 300);
    for (int i = 300; i < 700; i++) v[i << 12] = 3;
    for (int k = 0; k < 200; k++) {                        // pages going out and to the file while we look
        if (k == 0) CloseHandle(CreateThread(NULL, 0, (LPTHREAD_START_ROUTINE)(void *)trim, NULL, 0, NULL));
        if (k % 50 == 0) { trim(); look("while they go", 100, 700); FlushViewOfFile(v + ((size_t)(300 + k) << 12), 50 << 12); }
    }
    trim();
    double a = rss(), t = ms(); long long sum = 0;
    for (int i = 0; i < PAGES; i++) for (int k = 0; k < 512; k++) if (((volatile long long *)(v + ((size_t)i << 12)))[k]) { sum++; break; }
    printf("     reading all pages instead: %.2f ms, working set %+.1f MB, %lld not zero\n", ms() - t, rss() - a, sum);
    look("after reading all", 100, 700);
    printf("%s\n", bad ? "FAIL" : "all right");
    return bad != 0;
}
