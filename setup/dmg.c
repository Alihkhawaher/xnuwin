// The apps in a disk image as Mac programs come from the internet (.dmg): xnuwin-setup dmgapps TEMP_FILE < IMAGE > OUT
//   OUT: a u64 (little-endian), how many bytes of files follow, then an old ASCII cpio (070707) of every *.app at the top of the volume,
//   as Apple's .xip holds it, so that the reader needs only one format.
// The volume (HFS+ or APFS) is first written out whole into TEMP_FILE (sparse, deleted by itself at the end).
// Exit codes: 1 damaged or not known, 2 no app in it, 3 only an installer (.pkg), 4 locked with a password, 5 it asks for an agreement first.
// UDIF: see hfs.c. HFS+ after Apple's TN1150; compressed files (decmpfs) are written out as plain ones.
#include "setup.h"
#include "../server/apfs.h"
#include <io.h>
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <winioctl.h>

#define BAD(code, ...) do { fprintf(stderr, "xnuwin-setup: " __VA_ARGS__); exit(code); } while (0)
static uint16_t be16(const uint8_t *p) { return (uint16_t)(p[0] << 8 | p[1]); }
static uint32_t be32(const uint8_t *p) { return (uint32_t)p[0] << 24 | (uint32_t)p[1] << 16 | (uint32_t)p[2] << 8 | p[3]; }
static uint64_t be64(const uint8_t *p) { return (uint64_t)be32(p) << 32 | be32(p + 4); }
static uint32_t le32(const uint8_t *p) { uint32_t v; memcpy(&v, p, 4); return v; }
static uint64_t le64(const uint8_t *p) { uint64_t v; memcpy(&v, p, 8); return v; }
static void *need(size_t n) { void *p = malloc(n ? n : 1); if (!p) BAD(1, "no memory for %zu bytes\n", n); return p; }

static int at(HANDLE f, uint64_t off, void *buf, uint64_t len, int write) {
    for (uint8_t *b = buf; len;) {
        OVERLAPPED o = { 0 }; DWORD k = len > (1u << 26) ? 1u << 26 : (DWORD)len, got = 0;
        o.Offset = (DWORD)off; o.OffsetHigh = (DWORD)(off >> 32);
        if (!(write ? WriteFile(f, b, k, &got, &o) : ReadFile(f, b, k, &got, &o)) || got != k) return -1;
        b += k; off += k; len -= k;
    }
    return 0;
}

// ---- UDIF: the partition with the volume, written out ----
typedef struct { uint32_t type; uint64_t sector, count, off, len; } run;
static HANDLE img, vol;
static run *runs; static uint32_t nruns; static uint64_t fork_off, base_off;
static volatile LONG next_run, broken;

static int run_out(const run *r, uint8_t *out) {            // its sectors
    uint64_t want = r->count * 512; size_t got = 0; int e;
    if (want > (256u << 20) || r->len > (300u << 20)) return -1;
    uint8_t *in = malloc(r->len ? r->len : 1);
    if (!in || at(img, base_off + fork_off + r->off, in, r->len, 0)) { free(in); return -1; }
    switch (r->type) {
    case 0x80000005: e = inflate_zlib(in, r->len, out, want, &got); break;
    case 0x80000006: e = bunzip(in, r->len, out, want, &got); break;
    case 0x80000007: e = lzfse_decode(in, r->len, out, want, &got); break;
    case 0x80000008: e = xz_decode(in, r->len, out, want); got = want; break;
    default: fprintf(stderr, "xnuwin-setup: disk image runs of type 0x%x are not known\n", r->type); e = -1;
    }
    free(in);
    if (e || got > want) return -1;
    memset(out + got, 0, want - got);
    return 0;
}
static DWORD WINAPI worker(void *u) {
    (void)u;
    uint8_t *b = NULL; size_t cap = 0;
    for (LONG i; !broken && (i = InterlockedIncrement(&next_run) - 1) < (LONG)nruns;) {
        const run *r = &runs[i];
        uint64_t to = r->sector * 512, n = r->count * 512;
        if (r->type == 0 || r->type == 2 || !n) continue;                          // zeros: the file is sparse
        if (r->type == 1) {
            if (cap < (4u << 20)) { free(b); b = need(cap = 4u << 20); }
            for (uint64_t k = 0; k < n; k += 4u << 20) { uint64_t m = n - k < (4u << 20) ? n - k : 4u << 20; if (at(img, base_off + fork_off + r->off + k, b, m, 0) || at(vol, to + k, b, m, 1)) broken = 1; }
            continue;
        }
        if (n > (256u << 20)) { broken = 1; break; }
        if (cap < n) { free(b); b = need(cap = n); }
        if (run_out(r, b) || at(vol, to, b, n, 1)) broken = 1;
    }
    free(b);
    return 0;
}
static int b64(char c) { return c >= 'A' && c <= 'Z' ? c - 'A' : c >= 'a' && c <= 'z' ? c - 'a' + 26 : c >= '0' && c <= '9' ? c - '0' + 52 : c == '+' ? 62 : c == '/' ? 63 : -1; }
static int first_bytes(uint8_t *b, uint64_t n) {            // the first n bytes of the partition in runs
    memset(b, 0, n);
    for (uint32_t i = 0; i < nruns && runs[i].sector * 512 < n; i++) {
        run *r = &runs[i]; uint64_t s = r->sector * 512, k = r->count * 512;
        if (!r->count || r->type == 0 || r->type == 2) continue;
        if (r->type == 1) { if (at(img, base_off + fork_off + r->off, b + s, n - s < k ? n - s : k, 0)) return -1; continue; }
        if (k > (256u << 20)) return -1;
        uint8_t *t = need(k);
        if (run_out(r, t)) { free(t); return -1; }
        memcpy(b + s, t, n - s < k ? n - s : k); free(t);
    }
    return 0;
}
static int kind_of(const uint8_t *b) { return !memcmp(b + 1024, "H+", 2) || !memcmp(b + 1024, "HX", 2) ? 1 : !memcmp(b + 32, "NXSB", 4) ? 2 : 0; }

// An image without the trailer is the disk itself (hdiutil makehybrid, and "read/write" images): the volume alone, or in a GPT or an Apple partition map
static int raw_volume(uint64_t size) {
    uint8_t h[1024 + 8], *t = need(128 * 128); int what = 0;
    for (int k = -1; k < 128 && !what; k++) {
        uint64_t o = 0, n = size;
        if (k == -1) { if (at(img, 0, t, 1024 + 512, 0)) break; memcpy(h, t, 1024); if (!memcmp(h + 512, "EFI PART", 8) && at(img, le64(h + 512 + 72) * 512, t, 128 * 128, 0)) break; }
        else if (!memcmp(h + 512, "EFI PART", 8)) { o = le64(t + 128 * k + 32) * 512; n = (le64(t + 128 * k + 40) + 1) * 512 - o; if (!o) continue; }
        else if (!memcmp(h + 512, "PM", 2)) { uint8_t p[512]; if ((uint32_t)k >= be32(h + 512 + 4) || at(img, 512ull * (k + 1), p, 512, 0)) break; o = be32(p + 8) * 512ull; n = be32(p + 12) * 512ull; }
        else break;
        uint8_t b[2048];
        if (o >= size || size - o < sizeof b || at(img, o, b, sizeof b, 0) || !(what = kind_of(b))) continue;
        if (n > size - o) n = size - o;
        runs = need(sizeof *runs); runs[0] = (run){ 1, 0, n / 512, o, n }; nruns = 1;
    }
    free(t);
    return what;
}
static int open_volume(const WCHAR *temp) {                 // 1: HFS+, 2: APFS
    uint8_t k[512], head[4096]; LARGE_INTEGER sz; uint64_t size;
    if (!GetFileSizeEx(img, &sz) || (size = (uint64_t)sz.QuadPart) < 1024 || at(img, 0, k, 512, 0)) BAD(1, "cannot read the image\n");
    if (!memcmp(k, "encrcdsa", 8)) BAD(4, "the image is locked with a password\n");
    if (at(img, size - 512, k, 512, 0)) BAD(1, "cannot read the image's end\n");
    if (!memcmp(k + 512 - 8, "cdsaencr", 8)) BAD(4, "the image is locked with a password\n");
    vol = CreateFileW(temp, GENERIC_READ | GENERIC_WRITE | DELETE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_TEMPORARY | FILE_FLAG_DELETE_ON_CLOSE, NULL);
    DWORD got; if (vol == INVALID_HANDLE_VALUE) BAD(1, "cannot write the volume out (%lu)\n", GetLastError());
    DeviceIoControl(vol, FSCTL_SET_SPARSE, NULL, 0, NULL, 0, &got, NULL);
    int what = 0;
    if (memcmp(k, "koly", 4)) { if (!(what = raw_volume(size))) BAD(1, "not a disk image, or no HFS+ or APFS volume in it\n"); goto out; }
    fork_off = be64(k + 0x18);
    uint64_t xo = be64(k + 0xD8), xl = be64(k + 0xE0);
    if (xl > (512u << 20) || xo > size || xl > size - xo) BAD(1, "the image is cut off\n");
    char *xml = need(xl + 1);
    if (at(img, xo, xml, xl, 0)) BAD(1, "cannot read the image's plist\n");
    xml[xl] = 0;
    if (strstr(xml, "<key>LPic</key>")) BAD(5, "the image asks for an agreement\n");
    for (char *d = strstr(xml, "<data>"); d && !what; d = strstr(d + 6, "<data>")) {
        char *e = strstr(d, "</data>"); size_t n = 0; uint32_t acc = 0; int bits = 0;
        if (!e) break;
        uint8_t *m = need((size_t)(e - d));
        for (char *s = d + 6; s < e; s++) { int v = b64(*s); if (v < 0) continue; acc = acc << 6 | (uint32_t)v; bits += 6; if (bits >= 8) { bits -= 8; m[n++] = (uint8_t)(acc >> bits); } }
        uint32_t c = n >= 204 && !memcmp(m, "mish", 4) ? be32(m + 200) : 0;
        if (c && 204 + 40ull * c <= n) {
            free(runs); runs = need(sizeof *runs * c); nruns = 0;
            uint64_t data = be64(m + 24);                                          // DataOffset: usually 0
            for (uint32_t i = 0; i < c; i++) {
                const uint8_t *q = m + 204 + 40 * i; uint32_t t = be32(q);
                if (t == 0x7FFFFFFE || t == 0xFFFFFFFF) continue;                  // comment, end
                runs[nruns++] = (run){ t, be64(q + 8), be64(q + 16), data + be64(q + 24), be64(q + 32) };
                if (runs[nruns - 1].sector > 1ull << 40 || runs[nruns - 1].count > 1ull << 40) BAD(1, "a run that cannot be\n");
            }
            if (nruns && !first_bytes(head, sizeof head)) what = kind_of(head);
        }
        free(m);
    }
    free(xml);
    if (!what) BAD(1, "no HFS+ or APFS volume in the image\n");
out:;
    uint64_t end = 0;
    for (uint32_t i = 0; i < nruns; i++) if ((runs[i].sector + runs[i].count) * 512 > end) end = (runs[i].sector + runs[i].count) * 512;
    LARGE_INTEGER to = { .QuadPart = (LONGLONG)end };
    if (!SetFilePointerEx(vol, to, NULL, FILE_BEGIN) || !SetEndOfFile(vol)) BAD(1, "no room for the volume\n");
    HANDLE t[8]; int nt = 0; SYSTEM_INFO si; GetSystemInfo(&si);
    for (; nt < 8 && nt < (int)si.dwNumberOfProcessors; nt++) if (!(t[nt] = CreateThread(NULL, 1 << 20, worker, NULL, 0, NULL))) break;
    if (!nt) worker(NULL);
    WaitForMultipleObjects((DWORD)nt, t, TRUE, INFINITE);
    if (broken) BAD(1, "a part of the image does not decode, or there is no room for it\n");
    return what;
}

// ---- what is written: the entries, counted first, then for good ----
static FILE *out; static int counting; static uint64_t total; static uint32_t serial;
static void entry(const char *path, unsigned mode, uint64_t mtime, const uint8_t *data, uint64_t size) {
    if (counting) { total += size + 76 + strlen(path) + 1; return; }
    if (size > 077777777777ull) BAD(1, "%s is too large\n", path);
    char h[77]; uint32_t id = ++serial;
    snprintf(h, sizeof h, "070707%06o%06o%06o%06o%06o%06o%06o%011llo%06o%011llo", id >> 18, id & 0777777, mode & 0777777, 0, 0, 1, 0, (unsigned long long)(mtime & 077777777777ull), (unsigned)(strlen(path) + 1), (unsigned long long)size);
    if (fwrite(h, 1, 76, out) != 76 || fwrite(path, 1, strlen(path) + 1, out) != strlen(path) + 1) exit(1);
    if (data && size && fwrite(data, 1, size, out) != size) exit(1);
}
static void more(const uint8_t *data, uint64_t n) { if (fwrite(data, 1, n, out) != n) exit(1); }
static int is_app(const char *n) { size_t l = strlen(n); return l > 4 && !_stricmp(n + l - 4, ".app"); }
static int is_pkg(const char *n) { size_t l = strlen(n); return (l > 4 && !_stricmp(n + l - 4, ".pkg")) || (l > 5 && !_stricmp(n + l - 5, ".mpkg")); }
static int apps, pkgs;

// decmpfs: the head (an extended attribute), and for the even types the resource fork
static int testing;
static uint8_t *unpacked(const char *path, const uint8_t *h, uint64_t hl, const uint8_t *fork, uint64_t fl, uint64_t *size) {
    if (hl < 16 || memcmp(h, "fpmc", 4)) BAD(1, "%s: its compression cannot be read\n", path);
    uint32_t type = le32(h + 4); uint64_t sz = *size = le64(h + 8);
    if (sz > (4ull << 30)) BAD(1, "%s is too large\n", path);
    uint8_t *o = need(sz);
#define ONE(src, len, dst, want) do { const uint8_t *s_ = (src); size_t l_ = (len), w_ = (want), g_ = 0; int z_ = type <= 4, v_ = type == 7 || type == 8; \
        if (l_ && (z_ ? (s_[0] & 15) == 15 : s_[0] == (v_ ? 0x06 : 0xFF)) && l_ - 1 >= w_) memcpy(dst, s_ + 1, w_); \
        else if ((z_ ? inflate_zlib(s_, l_, dst, w_, &g_) : v_ ? lzvn_decode(s_, l_, dst, w_, &g_) : lzfse_decode(s_, l_, dst, w_, &g_)) || g_ != w_) BAD(1, "%s: its compression (type %u) does not decode\n", path, type); } while (0)
    if (!sz) return o;
    if (type == 1 && hl - 16 >= sz) memcpy(o, h + 16, sz);
    else if (type == 9 && hl - 16 > sz) memcpy(o, h + 17, sz);
    else if (type == 3 || type == 7 || type == 11) ONE(h + 16, hl - 16, o, sz);
    else if (type == 4 || type == 8 || type == 10 || type == 12) {
        uint64_t blocks = (sz + 65535) / 65536, base = 0;
        if (fl < 16) BAD(1, "%s: its content is missing\n", path);
        if (type == 4) { base = be32(fork) + 4ull; if (base + 4 + 8 * blocks > fl || le32(fork + base) < blocks) BAD(1, "%s: its blocks cannot be read\n", path); }
        else if (4 * (blocks + 1) > fl) BAD(1, "%s: its blocks cannot be read\n", path);
        for (uint64_t i = 0; i < blocks; i++) {
            uint64_t a, l, want = sz - i * 65536 < 65536 ? sz - i * 65536 : 65536;
            if (type == 4) { a = base + le32(fork + base + 4 + 8 * i); l = le32(fork + base + 8 + 8 * i); }
            else { a = le32(fork + 4 * i); l = (uint64_t)le32(fork + 4 * i + 4) - a; }
            if (a > fl || l > fl - a) BAD(1, "%s: its blocks cannot be read\n", path);
            if (type == 10) { if (l <= want) BAD(1, "%s: a short block\n", path); memcpy(o + i * 65536, fork + a + 1, want); }
            else ONE(fork + a, l, o + i * 65536, want);
        }
    } else if (testing) { fprintf(stderr, "type %u, left as zeros: %s\n", type, path); memset(o, 0, sz); }
    else BAD(1, "%s: compression of type %u is not known\n", path, type);      // (13, 14: LZBITMAP, only in macOS itself)
    return o;
}

// ---- HFS+ ----
typedef struct { uint32_t start, count; } ext;
typedef struct { ext e[8]; uint64_t size; } fork;
typedef struct { uint32_t parent, id, mtime, special, type, creator; uint16_t mode; uint8_t dir, flags; fork data, rsrc; char *name; } item;
typedef struct { uint32_t id, start; uint8_t rsrc; ext e[8]; } overflow;
typedef struct { uint32_t id, len; uint8_t *data; } attr;
static item *items; static size_t nitems, citems;
static overflow *over; static size_t nover, cover;
static attr *attrs; static size_t nattrs, cattrs;
static uint32_t bsize;
static void *grown(void *a, size_t n, size_t *cap, size_t one) { if (n < *cap) return a; *cap = *cap ? *cap * 2 : 1024; if (!(a = realloc(a, *cap * one))) BAD(1, "no memory\n"); return a; }
#define PUSH(a, n, c) (a = grown(a, n, &c, sizeof *a), &a[n++])

static fork get_fork(const uint8_t *p) { fork f = { .size = be64(p) }; for (int i = 0; i < 8; i++) f.e[i] = (ext){ be32(p + 16 + 8 * i), be32(p + 20 + 8 * i) }; return f; }
static int fork_read(const fork *f, uint32_t id, int rsrc, uint64_t off, uint8_t *buf, uint64_t len) {
    uint64_t base = 0; uint32_t blocks = 0; const ext *e = f->e;
    while (len) {
        const ext *follow = NULL;
        for (int i = 0; i < 8 && len; i++) {
            uint64_t n = (uint64_t)e[i].count * bsize;
            if (off < base + n) { uint64_t in = off - base, k = n - in < len ? n - in : len; if (at(vol, (uint64_t)e[i].start * bsize + in, buf, k, 0)) return -1; buf += k; off += k; len -= k; }
            base += n; blocks += e[i].count;
        }
        if (!len) return 0;
        for (size_t i = 0; i < nover && !follow; i++) if (over[i].id == id && over[i].rsrc == rsrc && over[i].start == blocks) follow = over[i].e;
        if (!follow || !follow[0].count) return -1;
        e = follow;
    }
    return 0;
}
static void leaves(const fork *f, uint32_t id, void (*cb)(const uint8_t *, uint32_t)) {
    uint8_t h[512];
    if (!f->size) return;
    if (fork_read(f, id, 0, 0, h, 512)) BAD(1, "a list of the volume cannot be read\n");
    uint32_t node = be32(h + 24), size = be16(h + 32), left = be32(h + 36);
    if (size < 512) BAD(1, "a list of the volume cannot be read\n");
    uint8_t *b = need(size);
    for (; node && left--; node = be32(b)) {
        if (fork_read(f, id, 0, (uint64_t)node * size, b, size)) BAD(1, "a list of the volume cannot be read\n");
        uint32_t n = be16(b + 10);
        if (b[8] != 0xFF || 14 + 2 * (n + 1) > size) BAD(1, "a list of the volume is damaged\n");
        for (uint32_t i = 0; i < n; i++) { uint32_t a = be16(b + size - 2 * (i + 1)), z = be16(b + size - 2 * (i + 2)); if (a < 14 || z <= a || z > size) BAD(1, "a list of the volume is damaged\n"); cb(b + a, z - a); }
    }
    free(b);
}
static char *utf8(const uint8_t *p, uint32_t n) {           // big-endian UTF-16; a "/" in a name is ":" for programs
    WCHAR w[256]; char s[1024];
    if (n > 255) n = 255;
    for (uint32_t i = 0; i < n; i++) { w[i] = be16(p + 2 * i); if (w[i] == '/') w[i] = ':'; }
    int k = n ? WideCharToMultiByte(CP_UTF8, 0, w, (int)n, s, sizeof s - 1, NULL, NULL) : 0;
    s[k] = 0;
    return _strdup(s);
}
static void on_ext(const uint8_t *r, uint32_t n) {
    if (n < 12 + 64 || be16(r) != 10) return;
    overflow *o = PUSH(over, nover, cover); o->rsrc = r[2] != 0; o->id = be32(r + 4); o->start = be32(r + 8);
    for (int i = 0; i < 8; i++) o->e[i] = (ext){ be32(r + 12 + 8 * i), be32(r + 16 + 8 * i) };
}
static void on_cat(const uint8_t *r, uint32_t n) {
    uint32_t kl = be16(r), at = 2 + kl + (kl & 1);
    if (kl < 6 || at + 2 > n || 8 + 2u * be16(r + 6) > 2 + kl) return;
    const uint8_t *d = r + at; uint32_t t = be16(d);
    if (!(t == 1 && n - at >= 88) && !(t == 2 && n - at >= 248)) return;           // folders and files; not their threads
    item *i = PUSH(items, nitems, citems); memset(i, 0, sizeof *i);
    i->parent = be32(r + 2); i->name = utf8(r + 8, be16(r + 6)); i->dir = t == 1; i->id = be32(d + 8); i->mtime = be32(d + 16);
    i->flags = d[41]; i->mode = be16(d + 42); i->special = be32(d + 44);
    if (t == 2) { i->type = be32(d + 48); i->creator = be32(d + 52); i->data = get_fork(d + 88); i->rsrc = get_fork(d + 168); }
}
static void on_attr(const uint8_t *r, uint32_t n) {
    static const char want[] = "com.apple.decmpfs"; uint32_t kl = be16(r), at = 2 + kl + (kl & 1);
    if (kl < 12 || at + 16 > n || be16(r + 12) != 17 || 14 + 34 > 2 + kl) return;
    for (int i = 0; i < 17; i++) if (be16(r + 14 + 2 * i) != want[i]) return;
    uint32_t len = be32(r + at + 12);
    if (be32(r + at) != 0x10 || len > n - at - 16) return;
    attr *a = PUSH(attrs, nattrs, cattrs); a->id = be32(r + 4); a->len = len; a->data = need(len); memcpy(a->data, r + at + 16, len);
}
static int by_parent(const void *a, const void *b) { const item *x = a, *y = b; return x->parent != y->parent ? (x->parent < y->parent ? -1 : 1) : strcmp(x->name, y->name); }
static size_t children(uint32_t dir) { size_t lo = 0, hi = nitems; while (lo < hi) { size_t m = (lo + hi) / 2; if (items[m].parent < dir) lo = m + 1; else hi = m; } return lo; }
static uint32_t links_dir;
static void hfs_out(const char *path, const item *i, int depth) {
    uint64_t t = i->mtime > 2082844800u ? i->mtime - 2082844800u : 0;
    if (depth > 60 || strlen(path) > 1800) BAD(1, "folders too deep\n");
    if (i->dir) {
        entry(path, 040000 | (i->mode ? i->mode & 07777 : 0755), t, NULL, 0);
        for (size_t k = children(i->id); k < nitems && items[k].parent == i->id; k++) { char p[2048]; snprintf(p, sizeof p, "%s/%s", path, items[k].name); hfs_out(p, &items[k], depth + 1); }
        return;
    }
    if (i->type == 0x686C6E6B && i->creator == 0x6866732B && links_dir) {          // "hlnk" "hfs+": another name of a file kept in a folder of the volume's own
        char n[32]; snprintf(n, sizeof n, "iNode%u", i->special);
        size_t k = children(links_dir);
        while (k < nitems && items[k].parent == links_dir && strcmp(items[k].name, n)) k++;
        if (k == nitems || items[k].parent != links_dir) BAD(1, "%s: its content is missing\n", path);
        i = &items[k];
    }
    unsigned mode = i->mode ? i->mode : 0100644;
    if ((mode & 0170000) != 0100000 && (mode & 0170000) != 0120000) return;        // devices, pipes
    if (i->flags & 0x20) {
        attr *a = NULL;
        for (size_t k = 0; k < nattrs && !a; k++) if (attrs[k].id == i->id) a = &attrs[k];
        if (!a || a->len < 16) BAD(1, "%s: its compression cannot be read\n", path);
        if (counting) { entry(path, mode, t, NULL, le64(a->data + 8)); return; }
        uint64_t size; uint8_t *r = need(i->rsrc.size);
        if (i->rsrc.size > (4ull << 30) || fork_read(&i->rsrc, i->id, 1, 0, r, i->rsrc.size)) BAD(1, "%s cannot be read\n", path);
        uint8_t *d = unpacked(path, a->data, a->len, r, i->rsrc.size, &size);
        entry(path, mode, t, d, size); free(d); free(r); return;
    }
    entry(path, mode, t, NULL, i->data.size);
    if (counting) return;
    static uint8_t b[1 << 22];
    for (uint64_t o = 0; o < i->data.size;) { uint64_t k = i->data.size - o < sizeof b ? i->data.size - o : sizeof b; if (fork_read(&i->data, i->id, 0, o, b, k)) BAD(1, "%s cannot be read\n", path); more(b, k); o += k; }
}
static void hfs_apps(void) {
    for (int pass = 0; pass < 2 && !apps; pass++) for (size_t k = children(2); k < nitems && items[k].parent == 2; k++) {
        if (!items[k].dir) { if (!pass && is_pkg(items[k].name)) pkgs++; continue; }
        if (!pass) { if (is_app(items[k].name)) { hfs_out(items[k].name, &items[k], 0); apps++; } else if (is_pkg(items[k].name)) pkgs++; continue; }
        if (items[k].name[0] == '.' || !items[k].name[0]) continue;                // one folder further down
        for (size_t j = children(items[k].id); j < nitems && items[j].parent == items[k].id; j++) if (items[j].dir && is_app(items[j].name)) { hfs_out(items[j].name, &items[j], 0); apps++; }
    }
}
static void hfs_open(void) {
    uint8_t v[512];
    if (at(vol, 1024, v, 512, 0)) BAD(1, "the volume cannot be read\n");
    bsize = be32(v + 40);
    if (bsize < 512 || bsize & (bsize - 1)) BAD(1, "the volume cannot be read\n");
    fork e = get_fork(v + 0xC0), c = get_fork(v + 0x110), a = get_fork(v + 0x160);
    leaves(&e, 3, on_ext); leaves(&c, 4, on_cat); leaves(&a, 8, on_attr);
    qsort(items, nitems, sizeof *items, by_parent);
    for (size_t k = children(2); k < nitems && items[k].parent == 2; k++) if (items[k].dir && !items[k].name[0]) links_dir = items[k].id;   // its name begins with four NULs
}

// ---- APFS ----
typedef struct { char name[768]; uint64_t id; } dent;
typedef struct { dent *e; size_t n, cap; } dents;
static int on_dent(void *u, const char *name, uint64_t id, int type) { (void)type; dents *l = u; dent *d = PUSH(l->e, l->n, l->cap); snprintf(d->name, sizeof d->name, "%s", name); d->id = id; return 0; }
static void apfs_out(apfs *a, const char *path, uint64_t id, int depth) {
    apfs_inode n; uint8_t *x, *r = NULL, *d; uint64_t xl, rl = 0, size;
    if (apfs_inode_get(a, id, &n)) BAD(1, "%s cannot be read\n", path);
    if (depth > 60 || strlen(path) > 1800) BAD(1, "folders too deep\n");
    uint64_t t = n.mod_ns / 1000000000; unsigned kind = n.mode & 0170000;
    if (kind == 0040000) {
        entry(path, n.mode, t, NULL, 0);
        dents l = { 0 }; apfs_readdir(a, n.id, on_dent, &l);
        for (size_t k = 0; k < l.n; k++) { char p[3072]; snprintf(p, sizeof p, "%s/%s", path, l.e[k].name); apfs_out(a, p, l.e[k].id, depth + 1); }
        free(l.e); return;
    }
    if (kind == 0120000) {
        if (apfs_xattr(a, n.id, "com.apple.fs.symlink", &x, &xl)) BAD(1, "%s cannot be read\n", path);
        if (xl && !x[xl - 1]) xl--;
        entry(path, n.mode, t, x, xl); free(x); return;
    }
    if (kind != 0100000) return;
    if (n.bsd_flags & APFS_UF_COMPRESSED) {
        if (apfs_xattr(a, n.id, "com.apple.decmpfs", &x, &xl) || xl < 16) BAD(1, "%s: its compression cannot be read\n", path);
        if (counting) { entry(path, n.mode, t, NULL, le64(x + 8)); free(x); return; }
        if (!(le32(x + 4) & 1) && apfs_xattr(a, n.id, "com.apple.ResourceFork", &r, &rl)) rl = 0;
        d = unpacked(path, x, xl, r, rl, &size);
        entry(path, n.mode, t, d, size); free(d); free(x); free(r); return;
    }
    entry(path, n.mode, t, NULL, n.size);
    if (counting) return;
    static uint8_t b[1 << 22];
    for (uint64_t o = 0; o < n.size;) { uint64_t k = n.size - o < sizeof b ? n.size - o : sizeof b; if (apfs_stream_read(a, n.private_id, n.size, o, b, k) != (int64_t)k) BAD(1, "%s cannot be read\n", path); more(b, k); o += k; }
}
static void apfs_apps(apfs *a, const char *in) {           // in: a folder to look in, for tests (else the top)
    apfs_inode top = { .id = APFS_ROOT_INO }; if (in && apfs_path(a, in, &top)) BAD(1, "no such folder: %s\n", in);
    dents l = { 0 }; apfs_readdir(a, top.id, on_dent, &l);
    for (int pass = 0; pass < 2 && !apps; pass++) for (size_t k = 0; k < l.n; k++) {
        apfs_inode n; const char *s = l.e[k].name;
        if (!pass && is_pkg(s)) { pkgs++; continue; }
        if (apfs_inode_get(a, l.e[k].id, &n) || (n.mode & 0170000) != 0040000) continue;
        if (!pass) { if (is_app(s)) { apfs_out(a, s, n.id, 0); apps++; } continue; }
        if (s[0] == '.') continue;
        dents m = { 0 }; apfs_readdir(a, n.id, on_dent, &m);
        for (size_t j = 0; j < m.n; j++) if (is_app(m.e[j].name) && !apfs_inode_get(a, m.e[j].id, &n) && (n.mode & 0170000) == 0040000) { apfs_out(a, m.e[j].name, n.id, 0); apps++; }
        free(m.e);
    }
    free(l.e);
}

int dmg_apps(const char *temp, const char *in) {
    WCHAR *w = wide(temp); char err[256]; apfs *a = NULL;
    img = GetStdHandle(STD_INPUT_HANDLE);
    _setmode(_fileno(stdout), _O_BINARY); out = stdout; setvbuf(out, NULL, _IOFBF, 1 << 20);
    int what = open_volume(w); testing = in != NULL;
    if (what == 1) hfs_open(); else if (!(a = apfs_open(temp, NULL, err, sizeof err))) BAD(1, "%s\n", err);
    for (counting = 1; counting >= 0; counting--) {
        apps = pkgs = 0;
        if (what == 1) hfs_apps(); else apfs_apps(a, in);
        if (!apps) BAD(pkgs ? 3 : 2, "no app in the image\n");
        if (counting) { total += 76 + 11; fwrite(&total, 8, 1, out); }
    }
    counting = 0;                                             // (the loop leaves -1)
    entry("TRAILER!!!", 0, 0, NULL, 0);
    return fflush(out) ? -1 : 0;
}
