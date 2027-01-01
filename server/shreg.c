// The shared region: what XNU's vm_shared_region.c does for dyld's shared cache.
//
// The first process's dyld calls shared_region_map_and_slide_2_np with the
// cache files (fds of a mounted cryptex), their mappings and a slide. That
// slide then holds for every process this server serves, as XNU's does until
// reboot. The region is built here once, as sections every process maps:
//   - a mapping whose file offset Windows can map directly (64 KB aligned, no
//     slide info): the cache file's own section (server/vfs.c), at that offset
//   - any other: copied into a section of its own; with mappings that share a
//     64 KB granule (contiguous, the next one not aligned) in the same one
//   - slide info (version 2, x86_64) is applied to the copy once, as XNU's
//     pager does page by page: processes then share the slid pages until they
//     write to them (copy-on-write views in the loader)
//
// These copies are 1.3 GB, nearly all never looked at. In page-file sections all of it was written into memory at every
// start: on a PC with 8 GB, a sixth of it. So each is made in a file, beside the decoded cache files, and mapped from
// there, at the next start too: Windows reads what is touched and drops it when it needs the room. The files are for one
// slide, so the next start is asked to use it again (kept_slide; if a DLL is in its way, dyld's own, and new files).
// XNUWIN_FILE_CACHE=0: none.
#include "vfs.h"
#include <stdio.h>
#include <string.h>
#include <stdlib.h>

#include "../common/logline.h"
#define LOG(...) log_line("[xnuwin-server] " __VA_ARGS__)
#define GRAN 0x10000ull                // Windows' allocation granularity: views start on it

#define MAX_VIEWS 64
static SRWLOCK lk = SRWLOCK_INIT;
// Region 0 is macOS's; the others are the caches of Xcode's simulators (OP_SR_SIM), files on the disk that dyld_sim would map itself.
#define SIMS 4
typedef struct {
    struct {
        int up;
        uint64_t slide;
        int n;
        xw_srview v[MAX_VIEWS];        // section: an index into sec[]
        HANDLE sec[MAX_VIEWS];
        int nsec;
    } sr;
    struct { HANDLE sec, file; char name[64]; } keep[MAX_VIEWS];   // sec, file: made now, <name>.tmp until all of it is on the disk
    int nkeep;
    char keep_dir[1100], keep_stamp[20];
} region;
static region regions[1 + SIMS], *R = regions;   // R: the one a request is about (under lk)
static char sim_path[1 + SIMS][1024];
static uint64_t sim_stamp[1 + SIMS];             // its main file's last write: another cache at the same path is another region
static HANDLE sim_sec[16];                       // while one is built: its files' sections
static uint64_t sim_size[16];
static int region_up(const region *r) { return r->sr.up; }
#define REG_UP(i) region_up(&regions[i])
#define SIM_MID 0x40000000                       // such a file's "mount" in build()
#define sr (R->sr)
#define keep (R->keep)
#define nkeep (R->nkeep)
#define keep_dir (R->keep_dir)
#define keep_stamp (R->keep_stamp)

static uint64_t rd64(const uint8_t *p) { uint64_t v; memcpy(&v, p, 8); return v; }
static uint32_t rd32(const uint8_t *p) { uint32_t v; memcpy(&v, p, 4); return v; }
static uint16_t rd16(const uint8_t *p) { uint16_t v; memcpy(&v, p, 2); return v; }

// dyld_cache_slide_info2: version, page_size, page_starts_offset/count, page_extras_offset/count,
// delta_mask, value_add. Each page's first pointer is page_starts[i] * 4; each pointer holds
// the distance to the next in its delta bits.
static int rebase_chain(uint8_t *page, uint32_t psize, uint32_t off, uint64_t delta_mask, uint64_t value_add, uint64_t slide) {
    unsigned shift = (unsigned)__builtin_ctzll(delta_mask) - 2;
    uint64_t delta;
    do {
        if (off + 8 > psize) return -1;
        uint64_t raw = rd64(page + off), value = raw & ~delta_mask;
        delta = (raw & delta_mask) >> shift;
        if (value) value += value_add + slide;
        memcpy(page + off, &value, 8);
        off += (uint32_t)delta;
    } while (delta);
    return 0;
}
static int slide_v2(uint8_t *data, uint64_t size, const uint8_t *si, uint32_t sl, uint64_t slide) {
    if (sl < 40 || rd32(si) != 2) { LOG("slide info version %u: only version 2 is supported\n", sl >= 4 ? rd32(si) : 0); return -1; }
    uint32_t psize = rd32(si + 4), so = rd32(si + 8), sc = rd32(si + 12), eo = rd32(si + 16), ec = rd32(si + 20);
    uint64_t delta_mask = rd64(si + 24), value_add = rd64(si + 32);
    if (!psize || !delta_mask || so + 2ull * sc > sl || eo + 2ull * ec > sl || (uint64_t)sc * psize > size + psize) return -1;
    for (uint32_t i = 0; i < sc; i++) {
        uint16_t e = rd16(si + so + 2 * i);
        uint8_t *page = data + (uint64_t)i * psize;
        if (e == 0x4000) continue;                            // DYLD_CACHE_SLIDE_PAGE_ATTR_NO_REBASE
        if (e & 0x8000) {                                     // ..._ATTR_EXTRA: several chains
            for (uint32_t j = e & 0x3FFF; j < ec; j++) {
                uint16_t x = rd16(si + eo + 2 * j);
                if (rebase_chain(page, psize, (uint32_t)(x & 0x3FFF) * 4, delta_mask, value_add, slide)) return -1;
                if (x & 0x8000) break;                        // ..._ATTR_END
            }
        } else if (rebase_chain(page, psize, (uint32_t)e * 4, delta_mask, value_add, slide)) return -1;
    }
    return 0;
}

// ---- the copies' files ------------------------------------------------------------------------
static uint64_t fnv(uint64_t h, const void *p, uint64_t n) { for (const uint8_t *b = p; n--; b++) h = (h ^ *b) * 1099511628211ull; return h; }

// The slide the kept files are for, 0: none. A file's name: region-<image>-<slide>-<contents>.bin
static uint64_t kept_slide(void) {
    char dir[1100], pat[1200]; uint64_t stamp, slide = 0;
    if (!vfs_cache_dir(~0ull, dir, sizeof dir, &stamp)) return 0;
    snprintf(pat, sizeof pat, "%s\\region-%016llx-*.bin", dir, (unsigned long long)stamp);
    WIN32_FIND_DATAA fd; HANDLE h = FindFirstFileA(pat, &fd);
    if (h == INVALID_HANDLE_VALUE) return 0;
    if (strlen(fd.cFileName) > 25) slide = strtoull(fd.cFileName + 24, NULL, 16);
    FindClose(h);
    return slide;
}
// A new file for a section of cap bytes; NULL: no room on the disk, or not allowed there (then the page file has it)
static HANDLE keep_new(int i, uint64_t cap) {
    char tmp[1200]; snprintf(tmp, sizeof tmp, "%s\\%s.tmp", keep_dir, keep[i].name);
    HANDLE f = CreateFileA(tmp, GENERIC_READ | GENERIC_WRITE | GENERIC_EXECUTE, FILE_SHARE_READ | FILE_SHARE_DELETE, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    if (f == INVALID_HANDLE_VALUE) return NULL;
    HANDLE s = CreateFileMappingA(f, NULL, PAGE_EXECUTE_READWRITE, (DWORD)(cap >> 32), (DWORD)cap, NULL);
    if (!s) { LOG("shared region: cannot keep %s (error %lu)\n", tmp, GetLastError()); CloseHandle(f); DeleteFileA(tmp); return NULL; }
    keep[i].file = f;
    DuplicateHandle(GetCurrentProcess(), s, GetCurrentProcess(), &keep[i].sec, 0, FALSE, DUPLICATE_SAME_ACCESS);
    return s;
}
// After the start, by a thread of its own: a file gets its name once all of it is on the disk, so one that a crash cut
// short is never used. Then those of other slides go.
static DWORD WINAPI keep_write(void *arg) {
    region *R = arg;
    char tmp[1200], fn[1200]; int n = 0; DWORD t0 = GetTickCount();
    for (int i = 0; i < nkeep; i++) {
        if (!keep[i].file) continue;
        snprintf(fn, sizeof fn, "%s\\%s", keep_dir, keep[i].name); snprintf(tmp, sizeof tmp, "%s.tmp", fn);
        void *v = keep[i].sec ? MapViewOfFile(keep[i].sec, FILE_MAP_WRITE, 0, 0, 0) : NULL;
        int ok = v && FlushViewOfFile(v, 0) && FlushFileBuffers(keep[i].file);
        if (v) UnmapViewOfFile(v);
        if (keep[i].sec) CloseHandle(keep[i].sec);
        CloseHandle(keep[i].file); keep[i].sec = keep[i].file = NULL;
        if (!ok || !MoveFileExA(tmp, fn, MOVEFILE_REPLACE_EXISTING)) { LOG("shared region: cannot keep %s (error %lu)\n", fn, GetLastError()); continue; }
        n++;
    }
    WIN32_FIND_DATAA fd; snprintf(tmp, sizeof tmp, "%s\\region-*", keep_dir);
    HANDLE h = FindFirstFileA(tmp, &fd);
    if (h != INVALID_HANDLE_VALUE) {
        do {
            int ours = 0;
            for (int i = 0; i < nkeep && !ours; i++) ours = !strcmp(fd.cFileName, keep[i].name);
            if (!ours) { snprintf(fn, sizeof fn, "%s\\%s", keep_dir, fd.cFileName); DeleteFileA(fn); }
        } while (FindNextFileA(h, &fd));
        FindClose(h);
    }
    LOG("shared region: %d sections kept for the next start in %lu ms\n", n, GetTickCount() - t0);
    return 0;
}

// Where region R's kept files are, and what they belong to: beside the decoded cache files, or in the simulator's cache folder
static int keep_where(uint64_t mid, uint64_t *stamp) {
    if (mid < SIM_MID) return vfs_cache_dir(mid, keep_dir, sizeof keep_dir, stamp);
    snprintf(keep_dir, sizeof keep_dir, "%s", sim_path[R - regions]);
    char *s = strrchr(keep_dir, '\\');
    if (!s || s + 10 > keep_dir + sizeof keep_dir) { keep_dir[0] = 0; return 0; }
    strcpy(s, "\\.xnuwin"); CreateDirectoryA(keep_dir, NULL);
    *stamp = sim_stamp[R - regions];
    if (GetFileAttributesA(keep_dir) == INVALID_FILE_ATTRIBUTES) { keep_dir[0] = 0; return 0; }
    return 1;
}

static void reset(void) {
    for (int i = 0; i < nkeep; i++) { if (keep[i].sec) CloseHandle(keep[i].sec); if (keep[i].file) CloseHandle(keep[i].file); keep[i].sec = keep[i].file = NULL; }
    nkeep = 0; keep_dir[0] = 0;
    for (int i = 0; i < sr.nsec; i++) if (sr.sec[i]) CloseHandle(sr.sec[i]);
    memset(&sr, 0, sizeof sr);
}

// One request's mappings, in order, become views. A run of mappings whose later members start
// inside a 64 KB granule (contiguous, possibly from several files) shares one copied section.
static int build(const uint8_t *payload, uint32_t plen, uint64_t slide, uint32_t nfiles, uint32_t nmaps) {
    if (nfiles > 16 || nmaps > MAX_VIEWS) return 22;
    uint64_t need = (uint64_t)nfiles * sizeof(xw_srfile) + (uint64_t)nmaps * sizeof(xw_srmap);
    if (need > plen) return 22;
    const xw_srfile *files = (const xw_srfile *)payload;
    const xw_srmap *given = (const xw_srmap *)(payload + nfiles * sizeof(xw_srfile));
    static xw_srmap maps[MAX_VIEWS];                          // (one build at a time: lk)
    memcpy(maps, given, nmaps * sizeof *maps);
    const uint8_t *tail = payload + need, *end = payload + plen;
    const uint8_t *data[MAX_VIEWS];
    uint32_t fof[MAX_VIEWS];                                  // each mapping's file
    for (uint32_t f = 0, k = 0; f < nfiles; f++)
        for (uint32_t c = 0; c < files[f].nmaps; c++, k++) { if (k >= nmaps) return 22; fof[k] = f; }
    for (uint32_t i = 0; i < nmaps; i++) {
        data[i] = maps[i].data_len ? tail : NULL; tail += maps[i].data_len;
        if (tail > end) return 22;
        if (files[fof[i]].mid < 0 && maps[i].data_len < maps[i].size) return 22;
    }
    // dyld's own few KB, new at every start, come right after 184 MB of a file that never change: these are cut off at the
    // last 64 KB before them, so that they stay the file's, or the kept one's
    for (uint32_t i = 1; i < nmaps && nmaps < MAX_VIEWS; i++) {
        uint64_t cut = (maps[i].addr + slide) & ~(GRAN - 1), at = maps[i - 1].addr + slide;
        if (!data[i] || data[i - 1] || maps[i - 1].slide_len || maps[i].addr != maps[i - 1].addr + maps[i - 1].size || !((maps[i].addr + slide) % GRAN) || cut <= at) continue;
        for (uint32_t k = nmaps++; k > i; k--) { maps[k] = maps[k - 1]; data[k] = data[k - 1]; fof[k] = fof[k - 1]; }
        maps[i] = maps[i - 1]; data[i] = NULL; fof[i] = fof[i - 1];
        maps[i - 1].size = cut - at; maps[i].addr += cut - at; maps[i].fileoff += cut - at; maps[i].size -= cut - at;
        i++;
    }
    DWORD t0 = GetTickCount();
    HANDLE fsec[16] = { 0 };
    uint64_t fsize[16] = { 0 };
    int fsid[16], rc = 0, nkept = 0;
    for (uint32_t f = 0; f < nfiles; f++) {
        fsid[f] = -1;
        if (files[f].mid < 0) continue;
        int err = 0;
        uint64_t foff = 0;
        if (files[f].mid >= SIM_MID) {
            fsize[f] = sim_size[f];
            DuplicateHandle(GetCurrentProcess(), sim_sec[f], GetCurrentProcess(), &fsec[f], 0, FALSE, DUPLICATE_SAME_ACCESS);
        } else fsec[f] = vfs_file_section((uint64_t)files[f].mid, files[f].ino, &fsize[f], &foff, &err);
        if (!fsec[f] || foff) {
            LOG("shared region: cache file %u: error %d\n", f, err);
            rc = err ? err : 5; goto out;
        }
    }
    for (uint32_t i = 0; i < nmaps;) {
        uint32_t f = fof[i];
        if (files[f].mid >= 0 && maps[i].fileoff + maps[i].size > fsize[f]) { rc = 22; goto out; }
        uint32_t g = i + 1;
        uint64_t total = maps[i].size;
        while (g < nmaps && (maps[g].addr + slide) % GRAN) {
            if (maps[g].addr != maps[g - 1].addr + maps[g - 1].size) {
                LOG("shared region: mapping %u starts inside a 64 KB granule but not right after the one before\n", g);
                rc = 22; goto out;
            }
            total += maps[g].size; g++;
        }
        uint64_t round = (maps[i].size + GRAN - 1) & ~(GRAN - 1);
        if (g == i + 1 && files[f].mid >= 0 && !(maps[i].fileoff % GRAN) && !maps[i].slide_len &&
            maps[i].fileoff + round <= ((fsize[f] + GRAN - 1) & ~(GRAN - 1))) {   // the file's own section
            if (fsid[f] < 0) {
                HANDLE d; DuplicateHandle(GetCurrentProcess(), fsec[f], GetCurrentProcess(), &d, 0, FALSE, DUPLICATE_SAME_ACCESS);
                fsid[f] = sr.nsec; sr.sec[sr.nsec++] = d;
            }
            sr.v[sr.n++] = (xw_srview){ maps[i].addr + slide, maps[i].size, maps[i].fileoff, (uint64_t)fsid[f], maps[i].fileoff, f, maps[i].maxprot, maps[i].initprot, 0 };
            i = g;
            continue;
        }
        uint64_t cap = (total + GRAN - 1) & ~(GRAN - 1);
        // the same section of an earlier start?
        char *name = NULL;
        uint64_t stamp;
        if (cap >= (1ull << 20) && files[f].mid >= 0 && nkeep < MAX_VIEWS && (keep_dir[0] || keep_where((uint64_t)files[f].mid, &stamp))) {
            if (!nkeep) snprintf(keep_stamp, sizeof keep_stamp, "%016llx", (unsigned long long)stamp);
            uint64_t key = 14695981039346656037ull;
            for (uint32_t k = i; k < g; k++) {
                key = fnv(key, &maps[k], sizeof maps[k]); key = fnv(key, &files[fof[k]].ino, 8); key = fnv(key, &fsize[fof[k]], 8);
                if (data[k]) key = fnv(key, data[k], maps[k].size);
            }
            name = keep[nkeep].name; keep[nkeep].sec = keep[nkeep].file = NULL;
            snprintf(name, sizeof keep[0].name, "region-%s-%llx-%016llx.bin", keep_stamp, (unsigned long long)slide, (unsigned long long)key);
            nkeep++;
            char fn[1200]; snprintf(fn, sizeof fn, "%s\\%s", keep_dir, name);
            HANDLE kf = CreateFileA(fn, GENERIC_READ | GENERIC_EXECUTE, FILE_SHARE_READ | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL), ks = NULL;
            LARGE_INTEGER ksz;
            if (kf != INVALID_HANDLE_VALUE) {
                if (GetFileSizeEx(kf, &ksz) && (uint64_t)ksz.QuadPart == cap) ks = CreateFileMappingA(kf, NULL, PAGE_EXECUTE_WRITECOPY, 0, 0, NULL);
                CloseHandle(kf);
            }
            if (ks) {
                int sid = sr.nsec;
                sr.sec[sr.nsec++] = ks;
                uint64_t off = 0;
                for (uint32_t k = i; k < g; k++, off += maps[k - 1].size)
                    sr.v[sr.n++] = (xw_srview){ maps[k].addr + slide, maps[k].size, off, (uint64_t)sid, maps[k].fileoff, fof[k], maps[k].maxprot, maps[k].initprot, 0 };
                i = g; nkept++;
                continue;
            }
        }
        HANDLE s = name ? keep_new(nkeep - 1, cap) : NULL;
        if (!s && cap >= (32ull << 20)) LOG("shared region: a %llu MB section in memory\n", (unsigned long long)(cap >> 20));
        if (!s) s = CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_EXECUTE_READWRITE, (DWORD)(cap >> 32), (DWORD)cap, NULL);
        uint8_t *dst = s ? MapViewOfFile(s, FILE_MAP_WRITE, 0, 0, 0) : NULL;
        if (!dst) { if (s) CloseHandle(s); rc = 12; goto out; }
        int sid = sr.nsec;
        sr.sec[sr.nsec++] = s;
        uint64_t off = 0;
        for (uint32_t k = i; k < g; k++, off += maps[k - 1].size) {
            uint32_t fk = fof[k];
            if (data[k]) memcpy(dst + off, data[k], maps[k].size);
            else {
                uint64_t base = maps[k].fileoff & ~(GRAN - 1), lead = maps[k].fileoff - base;
                uint8_t *src = MapViewOfFile(fsec[fk], FILE_MAP_READ, (DWORD)(base >> 32), (DWORD)base, (SIZE_T)(lead + maps[k].size));
                if (!src) { UnmapViewOfFile(dst); rc = 12; goto out; }
                memcpy(dst + off, src + lead, maps[k].size);
                UnmapViewOfFile(src);
            }
            if (maps[k].slide_len) {                      // the slide info is in the cache file (its linkedit)
                uint64_t sb = maps[k].slide_off & ~(GRAN - 1), sl = maps[k].slide_off - sb;
                uint8_t *si = files[fk].mid >= 0 && maps[k].slide_off + maps[k].slide_len <= fsize[fk] ?
                    MapViewOfFile(fsec[fk], FILE_MAP_READ, (DWORD)(sb >> 32), (DWORD)sb, (SIZE_T)(sl + maps[k].slide_len)) : NULL;
                int bad = !si || slide_v2(dst + off, maps[k].size, si + sl, maps[k].slide_len, slide);
                if (si) UnmapViewOfFile(si);
                if (bad) { LOG("shared region: bad slide info for mapping %u\n", k); UnmapViewOfFile(dst); rc = 22; goto out; }
            }
            sr.v[sr.n++] = (xw_srview){ maps[k].addr + slide, maps[k].size, off, (uint64_t)sid, maps[k].fileoff, fk, maps[k].maxprot, maps[k].initprot, 0 };
        }
        UnmapViewOfFile(dst);
        i = g;
    }
    sr.slide = slide;
    sr.up = 1;
    LOG("shared region: %u files, %d mappings in %d sections (%d kept from an earlier start), slide 0x%llx, ready in %lu ms\n",
        nfiles, sr.n, sr.nsec, nkept, (unsigned long long)slide, GetTickCount() - t0);
    for (int k = 0; k < nkeep; k++) if (keep[k].file) { HANDLE t = CreateThread(NULL, 0, keep_write, R, 0, NULL); if (t) CloseHandle(t); break; }
out:
    for (uint32_t f = 0; f < nfiles; f++) if (fsec[f]) CloseHandle(fsec[f]);
    return rc;
}

// The views with section handles duplicated into the client (one handle per section)
static int give(DWORD client_pid, xw_resp *r, uint8_t **out, uint32_t *outlen) {
    HANDLE cp = OpenProcess(PROCESS_DUP_HANDLE, FALSE, client_pid);
    if (!cp) return 1;
    uint64_t theirs[MAX_VIEWS] = { 0 };
    for (int i = 0; i < sr.nsec; i++) {
        HANDLE t = NULL;
        if (!DuplicateHandle(GetCurrentProcess(), sr.sec[i], cp, &t, SECTION_QUERY | SECTION_MAP_READ | SECTION_MAP_EXECUTE, FALSE, 0)) { CloseHandle(cp); return 1; }
        theirs[i] = (uint64_t)t;
    }
    CloseHandle(cp);
    xw_srview *v = malloc(sizeof(xw_srview) * (size_t)sr.n);
    for (int i = 0; i < sr.n; i++) { v[i] = sr.v[i]; v[i].section = theirs[sr.v[i].section]; }
    *out = (uint8_t *)v; *outlen = (uint32_t)(sizeof(xw_srview) * (size_t)sr.n);
    r->o[0] = sr.slide;
    return 0;
}

// A simulator's cache: <path>, <path>.01.dylddata, ...; what is mapped where is in each file's header. 0, or a Darwin errno
static int build_sim(const char *path) {
    struct { xw_srfile f[16]; } p;
    memset(&p, 0, sizeof p);
    int nf = 0, nm = 0, rc = 0;
    uint64_t dyn = 0, dynlen = 0;                              // dyld's own few KB behind the last file (its dynamic region), zeros here
    xw_srmap maps[MAX_VIEWS];
    for (; nf < 16 && !rc; nf++) {
        char fn[1100]; uint8_t h[0x400]; DWORD got = 0; LARGE_INTEGER sz;
        if (nf) snprintf(fn, sizeof fn, "%s.%02d.dylddata", path, nf); else snprintf(fn, sizeof fn, "%s", path);
        HANDLE f = CreateFileA(fn, GENERIC_READ | GENERIC_EXECUTE, FILE_SHARE_READ | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL);
        if (f == INVALID_HANDLE_VALUE) { if (!nf) rc = 2; break; }
        uint32_t at = 0, n = 0;
        if (ReadFile(f, h, sizeof h, &got, NULL) && got == sizeof h && !memcmp(h, "dyld_v1", 7) && GetFileSizeEx(f, &sz)) { at = rd32(h + 16); n = rd32(h + 20); }
        if (!n || at + 32ull * n > sizeof h || nm + n >= MAX_VIEWS) rc = 22;
        if (!nf && !rc && at >= 0x200) { dyn = rd64(h + 0x1F0); dynlen = rd64(h + 0x1F8); }
        for (uint32_t i = 0; i < n && !rc; i++) {
            const uint8_t *m = h + at + 32 * i;
            maps[nm] = (xw_srmap){ rd64(m), rd64(m + 8), rd64(m + 16), 0, rd32(m + 24) & 7, rd32(m + 28) & 7, 0, 0 };
            if (maps[nm].addr < SIM_CACHE_BASE || maps[nm].addr + maps[nm].size > SIM_CACHE_BASE + SIM_CACHE_SIZE) rc = 22;   // built for another address
            nm++;
        }
        if (!rc && !(sim_sec[nf] = CreateFileMappingA(f, NULL, PAGE_EXECUTE_WRITECOPY, 0, 0, NULL))) rc = 12;
        sim_size[nf] = rc ? 0 : (uint64_t)sz.QuadPart;
        p.f[nf] = (xw_srfile){ SIM_MID + nf, n, (uint64_t)nf };
        CloseHandle(f);
    }
    if (rc) LOG("simulator: its shared cache %s cannot be used (error %d)\n", path, rc);
    else {                                                     // files, then mappings, without a gap
        uint32_t flen = (uint32_t)(nf * sizeof(xw_srfile)), mlen = (uint32_t)(nm * sizeof(xw_srmap));
        if (dyn && dynlen && dynlen <= 0x100000 && nf < 16) {
            p.f[nf++] = (xw_srfile){ -1, 1, 0 };
            maps[nm++] = (xw_srmap){ SIM_CACHE_BASE + dyn, dynlen, 0, 0, 3, 3, 0, (uint32_t)dynlen };
            flen += sizeof(xw_srfile); mlen += sizeof(xw_srmap);
        } else dynlen = 0;
        uint8_t *pl = calloc(1, flen + mlen + dynlen);
        memcpy(pl, p.f, flen); memcpy(pl + flen, maps, mlen);
        rc = build(pl, flen + mlen + (uint32_t)dynlen, 0, (uint32_t)nf, (uint32_t)nm);
        free(pl);
    }
    for (int i = 0; i < 16; i++) if (sim_sec[i]) { CloseHandle(sim_sec[i]); sim_sec[i] = NULL; }
    return rc;
}
static void sim_request(DWORD client_pid, const uint8_t *payload, uint32_t plen, xw_resp *r, uint8_t **out, uint32_t *outlen) {
    WIN32_FILE_ATTRIBUTE_DATA a; const char *path = (const char *)payload;
    if (!plen || plen > sizeof sim_path[0] || payload[plen - 1] || !GetFileAttributesExA(path, GetFileExInfoStandard, &a)) { r->ret = 2; return; }
    uint64_t stamp = (uint64_t)a.ftLastWriteTime.dwHighDateTime << 32 | a.ftLastWriteTime.dwLowDateTime;
    int i = 1, old = 0;
    while (i <= SIMS && !(REG_UP(i) && !_stricmp(sim_path[i], path) && sim_stamp[i] == stamp)) i++;
    for (int k = 1; i > SIMS && k <= SIMS && !old; k++) if (!REG_UP(k) || !_stricmp(sim_path[k], path)) old = k;
    if (i > SIMS) i = old ? old : 1;                           // (programs that have a region keep its sections)
    R = &regions[i];
    if (!sr.up || _stricmp(sim_path[i], path) || sim_stamp[i] != stamp) {
        reset();
        snprintf(sim_path[i], sizeof sim_path[i], "%s", path); sim_stamp[i] = stamp;
        int e = build_sim(path);
        if (e) { reset(); r->ret = e; }
    }
    if (!r->ret && give(client_pid, r, out, outlen)) r->ret = 1;
    R = regions;
}

void shreg_request(DWORD client_pid, const xw_req *q, const uint8_t *payload, uint32_t plen,
                   xw_resp *r, uint8_t **out, uint32_t *outlen) {
    AcquireSRWLockExclusive(&lk);              // held while building: a second dyld waits, then reuses it
    if (q->op == OP_SR_SIM) { sim_request(client_pid, payload, plen, r, out, outlen); ReleaseSRWLockExclusive(&lk); return; }
    if (q->op == OP_SR_MAP && !sr.up) {
        int e = build(payload, plen, q->a[0], (uint32_t)q->a[1], (uint32_t)q->a[2]);
        if (e) { reset(); r->ret = e; }
    } else if (q->op == OP_SR_MAP && sr.up && q->a[0] != sr.slide) r->ret = 17;   // EEXIST: mapped with another slide
    if (!r->ret && sr.up && give(client_pid, r, out, outlen)) r->ret = 1;
    if (q->op == OP_SR_GET && !sr.up) r->o[0] = kept_slide();      // for the process that will ask for it
    ReleaseSRWLockExclusive(&lk);
}
