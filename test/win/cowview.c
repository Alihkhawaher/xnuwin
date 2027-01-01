// What Windows does with a read-only view of a section whose pages are made copy-on-write one piece at a time (bsd.c, the
// copies: LaunchServices' database in every program): the commit each step costs, that nobody else sees what is written,
// that such a view can take the place of private memory in one step, and what DiscardVirtualMemory gives back.
//   x86_64-w64-mingw32-clang -O1 -static -o cowview.exe cowview.c -lpsapi && cowview.exe
#include <windows.h>
#include <psapi.h>
#include <stdio.h>
#include <stdint.h>
#include <string.h>
#ifndef MEM_RESERVE_PLACEHOLDER
#define MEM_REPLACE_PLACEHOLDER 0x4000
#define MEM_RESERVE_PLACEHOLDER 0x40000
#endif
#ifndef MEM_PRESERVE_PLACEHOLDER
#define MEM_PRESERVE_PLACEHOLDER 2
#endif
typedef PVOID (WINAPI *va2_t)(HANDLE, PVOID, SIZE_T, ULONG, ULONG, void *, ULONG);
typedef PVOID (WINAPI *mv3_t)(HANDLE, HANDLE, PVOID, ULONG64, SIZE_T, ULONG, ULONG, void *, ULONG);
static double commit(void) { PROCESS_MEMORY_COUNTERS_EX c; GetProcessMemoryInfo(GetCurrentProcess(), (void *)&c, sizeof c); return c.PrivateUsage / 1048576.0; }
static double own(const uint8_t *p, size_t n) {            // of [p, p + n): MB in RAM that nobody shares
    size_t k = n >> 12, r = 0; PSAPI_WORKING_SET_EX_INFORMATION *w = calloc(k, sizeof *w);
    for (size_t i = 0; i < k; i++) w[i].VirtualAddress = (void *)(p + (i << 12));
    QueryWorkingSetEx(GetCurrentProcess(), w, (DWORD)(k * sizeof *w));
    for (size_t i = 0; i < k; i++) r += w[i].VirtualAttributes.Valid && !w[i].VirtualAttributes.Shared;
    free(w); return r / 256.0;
}
static int bad;
static void is(const char *what, int ok) { printf("%s  %s\n", ok ? "ok    " : "FAILED", what); bad += !ok; }
int main(void) {
    HMODULE k = GetModuleHandleA("kernelbase.dll");
    va2_t va2 = (va2_t)(void *)GetProcAddress(k, "VirtualAlloc2"); mv3_t mv3 = (mv3_t)(void *)GetProcAddress(k, "MapViewOfFile3");
    SIZE_T n = 0x8B3000; DWORD old;
    HANDLE sec = CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_EXECUTE_READWRITE, 0, (DWORD)n, NULL);
    uint8_t *w = MapViewOfFile(sec, FILE_MAP_WRITE, 0, 0, n); memset(w, 'a', n);
    double c0 = commit();
    uint8_t *v = MapViewOfFileEx(sec, FILE_MAP_READ, 0, 0, n, NULL);
    volatile int sum = 0; for (SIZE_T i = 0; i < n; i += 4096) sum += v[i];
    double c1 = commit(); printf("a read-only view of 8.7 MB: %+.2f MB committed\n", c1 - c0); is("a read-only view costs no commit", c1 - c0 < 0.2);
    is("its first MB made copy-on-write", VirtualProtect(v, 1 << 20, PAGE_WRITECOPY, &old));
    double c2 = commit(); printf("  %+.2f MB committed\n", c2 - c1); is("which costs that MB only", c2 - c1 > 0.9 && c2 - c1 < 1.2);
    v[5] = 'b'; is("a write there stays here", w[5] == 'a' && v[5] == 'b');
    printf("  in RAM of its own: %.2f MB\n", own(v, n));
    is("read-only again, then copy-on-write again: the write is kept", VirtualProtect(v, n, PAGE_READONLY, &old) && VirtualProtect(v, 1 << 20, PAGE_WRITECOPY, &old) && v[5] == 'b' && w[5] == 'a' && (v[6] = 'c') && w[6] == 'a');
    for (int lazy = 0; lazy < 2; lazy++) {                  // private memory of a placeholder, committed or only reserved, and written to
        uint8_t *p = va2(GetCurrentProcess(), NULL, n, MEM_RESERVE | MEM_RESERVE_PLACEHOLDER, PAGE_NOACCESS, NULL, 0);
        p = va2(GetCurrentProcess(), p, n, MEM_RESERVE | (lazy ? 0 : MEM_COMMIT) | MEM_WRITE_WATCH | MEM_REPLACE_PLACEHOLDER, lazy ? PAGE_NOACCESS : PAGE_READWRITE, NULL, 0);
        if (!lazy) p[0] = 'z';
        double a = commit();
        int freed = VirtualFree(p, n, MEM_RELEASE | MEM_PRESERVE_PLACEHOLDER);
        uint8_t *q = mv3(sec, GetCurrentProcess(), p, 0, n, MEM_REPLACE_PLACEHOLDER, PAGE_READONLY, NULL, 0);
        printf("%s memory swapped for a read-only view (error %lu): %+.2f MB committed\n", lazy ? "reserved" : "committed", q ? 0 : GetLastError(), commit() - a);
        is("the view is there and takes writes page by page", freed && q == p && q[0] == 'a' && VirtualProtect(q + 0x1000, 0x1000, PAGE_WRITECOPY, &old) && (q[0x1000] = 'x') && w[0x1000] == 'a');
        is("unmapped", UnmapViewOfFile(q));
    }
    // DiscardVirtualMemory: memory that a program has given back to its allocator (madvise)
    BOOL (WINAPI *dis)(PVOID, SIZE_T) = (void *)GetProcAddress(GetModuleHandleA("kernel32.dll"), "DiscardVirtualMemory");
    DWORD (WINAPI *disc)(PVOID, SIZE_T) = (void *)dis;
    uint8_t *p = va2(GetCurrentProcess(), NULL, 64 << 20, MEM_RESERVE | MEM_RESERVE_PLACEHOLDER, PAGE_NOACCESS, NULL, 0);
    p = va2(GetCurrentProcess(), p, 64 << 20, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH | MEM_REPLACE_PLACEHOLDER, PAGE_READWRITE, NULL, 0);
    memset(p, 7, 64 << 20); double before = own(p, 64 << 20), cb = commit();
    LARGE_INTEGER f, t0, t1; QueryPerformanceFrequency(&f); QueryPerformanceCounter(&t0);
    DWORD e = disc ? disc(p + 0x1000, (64 << 20) - 0x2000) : 1; QueryPerformanceCounter(&t1);
    printf("DiscardVirtualMemory of 64 MB: error %lu, %.2f ms, own in RAM %.1f -> %.1f MB, commit %+.1f MB, now reads %d\n", e, (t1.QuadPart - t0.QuadPart) * 1e3 / f.QuadPart, before, own(p, 64 << 20), commit() - cb, p[0x5000]);
    is("discarded, with write watch on, and its neighbours kept", !e && own(p, 64 << 20) < 1 && p[0] == 7 && p[(64 << 20) - 1] == 7 && (p[0x5000] = 9) == 9);
    printf(bad ? "%d FAILED\n" : "all passed\n", bad); return bad;
}
