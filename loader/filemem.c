// Memory that Windows has not promised to anybody: a view of a file. First of all stacks. A stack must be there before it is touched: Windows puts an
// exception's record on the thread's own stack, so none can be committed as it is touched, and guard pages need the
// two TEB slots in which macOS keeps its own thread data. Committed whole, 8 MB for each main thread and 0.5 MB for
// each other one, the stacks of a desktop's 130 programs took 1.4 GB of the commit limit, of which 60 MB was used.
// So only a stack's top is private memory; the rest is a view of a sparse file of the process's own, deleted when it
// ends: Windows fetches its pages by itself, without an exception, and charges nothing for them. Where that cannot be
// (no sparse files, an old Windows) the stack is committed whole, as before. XNUWIN_FILE_MEMORY=0: always so.
//
// The same for malloc's regions (8 MB for small sizes, 1 MB for tiny ones) in programs that stay: reserved and committed as they are
// touched (mem.c) costs an exception for each piece, which programs that draw cannot have (kern.c, lazy_tag), so theirs
// were committed whole: 1.6 GB of the commit limit in a desktop.
//
// Freed file space is given out again as it is, to stacks only: a stack, unlike other memory, may start with old bytes
// in it (libpthread itself hands used stacks to new threads).
#include <stdio.h>
#include <stdlib.h>
#include "xnuwin.h"
#include <winioctl.h>
#include "mem.h"

#define UNIT   0x10000ull
#define UNITS  512                      // of a file: 32 MB
#define FILES  16
#define VIEWS  1024
static struct { HANDLE sec, file; uint8_t used[UNITS]; } files[FILES];   // used: 0 never, 1 now, 2 before
static int nfiles, refused, on = -1;
static struct { uint64_t addr, size; uint16_t file, unit; } views[VIEWS];
static int nviews;
static SRWLOCK lk = SRWLOCK_INIT;
extern const char *xnuwin_root(void);

static int file_new(void) {
    char p[LD_PATH + 64];
    DWORD n;
    if (nfiles == FILES || refused) return 0;
    snprintf(p, sizeof p, "%s\\.xnuwin\\memory", xnuwin_root());
    CreateDirectoryA(p, NULL);
    snprintf(p + strlen(p), sizeof p - strlen(p), "\\%lu-%d", GetCurrentProcessId(), nfiles);
    HANDLE f = CreateFileA(p, GENERIC_READ | GENERIC_WRITE | DELETE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, CREATE_ALWAYS,
                           FILE_ATTRIBUTE_TEMPORARY | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED | FILE_FLAG_DELETE_ON_CLOSE, NULL);
    if (f == INVALID_HANDLE_VALUE) { refused = 1; return 0; }
    LARGE_INTEGER sz = { .QuadPart = UNIT * UNITS };
    HANDLE s = NULL;
    if (DeviceIoControl(f, FSCTL_SET_SPARSE, NULL, 0, NULL, 0, &n, NULL) && SetFilePointerEx(f, sz, NULL, FILE_BEGIN) && SetEndOfFile(f))
        s = CreateFileMappingA(f, NULL, PAGE_READWRITE, 0, 0, NULL);
    if (!s) { CloseHandle(f); refused = 1; return 0; }
    files[nfiles].file = f;             // f stays open: the file goes with the process
    files[nfiles++].sec = s;
    return 1;
}

static int wanted(void) {
    if (on < 0) { const char *v = getenv("XNUWIN_FILE_MEMORY"); on = !v || strcmp(v, "0"); }
    return on && !refused;
}

// A view of `size` bytes in the placeholder at `at`; zero: of zeros only
static int view_new(uint64_t at, uint64_t size, int zero) {
    int want = (int)(size / UNIT), ok = 0;
    AcquireSRWLockExclusive(&lk);
    for (int f = 0; !ok && nviews < VIEWS && want <= UNITS && (f < nfiles || file_new()); f++)
        for (int u = 0, run = 0; u < UNITS; u++) {
            run = files[f].used[u] == 1 || (zero && files[f].used[u]) ? 0 : run + 1;
            if (run < want) continue;
            u -= want - 1;
            if (place_view(at, size, files[f].sec, (uint64_t)u * UNIT)) {
                memset(files[f].used + u, 1, (size_t)want);
                views[nviews].addr = at; views[nviews].size = size;
                views[nviews].file = (uint16_t)f; views[nviews++].unit = (uint16_t)u;
                ok = 1;
            }
            break;
        }
    ReleaseSRWLockExclusive(&lk);
    return ok;
}

// The view that starts at addr goes: its size (0: there is none). hold: its addresses stay held
static uint64_t view_free(uint64_t addr, uint64_t size, int hold) {
    uint64_t was = 0;
    AcquireSRWLockExclusive(&lk);
    for (int i = 0; i < nviews; i++)
        if (views[i].addr == addr && views[i].size <= size) {
            was = views[i].size;
            mem_untrack(addr);
            if (hold) place_unview(addr); else UnmapViewOfFile((void *)addr);
            memset(files[views[i].file].used + views[i].unit, 2, (size_t)(was / UNIT));
            views[i] = views[--nviews];
            break;
        }
    ReleaseSRWLockExclusive(&lk);
    return was;
}

// A stack of `size` bytes, its highest `own` ones (at least) private memory. All of it is tracked (mem.c), in two parts.
void *stack_alloc(uint64_t size, uint64_t own) {
    size = (size + 0xFFF) & ~0xFFFull;
    uint64_t low = size > own ? (size - own) & ~(UNIT - 1) : 0, at;
    if (low && wanted() && (at = place_split_aligned(size, low, 0))) {
        if (view_new(at, low, 0)) {
            if (place_fill(at + low, size - low)) {
                mem_track(at, low, MR_STACKFILE);
                mem_track(at + low, size - low, MR_STACK);
                return (void *)at;
            }
            view_free(at, low, 0);
        } else VirtualFree((void *)at, 0, MEM_RELEASE);
        VirtualFree((void *)(at + low), 0, MEM_RELEASE);
    }
    void *p = place_alloc(NULL, size, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
    if (p) mem_track((uint64_t)p, size, MR_STACK);
    return p;
}

uint64_t filemem_free(uint64_t addr, uint64_t size) { return view_free(addr, size, 0); }
int filemem_hold(uint64_t addr, uint64_t size) { return view_free(addr, size, 1) == size; }
int filemem_has(uint64_t addr) {
    int y = 0;
    AcquireSRWLockShared(&lk);
    for (int i = 0; i < nviews && !y; i++) y = addr >= views[i].addr && addr < views[i].addr + views[i].size;
    ReleaseSRWLockShared(&lk);
    return y;
}

// `size` bytes of zeros, aligned; NULL: not this way
void *filemem_alloc(uint64_t size, uint64_t align) {
    uint64_t at;
    if ((size & (UNIT - 1)) || !wanted() || !(at = place_split_aligned(size, 0, align))) return NULL;
    if (view_new(at, size, 1)) { mem_track(at, size, MR_HEAPFILE); return (void *)at; }
    VirtualFree((void *)at, 0, MEM_RELEASE);
    return NULL;
}

// The pages of the view at addr that were ever touched (used[page] = 1), without touching the others: NTFS gives a sparse
// file space for a page when it first comes into a view that may be written to, so the file knows (test/win/filepages.c), in
// steps of 64 KB, also of pages that are no longer in RAM. 0: not known (then a page in RAM without space in the file:
// another file system).
int filemem_used(uint64_t addr, uint64_t size, uint8_t *used) {
    static FILE_ALLOCATED_RANGE_BUFFER r[UNITS];             // (one fork at a time: lk)
    FILE_ALLOCATED_RANGE_BUFFER q;
    DWORD n = 0;
    int ok = 0;
    AcquireSRWLockExclusive(&lk);
    for (int i = 0; i < nviews; i++) {
        if (views[i].addr != addr || views[i].size != size) continue;
        uint64_t at = views[i].unit * UNIT;
        q.FileOffset.QuadPart = (LONGLONG)at; q.Length.QuadPart = (LONGLONG)size;
        ok = DeviceIoControl(files[views[i].file].file, FSCTL_QUERY_ALLOCATED_RANGES, &q, sizeof q, r, sizeof r, &n, NULL) != 0;
        for (DWORD k = 0; ok && k < n / sizeof *r; k++) {
            uint64_t s = (uint64_t)r[k].FileOffset.QuadPart, e = s + (uint64_t)r[k].Length.QuadPart;
            if (s < at) s = at;
            if (e > at + size) e = at + size;
            for (uint64_t a = s >> 12; a < (e + 0xFFF) >> 12; a++) used[a - (at >> 12)] = 1;
        }
        break;
    }
    ReleaseSRWLockExclusive(&lk);
    return ok;
}

// fork's child: the same part at the same address, in a file of its own
int filemem_fork(uint64_t addr, uint64_t size) {
    if (!place_hold(addr, size)) return 0;
    if (view_new(addr, size, 1)) return 1;
    VirtualFree((void *)addr, 0, MEM_RELEASE);
    return 0;
}
