// macOS x86_64 test program: what asking for every file of a folder costs (Apple's clang-stat-cache, find, git status).
//   walkstat DIR [bulk]      walks DIR as clang-stat-cache does: opendir, readdir, and lstat and stat of every entry (links are not
//                            followed into); bulk: getattrlistbulk instead, as fts, ls -l and Finder. Prints how many, a sum over what
//                            stat said (equal before and after a change of the loader: nothing it says has changed), and the time
//                            each kind of call took.
//   walkstat many N DIR      makes DIR with N files, lists it (each name must come exactly once), and removes it. Exit 0: all came once
//   walkstat read FILE...    reads the files whole, 1 MB at a time: MB, ms, MB a second
typedef unsigned long size_t; typedef unsigned long long u64; typedef unsigned int u32; typedef unsigned short u16; typedef unsigned char u8;
int printf(const char *, ...); int snprintf(char *, size_t, const char *, ...); int atoi(const char *); int strcmp(const char *, const char *);
void *malloc(size_t); void free(void *); void *memset(void *, int, size_t); char *strdup(const char *); size_t strlen(const char *);
int open(const char *, int, ...); int close(int); long read(int, void *, size_t); int mkdir(const char *, int); int rmdir(const char *); int unlink(const char *);
u64 mach_absolute_time(void);              // ns here (commpage)
typedef struct { u64 ino, off; u16 reclen, namlen; u8 type; char name[1024]; } dent;
typedef struct { u64 w[18]; } stat64;      // dev 0 (u32), mode +4 (u16), nlink +6, ino +8, uid +16, gid +20, rdev, atime 4,5 mtime 6,7 ctime 8,9 birth 10,11, size 12, blocks 13, blksize, flags
void *opendir(const char *) __asm("_opendir$INODE64"); dent *readdir(void *) __asm("_readdir$INODE64"); int closedir(void *);
int lstat(const char *, stat64 *) __asm("_lstat$INODE64"); int stat(const char *, stat64 *) __asm("_stat$INODE64");
int getattrlistbulk(int, void *, void *, size_t, u64);
static u64 t_dir, t_l, t_s, n_dir, n_file, n_link, n_bad, sum; static int bulk;
static double ms(u64 t) { return (double)t / 1e6; }
static void add(const char *name, const stat64 *st) {      // all but the time of the last read; the order doesn't matter
    u64 h = 1469598103934665603ull;
    for (const char *c = name; *c; c++) h = (h ^ (u8)*c) * 1099511628211ull;
    for (int i = 0; i < 15; i++) if (i != 4 && i != 5) h = (h ^ st->w[i]) * 1099511628211ull;
    sum += h;
}
static void walk(const char *dir) {
    char **todo = 0, p[2048]; int n = 0, room = 0;
#define LATER(name) do { if (n == room) { char **m = malloc(sizeof *m * (size_t)(room = room * 2 + 64)); for (int i = 0; i < n; i++) m[i] = todo[i]; free(todo); todo = m; } todo[n++] = strdup(name); } while (0)
    u64 t = mach_absolute_time();
    if (bulk) {
        static u8 buf[1 << 17]; u32 al[6] = { 5, 0x80000000u | 0x1 | 0x8 | 0x400 | 0x2000000 | 0x20000, 0, 0, 0x2, 0 };   // name, type, mtime, mode, file id; size
        int fd = open(dir, 0x100000), c;
        if (fd < 0) { n_bad++; return; }
        while ((c = getattrlistbulk(fd, al, buf, sizeof buf, 0)) > 0)
            for (u8 *e = buf; c--; e += *(u32 *)e) {
                const char *name = (const char *)e + 24 + *(int *)(e + 24); u32 type = *(u32 *)(e + 32);
                u64 h = 1469598103934665603ull;
                for (const char *q = name; *q; q++) h = (h ^ (u8)*q) * 1099511628211ull;
                for (u32 i = 32; i < (type == 2 ? 64u : 72u); i += 4) h = (h ^ *(u32 *)(e + i)) * 1099511628211ull;
                sum += h;
                if (type == 2) { n_dir++; LATER(name); } else if (type == 5) n_link++; else n_file++;
            }
        if (c < 0) n_bad++;
        close(fd); t_dir += mach_absolute_time() - t;
    } else {
        void *d = opendir(dir); dent *e; stat64 st;
        if (!d) { n_bad++; return; }
        while ((e = readdir(d))) {
            u64 a = mach_absolute_time(); t_dir += a - t; t = a;
            if (!strcmp(e->name, ".") || !strcmp(e->name, "..")) continue;
            snprintf(p, sizeof p, "%s/%s", dir, e->name);
            memset(&st, 0, sizeof st);
            if (lstat(p, &st)) n_bad++; else add(e->name, &st);
            a = mach_absolute_time(); t_l += a - t; t = a;
            int dirhere = (*(u16 *)((u8 *)&st + 4) & 0170000) == 0040000;
            memset(&st, 0, sizeof st);
            if (!stat(p, &st)) add(e->name, &st);          // (a link may lead nowhere)
            a = mach_absolute_time(); t_s += a - t; t = a;
            if (dirhere) { n_dir++; LATER(e->name); } else if (e->type == 10) n_link++; else n_file++;
        }
        closedir(d); t_dir += mach_absolute_time() - t;
    }
    for (int i = 0; i < n; i++) { snprintf(p, sizeof p, "%s/%s", dir, todo[i]); free(todo[i]); walk(p); }
    free(todo);
}
int main(int argc, char **argv) {
    if (argc > 2 && !strcmp(argv[1], "read")) {
        char *b = malloc(1 << 20); u64 all = 0, t = mach_absolute_time(); long k;
        for (int i = 2; i < argc; i++) { int fd = open(argv[i], 0); if (fd < 0) { printf("FAIL %s\n", argv[i]); continue; } while ((k = read(fd, b, 1 << 20)) > 0) all += (u64)k; close(fd); }
        t = mach_absolute_time() - t;
        printf("%.1f MB in %.0f ms, %.0f MB a second\n", (double)all / 1048576, ms(t), (double)all / 1048576 / (ms(t) / 1000));
        return 0;
    }
    if (argc > 3 && !strcmp(argv[1], "many")) {
        int n = atoi(argv[2]), bad = 0; char p[2048]; u8 *seen = malloc((size_t)n); memset(seen, 0, (size_t)n);
        mkdir(argv[3], 0755);
        for (int i = 0; i < n; i++) { snprintf(p, sizeof p, "%s/file-with-a-name-%06d", argv[3], i); int fd = open(p, 0x201, 0644); if (fd < 0) bad++; else close(fd); }
        u64 t = mach_absolute_time(); void *d = opendir(argv[3]); dent *e; int got = 0;
        while (d && (e = readdir(d))) if (strlen(e->name) == 23) { int k = atoi(e->name + 17); if (k < 0 || k >= n || seen[k]++) bad++; got++; }
        if (d) closedir(d);
        t = mach_absolute_time() - t;
        // a file made and one removed while the folder is read: all others still come, and once
        memset(seen, 0, (size_t)n); d = opendir(argv[3]); int got2 = 0;
        for (int k = 0; d && (e = readdir(d)); k++) {
            if (k == 5) { snprintf(p, sizeof p, "%s/file-with-a-name-%06d", argv[3], n - 1); unlink(p); snprintf(p, sizeof p, "%s/zz-new", argv[3]); int fd = open(p, 0x201, 0644); if (fd >= 0) close(fd); }
            if (strlen(e->name) == 23) { int i = atoi(e->name + 17); if (i >= 0 && i < n && !seen[i]++) got2++; else bad++; }
        }
        if (d) closedir(d);
        for (int i = 0; i < n; i++) { snprintf(p, sizeof p, "%s/file-with-a-name-%06d", argv[3], i); unlink(p); }
        snprintf(p, sizeof p, "%s/zz-new", argv[3]); unlink(p);
        if (rmdir(argv[3])) bad++;
        int ok = !bad && got == n && got2 >= n - 1;
        printf("%s   %d files listed in %.1f ms: %d came, %d with one removed and one made meanwhile, %d wrong\n", ok ? "ok" : "FAIL", n, ms(t), got, got2, bad);
        return !ok;
    }
    if (argc < 2) { printf("walkstat DIR [bulk] | many N DIR | read FILE...\n"); return 2; }
    bulk = argc > 2 && !strcmp(argv[2], "bulk");
    u64 t = mach_absolute_time();
    walk(argv[1]);
    t = mach_absolute_time() - t;
    printf("%llu files, %llu folders, %llu links, %llu refused, sum %016llx; %.0f ms: listing %.0f, lstat %.0f, stat %.0f\n",
           n_file, n_dir, n_link, n_bad, sum, ms(t), ms(t_dir), ms(t_l), ms(t_s));
    return n_bad != 0;
}
