// Tests of the copies that are views until they are written to (loader/bsd.c, "copies"), on Windows alone: no macOS code
// runs. It sends the loader the Mach messages that libxpc and LaunchServices send, with a xnuwin-server of its own.
//   bash test/copies.sh OUT_FOLDER       builds and runs it
// XNUWIN_COPY_VIEWS=0: the same answers, more memory.
#define main loader_main
#include "../loader/xnuwin.c"
#undef main
#include "../loader/kern.c"
#include <psapi.h>
int bsd_syscall(uint32_t n, int64_t a1, int64_t a2, int64_t a3, int64_t a4, int64_t a5, int64_t a6, int64_t *val, int *err);

#define MB (1ull << 20)
#define SIZE 0x8b4123ull               // about LaunchServices' database: not whole pages
#define WHOLE ((SIZE + 0xFFF) & ~0xFFFull)
static int bad;
static swapblk *me;
static void check(int ok, const char *fmt, ...) {
    va_list ap; va_start(ap, fmt);
    printf(ok ? "ok    " : "FAIL  "); vprintf(fmt, ap); printf("\n"); fflush(stdout);
    va_end(ap);
    if (!ok) bad++;
}
static double own_mb(void) {           // what this process has of the commit limit
    PROCESS_MEMORY_COUNTERS_EX c = { .cb = sizeof c };
    GetProcessMemoryInfo(GetCurrentProcess(), (PROCESS_MEMORY_COUNTERS *)&c, sizeof c);
    return (double)c.PrivateUsage / MB;
}
static double all_mb(void) {           // all of Windows', page-file sections too (other programs move it a little)
    PERFORMANCE_INFORMATION p = { .cb = sizeof p };
    GetPerformanceInfo(&p, sizeof p);
    return (double)p.CommitTotal * 4096 / MB;
}

// ---- the calls, as macOS makes them ----
static uint32_t reply;
static void head(uint8_t *m, int id, uint32_t size, uint32_t object) {
    memset(m, 0, 256);
    mach_msg_header_t *h = (void *)m;
    h->msgh_bits = 0x1513 | (object != ~0u ? MACH_MSGH_BITS_COMPLEX : 0);
    h->msgh_size = size; h->msgh_remote_port = task_port_name ? task_port_name : 0x103; h->msgh_local_port = reply; h->msgh_id = id;
    if (object != ~0u) { *(uint32_t *)(m + 24) = 1; *(uint32_t *)(m + 28) = object; m[38] = 19; }
}
static int64_t send_msg(uint8_t *m, uint32_t size) {
    int id = ((mach_msg_header_t *)m)->msgh_id;
    int64_t r = !local_vm_msg(me, m, size, m, 256, 3);         // (mach_msg2, trap 47, asks it first)
    if (r || *(int32_t *)(m + 32) && !(m[3] & 0x80)) printf("      (message %d: 0x%llx, answer %d with %d)\n", id, (unsigned long long)r, ((mach_msg_header_t *)m)->msgh_id, *(int32_t *)(m + 32));
    return r;
}
static uint32_t entry_of(void *p, uint64_t size, int perm) {   // mach_make_memory_entry_64
    uint8_t m[256]; head(m, 4817, 68, 0);
    *(uint64_t *)(m + 48) = size; *(uint64_t *)(m + 56) = (uint64_t)p; *(int32_t *)(m + 64) = perm;
    if (send_msg(m, 68) || ((mach_msg_header_t *)m)->msgh_id != 4917 || !(m[3] & 0x80)) return 0;
    return *(uint32_t *)(m + 28);
}
static uint8_t *map_entry(uint32_t e, uint64_t size, int copy, int prot) {   // mach_vm_map, anywhere
    uint8_t m[256]; head(m, 4811, 100, e);
    *(uint64_t *)(m + 56) = size; *(int32_t *)(m + 72) = 1; *(int32_t *)(m + 84) = copy; *(int32_t *)(m + 88) = prot; *(int32_t *)(m + 92) = 7;
    if (send_msg(m, 100) || *(int32_t *)(m + 32)) return NULL;
    return *(uint8_t **)(m + 36);
}
static int copy_mem(const void *from, uint64_t size, void *to) {   // vm_copy
    uint8_t m[256]; head(m, 3808, 56, ~0u);
    *(uint64_t *)(m + 32) = (uint64_t)from; *(uint64_t *)(m + 40) = size; *(uint64_t *)(m + 48) = (uint64_t)to;
    return send_msg(m, 56) ? -1 : *(int32_t *)(m + 32);
}
static int64_t trap(uint32_t n, int64_t a2, int64_t a3, int64_t a4, int64_t a5, int64_t a6) { uint64_t s[8] = { 0 }; return mach_trap(me, n, 0x103, a2, a3, a4, a5, a6, s); }
static uint8_t *alloc_mem(uint64_t size) { uint64_t a = 0; return trap(10, (int64_t)&a, (int64_t)size, 1 | 43 << 24, 0, 0) ? NULL : (uint8_t *)a; }
static int free_mem(void *p, uint64_t size) { return !trap(12, (int64_t)p, (int64_t)size, 0, 0, 0); }
static int protect(void *p, uint64_t size, int prot) { return !trap(14, (int64_t)p, (int64_t)size, 0, prot, 0); }
static uint8_t byte_at(uint64_t i) { return (uint8_t)(i * 2654435761u >> 24); }
static void fill(uint8_t *p, uint64_t n) { for (uint64_t i = 0; i < n; i++) p[i] = byte_at(i); }
static int64_t wrong(const uint8_t *p, uint64_t n) { for (uint64_t i = 0; i < n; i++) if (p[i] != byte_at(i)) return (int64_t)i; return -1; }   // the first other byte
static int is_view(const void *p) { MEMORY_BASIC_INFORMATION m; return VirtualQuery(p, &m, sizeof m) && m.Type == MEM_MAPPED; }

static uint8_t *many;                  // written by four threads at once, a byte in each page
static DWORD WINAPI writer(void *k) { for (uint64_t i = (uint64_t)k; i < WHOLE; i += 4096) many[i] = (uint8_t)(uint64_t)k; return 0; }

// The child of a fork, as far as the views go: they are taken over at the parent's addresses. Exit code: 0 all well, 1 an
// address was taken (Windows put something there: try again), else what was wrong
typedef struct { int n; uint64_t clean, ro; fork_fview v[512]; } handover;
static int child(handover *h) {
    if (bsd_fview_import(h->v, h->n)) return 1;
    AddVectoredExceptionHandler(1, veh);
    uint8_t *c = (uint8_t *)h->clean;
    if (!is_view(c) || wrong(c, SIZE) >= 0) return 2;
    c[MB] ^= 0xFF;
    if (c[MB] != (uint8_t)~byte_at(MB) || bsd_copy_at(h->clean) != 3) return 3;
    return wrong((uint8_t *)h->ro, SIZE) >= 0 || bsd_copy_at(h->ro) != 1 ? 4 : 0;
}

int main(int argc, char **argv) {
    if (argc == 2) return child(MapViewOfFile((HANDLE)(uintptr_t)strtoull(argv[1], NULL, 10), FILE_MAP_READ, 0, 0, 0));
    int on = bsd_copies();
    CreateDirectoryA("root", NULL);
    GetFullPathNameA("root", sizeof root_dir, root_dir, NULL);
    SetEnvironmentVariableA("XNUWIN_NO_MOUNTS", "1");
    tls_idx = TlsAlloc();
    AddVectoredExceptionHandler(1, veh);
    hook_dispatch(); watch_init(); kern_init();
    me = thread_attach(0);
    extern void bsd_init(const char *root_dir);
    bsd_init(root_dir);
    reply = (uint32_t)trap(26, 0, 0, 0, 0, 0);
    printf("-- copies as views: %s\n", on ? "on" : "off");

    // lsd: for each program that asks, a copy of the database, and a memory entry of that copy
    uint8_t *db = alloc_mem(WHOLE);
    fill(db, SIZE);
    enum { N = 12 };
    uint32_t e[N];
    double all = all_mb(), own;
    int ok = 1;
    for (int i = 0; i < N; i++) {
        uint8_t *c = alloc_mem(WHOLE);
        ok &= c && !copy_mem(db, SIZE & ~0xFFFull, c);
        memcpy(c + (SIZE & ~0xFFFull), db + (SIZE & ~0xFFFull), SIZE & 0xFFF);
        ok &= (e[i] = entry_of(c, SIZE, 0x200043)) != 0;
        ok &= free_mem(c, WHOLE);
    }
    check(ok, "%d copies sent; Windows' commit +%.1f MB", N, all_mb() - all);

    // the receivers: mapped as a copy, then copied into memory of their own
    uint8_t *got[N], *mine[N];
    own = own_mb(); all = all_mb(); ok = 1;
    for (int i = 0; i < N; i++) {
        got[i] = map_entry(e[i], SIZE, 1, 3);
        mine[i] = alloc_mem(WHOLE);
        ok &= got[i] && mine[i] && !copy_mem(got[i], SIZE & ~0xFFFull, mine[i]);
        if (ok) memcpy(mine[i] + (SIZE & ~0xFFFull), got[i] + (SIZE & ~0xFFFull), SIZE & 0xFFF);
    }
    check(ok, "%d received; this process +%.1f MB, Windows +%.1f MB", N, own_mb() - own, all_mb() - all);
    if (!ok) return 1;
    int64_t w = -1;
    for (int i = 0; i < N && w < 0; i++) if ((w = wrong(got[i], SIZE)) < 0) w = wrong(mine[i], SIZE);
    check(w < 0, "all have the right bytes (first wrong one: %lld)", (long long)w);
    check(!on || (is_view(mine[0]) && own_mb() - own < 2.0 * N), on ? "they are views" : "(memory of their own)");

    // writes: from the program, and from Windows for it; nobody else sees them
    own = own_mb();
    mine[0][5 * MB + 7] ^= 0xFF; mine[0][5 * MB + 8] ^= 0xFF;
    check(mine[0][5 * MB + 7] == (uint8_t)~byte_at(5 * MB + 7), "a write stays; this process +%.1f MB", own_mb() - own);
    int64_t fd = 0, n = 0; int err = 0;
    { HANDLE f = CreateFileA("root\\text", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL); DWORD k; char z[8192]; memset(z, 'z', sizeof z); WriteFile(f, z, sizeof z, &k, NULL); CloseHandle(f); }
    bsd_syscall(5, (int64_t)"/text", 0, 0, 0, 0, 0, &fd, &err);
    bsd_syscall(3, fd, (int64_t)(mine[0] + 6 * MB - 4096), 8192, 0, 0, 0, &n, &err);   // read(), over a step's edge, one side already written to
    check(n == 8192 && mine[0][6 * MB - 4096] == 'z' && mine[0][6 * MB + 4095] == 'z', "read() into it (%lld bytes, errno %d)", (long long)n, err);
    check(mine[0][5 * MB + 8] == (uint8_t)~byte_at(5 * MB + 8), "the earlier write is still there");
    check(!copy_mem(db, MB + 4096, mine[0] + 2 * MB + 4096) && mine[0][2 * MB + 4096] == byte_at(0) && mine[0][3 * MB + 8191] == byte_at(MB + 4095), "vm_copy into the middle of it");
    check(wrong(got[0], SIZE) < 0 && wrong(mine[1], SIZE) < 0, "the others are as they were");

    // a copy of a copy that was written to
    uint8_t *again = alloc_mem(WHOLE);
    check(!copy_mem(mine[0], WHOLE, again) && !memcmp(again, mine[0], WHOLE), "vm_copy of a written copy");
    again[0] ^= 1; check(mine[0][0] == byte_at(0), "and it is apart");
    // of a part, and to memory with more behind it
    uint8_t *big = alloc_mem(16 * MB);
    memset(big, 7, 16 * MB);
    check(!copy_mem(mine[1], 2 * MB, big) && wrong(big, 2 * MB) < 0 && big[2 * MB] == 7 && big[16 * MB - 1] == 7, "vm_copy of 2 MB into 16 MB");
    check(!copy_mem(mine[1] + 4096, 2 * MB, big + 4 * MB) && big[4 * MB] == byte_at(4096), "vm_copy from the middle");

    // protection
    uint8_t *q = mine[2];
    check(protect(q, WHOLE, 1) && wrong(q, SIZE) < 0 && protect(q, WHOLE, 3), "read-only, and writable again");
    q[100] = 1; q[SIZE - 1] = 2; check(q[100] == 1 && q[SIZE - 1] == 2, "written after that");
    check(protect(mine[3] + 2 * MB, 4096, 1), "one page read-only");
    mine[3][0] = 9; mine[3][2 * MB + 4096] = 9;
    check(mine[3][0] == 9 && mine[3][2 * MB] == byte_at(2 * MB), "the pages around it take writes");

    // shared after all: from a copy, and with copy = FALSE of an entry that others hold as a copy
    mine[4][3] = 0x55;
    uint32_t s = entry_of(mine[4], SIZE, 3);
    uint8_t *sh = s ? map_entry(s, SIZE, 0, 3) : NULL;
    check(sh && sh[3] == 0x55, "a copy, shared");
    if (sh) { sh[4] = 0x66; mine[4][5 * MB] = 0x77; check(mine[4][4] == 0x66 && sh[5 * MB] == 0x77, "writes are seen on both sides"); }
    uint8_t *f1 = map_entry(e[5], SIZE, 0, 3), *f2 = map_entry(e[5], SIZE, 0, 3);
    check(f1 && f2 && wrong(f1, SIZE) < 0, "copy = FALSE of the same entry");
    if (f1 && f2) { f1[MB] ^= 0xFF; check(f2[MB] == f1[MB] && (!on || (wrong(got[5], SIZE) < 0 && wrong(mine[6], SIZE) < 0)), "shared between the two%s", on ? ", not with the copies" : ""); }

    // sent on: a copy of an untouched copy, and of a written one
    uint32_t on1 = entry_of(mine[7], SIZE, 0x200043), on2 = entry_of(mine[0], SIZE, 0x200043);
    uint8_t *m1 = map_entry(on1, SIZE, 1, 3), *m2 = map_entry(on2, SIZE, 1, 3);
    check(m1 && wrong(m1, SIZE) < 0, "an untouched copy sent on");
    check(m2 && !memcmp(m2, mine[0], SIZE), "a written one sent on");

    many = got[8];
    HANDLE t[4];
    for (uint64_t i = 0; i < 4; i++) t[i] = CreateThread(NULL, 0, writer, (void *)(i + 1), 0, NULL);
    WaitForMultipleObjects(4, t, TRUE, INFINITE);
    for (uint64_t i = w = 0; i < WHOLE; i += 4096) for (int j = 0; j < 6; j++) w += many[i + j] != (j && j < 5 ? j : i + j < SIZE ? byte_at(i + j) : 0);
    check(!w && (!on || wrong(got[9], SIZE) < 0), "four threads write to one copy (%lld bytes wrong)", (long long)w);

    // fork: what the child would map
    static fork_fview v[512];
    int k = bsd_fview_export(v, 512), views = 0;
    for (int i = 0; i < k; i++) views += v[i].shared == 4;
    check(!on || (!is_view(mine[0]) && !memcmp(m2, mine[0], SIZE) && is_view(got[1])), "fork: a written copy is private memory first, the others stay views (%d handed on)", views);
    if (on) {
        SECURITY_ATTRIBUTES sa = { sizeof sa, NULL, TRUE };
        HANDLE sec = CreateFileMappingA(INVALID_HANDLE_VALUE, &sa, PAGE_READWRITE, 0, sizeof(handover), NULL);
        handover *h = MapViewOfFile(sec, FILE_MAP_WRITE, 0, 0, 0);
        char cmd[MAX_PATH + 40], exe[MAX_PATH]; DWORD code = 1;
        protect(got[9], WHOLE, 1);         // (read-only for macOS: so in the child)
        h->n = bsd_fview_export(h->v, 512); h->clean = (uint64_t)got[1]; h->ro = (uint64_t)got[9];
        GetModuleFileNameA(NULL, exe, sizeof exe);
        snprintf(cmd, sizeof cmd, "\"%s\" %llu", exe, (unsigned long long)(uintptr_t)sec);
        for (int i = 0; i < 5 && code == 1; i++) {
            STARTUPINFOA si = { .cb = sizeof si }; PROCESS_INFORMATION pi;
            if (!CreateProcessA(NULL, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) break;
            WaitForSingleObject(pi.hProcess, 20000); GetExitCodeProcess(pi.hProcess, &code); CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
        }
        check(!code && wrong(got[1], SIZE) < 0, "a second process has them at the same addresses, and its write is its own (%lu)", code);
    }
    bsd_fview_uninherit();

    // the end of them
    own = own_mb(); ok = 1;
    ok &= free_mem(mine[8], 4 * MB) && !memcmp(mine[8] + 4 * MB, db + 4 * MB, SIZE - 4 * MB);   // part of it: the rest stays
    for (int i = 9; i < N; i++) { ok &= free_mem(mine[i], WHOLE) && free_mem(got[i], WHOLE); }
    check(ok, "given back");
    uint8_t *z = alloc_mem(WHOLE); z[0] = 1; z[WHOLE - 1] = 1; check(z[4096] == 0, "new memory is empty");
    printf("%d failed\n", bad);
    fflush(stdout);
    ExitProcess(bad != 0);
}
