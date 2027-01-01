// A program written through mapped memory, as a linker does it, after somebody asked for the file already: stat must see that it
// has become one (loader/bsd.c, kept_get).   mapkept FILE
typedef unsigned long size_t;
struct stat { int dev; unsigned short mode, nlink; unsigned long ino; unsigned rest[40]; };   // 64-bit inodes
int printf(const char *, ...); int open(const char *, int, ...); int close(int); int ftruncate(int, long); int unlink(const char *);
void *mmap(void *, size_t, int, int, int, long); int munmap(void *, size_t); int msync(void *, size_t, int); int usleep(unsigned);
void *memcpy(void *, const void *, size_t); int stat(const char *, struct stat *) __asm("_stat$INODE64");
enum { O_RDWR = 2, O_CREAT = 0x200, O_TRUNC = 0x400, PROT_READ = 1, PROT_WRITE = 2, MAP_SHARED = 1, MS_SYNC = 0x10 };
#define MAP_FAILED ((void *)-1)
static int x(const char *p) { struct stat s; return stat(p, &s) ? -1 : (s.mode & 0111) != 0; }
int main(int c, char **v) {
    int bad = 0; if (c < 2) return 2;
    for (int round = 0; round < 6; round++) {
        unlink(v[1]);
        int f = open(v[1], O_RDWR | O_CREAT | O_TRUNC, 0644); ftruncate(f, 65536); close(f);
        int empty = x(v[1]); if (round & 1) usleep(300000);
        f = open(v[1], O_RDWR);
        char *m = mmap(0, 65536, PROT_READ | PROT_WRITE, MAP_SHARED, f, 0);
        if (m == MAP_FAILED) { printf("FAIL mmap\n"); return 1; }
        x(v[1]); if (round & 2) close(f);
        memcpy(m, "#!/bin/sh\n", 10);
        int during = x(v[1]); if (round & 4) msync(m, 65536, MS_SYNC);
        munmap(m, 65536); if (!(round & 2)) close(f);
        int after = x(v[1]); usleep(100000); int later = x(v[1]);
        int ok = empty == 0 && after == 1 && later == 1; bad += !ok;
        printf("%s round %d: empty %d, while mapped %d, after %d, later %d\n", ok ? "ok  " : "FAIL", round, empty, during, after, later);
    }
    unlink(v[1]); return bad;
}
