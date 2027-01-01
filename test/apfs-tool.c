// apfs-tool: try server/apfs.c on an image without the rest of xnuwin.
//   apfs-tool <image> info | ls <path> | find <path> | stat <path> | xattrs-of <path> <name> | cat <path>
//   apfs-tool <image> check           every name of the volume is found, by its hash and again from memory, and none that is not there
//   apfs-tool <image> bench <path>    files below <path>, looked up from the root by 1 and 4 threads: entry by entry, by hash, from memory
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <io.h>
#include <fcntl.h>
#include "../server/apfs.h"

static int ls_cb(void *ctx, const char *name, uint64_t id, int dtype) {
    apfs *a = ctx;
    apfs_inode n;
    if (apfs_inode_get(a, id, &n)) { printf("  ? %s (inode %llu missing)\n", name, (unsigned long long)id); return 0; }
    printf("  %06o %5u %12llu %s%s%s\n", n.mode, n.uid, (unsigned long long)n.size, name, dtype == 4 ? "/" : "",
           (n.bsd_flags & APFS_UF_COMPRESSED) ? "  (compressed)" : "");
    return 0;
}

typedef struct { apfs *a; const char *dir; } at_dir;
static int find_cb(void *ctx, const char *name, uint64_t id, int dtype) {   // find: every path below, with its size
    at_dir *d = ctx; apfs_inode n; char p[4096];
    snprintf(p, sizeof p, "%s/%s", d->dir, name);
    if (apfs_inode_get(d->a, id, &n)) return 0;
    printf("%12llu %s%s\n", (unsigned long long)n.size, p, dtype == 4 ? "/" : "");
    if (dtype == 4) { at_dir k = { d->a, p }; apfs_readdir(d->a, id, find_cb, &k); }
    return 0;
}

// ---- check and bench
typedef struct { char name[1024]; uint64_t id; } ent;
typedef struct { ent *e; size_t n, cap; } ents;
static int ents_cb(void *ctx, const char *name, uint64_t id, int dtype) {
    ents *l = ctx; (void)dtype;
    if (l->n == l->cap) { l->cap = l->cap ? l->cap * 2 : 256; l->e = realloc(l->e, l->cap * sizeof *l->e); }
    snprintf(l->e[l->n].name, sizeof l->e->name, "%s", name); l->e[l->n++].id = id;
    return 0;
}
static int check(apfs *a) {
    uint64_t *dirs = malloc(8 << 20); size_t nd = 1, names = 0, wrong = 0, other = 0;
    ents l = { 0 };
    dirs[0] = APFS_ROOT_INO;
    for (size_t i = 0; i < nd; i++) {
        l.n = 0;
        apfs_readdir(a, dirs[i], ents_cb, &l);
        for (size_t k = 0; k < l.n; k++) {
            uint64_t r1 = 0, r2 = 0, r3 = 0, no; char miss[1030]; apfs_inode n;
            for (const char *p = l.e[k].name; *p; p++) if (*p & 0x80) { other++; break; }
            apfs_find(a, dirs[i], l.e[k].name, &r1, 0);
            apfs_dir_lookup(a, dirs[i], l.e[k].name, &r2);
            apfs_dir_lookup(a, dirs[i], l.e[k].name, &r3);
            snprintf(miss, sizeof miss, "%s~", l.e[k].name);
            int m1 = apfs_find(a, dirs[i], miss, &no, 0), m2 = apfs_dir_lookup(a, dirs[i], miss, &no), m3 = apfs_dir_lookup(a, dirs[i], miss, &no);
            if (r1 != l.e[k].id || r2 != r1 || r3 != r1 || !m1 || !m2 || !m3) { if (wrong++ < 10) printf("WRONG: %s in folder %llu: %llu, found %llu %llu %llu; missing name: %d %d %d\n",
                l.e[k].name, (unsigned long long)dirs[i], (unsigned long long)l.e[k].id, (unsigned long long)r1, (unsigned long long)r2, (unsigned long long)r3, m1, m2, m3); }
            names++;
            if (!apfs_inode_get(a, l.e[k].id, &n) && (n.mode & 0170000) == 0040000 && nd < (1u << 20)) dirs[nd++] = l.e[k].id;
        }
    }
    printf("%s: %zu names in %zu folders, %zu wrong; by hash: %s; %zu names not plain ASCII\n", wrong ? "FAIL" : "ok", names, nd, wrong, apfs_by_hash(a) ? "yes" : "no", other);
    return wrong != 0;
}
typedef struct { char p[1024]; } bpath;
typedef struct { apfs *a; bpath *v; size_t n, cap; } blist;
typedef struct { blist *l; const char *dir; } bdir;
static int bench_cb(void *ctx, const char *name, uint64_t id, int dtype) {
    bdir *d = ctx; char p[1024];
    if (d->l->n >= 3000) return 1;
    snprintf(p, sizeof p, "%s/%s", d->dir, name);
    if (dtype == 4) { bdir k = { d->l, p }; apfs_readdir(d->l->a, id, bench_cb, &k); return 0; }
    snprintf(d->l->v[d->l->n++].p, 1024, "%s", p);
    return 0;
}
typedef struct { blist *l; int how; volatile LONG next, bad, done; ULONGLONG until; } brun;
static DWORD WINAPI bench_thread(void *ctx) {
    brun *r = ctx;
    while (GetTickCount64() < r->until) {
        const char *p = r->l->v[(uint32_t)InterlockedIncrement(&r->next) % r->l->n].p;
        uint64_t id = APFS_ROOT_INO; char part[256]; apfs_inode n;
        while (*p) {
            while (*p == '/') p++;
            size_t k = strcspn(p, "/"); if (!k) break;
            memcpy(part, p, k); part[k] = 0; p += k;
            if (r->how == 2 ? apfs_dir_lookup(r->l->a, id, part, &id) : apfs_find(r->l->a, id, part, &id, r->how == 0)) { InterlockedIncrement(&r->bad); break; }
            if (r->how == 2) apfs_inode_get(r->l->a, id, &n);
        }
        InterlockedIncrement(&r->done);
    }
    return 0;
}
static int bench(apfs *a, const char *path, uint64_t id) {
    static const char *names[] = { "entry by entry", "by hash", "from memory" };
    blist l = { a, malloc(3000 * sizeof(bpath)), 0, 3000 };
    bdir d = { &l, path };
    apfs_readdir(a, id, bench_cb, &d);
    if (!l.n) return 1;
    for (int how = 0; how < 3; how++) for (int t = 1; t <= 4; t += 3) {
        brun r = { &l, how, 0, 0, 0, GetTickCount64() + 1500 };
        HANDLE h[4];
        for (int i = 0; i < t; i++) h[i] = CreateThread(NULL, 0, bench_thread, &r, 0, NULL);
        WaitForMultipleObjects((DWORD)t, h, TRUE, INFINITE);
        printf("%-15s %d thread%s: %8.1f us a path (%ld paths, %ld not found)\n", names[how], t, t > 1 ? "s" : " ", 1500000.0 * t / (r.done ? r.done : 1), r.done, r.bad);
    }
    return 0;
}

int main(int argc, char **argv) {
    if (argc < 3) { fprintf(stderr, "usage: apfs-tool <image> info | ls <path> | find <path> | stat <path> | xattr <path> <name> | cat <path>\n"); return 2; }
    char err[256];
    apfs *a = apfs_open(argv[1], NULL, err, sizeof err);
    if (!a) { fprintf(stderr, "apfs: %s\n", err); return 1; }
    const char *cmd = argv[2], *path = argc > 3 ? argv[3] : "/";
    if (!strcmp(cmd, "info")) { void apfs_debug(apfs *); printf("volume \"%s\"\n", apfs_volume_name(a)); apfs_debug(a); return 0; }
    if (!strcmp(cmd, "check")) return check(a);
    apfs_inode n;
    if (apfs_path(a, path, &n)) { fprintf(stderr, "%s: not found\n", path); return 1; }
    if (!strcmp(cmd, "bench")) return bench(a, !strcmp(path, "/") ? "" : path, n.id);
    if (!strcmp(cmd, "ls")) { apfs_readdir(a, n.id, ls_cb, a); return 0; }
    if (!strcmp(cmd, "find")) { at_dir d = { a, !strcmp(path, "/") ? "" : path }; apfs_readdir(a, n.id, find_cb, &d); return 0; }
    if (!strcmp(cmd, "stat")) {
        printf("inode %llu parent %llu mode %06o uid %u gid %u nlink %u size %llu flags 0x%x stream %llu\n",
               (unsigned long long)n.id, (unsigned long long)n.parent, n.mode, n.uid, n.gid, n.nlink,
               (unsigned long long)n.size, n.bsd_flags, (unsigned long long)n.private_id);
        return 0;
    }
    if (!strcmp(cmd, "xattr") && argc > 4) {
        uint8_t *d; uint64_t len;
        if (apfs_xattr(a, n.id, argv[4], &d, &len)) { fprintf(stderr, "no xattr %s\n", argv[4]); return 1; }
        printf("%llu bytes:", (unsigned long long)len);
        for (uint64_t i = 0; i < len && i < 32; i++) printf(" %02x", d[i]);
        printf("\n");
        return 0;
    }
    if (!strcmp(cmd, "cat")) {
        _setmode(_fileno(stdout), _O_BINARY);
        static uint8_t buf[1 << 20];
        for (uint64_t off = 0; off < n.size; off += sizeof buf) {
            int64_t got = apfs_stream_read(a, n.private_id, n.size, off, buf, sizeof buf);
            if (got <= 0) break;
            fwrite(buf, 1, (size_t)got, stdout);
        }
        return 0;
    }
    fprintf(stderr, "unknown command %s\n", cmd);
    return 2;
}
