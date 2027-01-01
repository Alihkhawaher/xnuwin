// A big program's file mapped to be read is the file itself, not a copy (loader/bsd.c): is it still right to read, in a
// fork's child, when it is made writable, and is the file left alone?      clang -o bigmap bigmap.c; bigmap FILE (a Mach-O over 4 MB)
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <fcntl.h>
#include <unistd.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/wait.h>
static int bad; static void say(int ok, const char *what) { printf("%s %s\n", ok ? "ok  " : "FAIL", what); fflush(stdout); bad |= !ok; }
static int same(int fd, const unsigned char *p, off_t from, off_t n) {
    static unsigned char b[1 << 20]; for (off_t o = 0; o < n; o += sizeof b) { ssize_t k = pread(fd, b, sizeof b, from + o); if (k <= 0) return 0; if (k > n - o) k = n - o; if (memcmp(b, p + o, k)) return 0; } return 1; }
int main(int c, char **v) {
    int fd = open(v[1], O_RDONLY), st; struct stat s; if (fd < 0 || fstat(fd, &s)) { perror(v[1]); return 2; }
    lseek(fd, 123, SEEK_SET);
    unsigned char *p = mmap(0, s.st_size, PROT_READ, MAP_PRIVATE, fd, 0);
    say(lseek(fd, 0, SEEK_CUR) == 123, "mapping it does not move the file's position");
    say(p != MAP_FAILED && same(fd, p, 0, s.st_size), "the whole file reads the same");
    say(lseek(fd, 0, SEEK_CUR) == 123, "nor does pread");
    off_t at = (s.st_size / 2) & ~0xFFFll; at |= 0x3000;                       // not on 64 KB
    unsigned char *q = mmap(0, s.st_size - at, PROT_READ, MAP_PRIVATE, fd, at);
    say(q != MAP_FAILED && same(fd, q, at, s.st_size - at), "and from its middle to its end");
    int k = 1; for (off_t i = s.st_size - at; i & 0xFFF; i++) k &= !q[i]; say(k, "zeros after the end");
    pid_t f = fork(); if (!f) _exit(!(same(fd, p, 0, s.st_size) && same(fd, q, at, s.st_size - at)));
    waitpid(f, &st, 0); say(WIFEXITED(st) && !WEXITSTATUS(st), "a fork's child reads both");
    unsigned char was = q[5]; int m = mprotect(q, s.st_size - at, PROT_READ | PROT_WRITE); if (!m) q[5] = was + 1;
    unsigned char now; pread(fd, &now, 1, at + 5); say(!m && q[5] == (unsigned char)(was + 1) && now == was && p[at + 5] == was, "made writable: ours changes, the file does not");
    f = fork(); if (!f) _exit(q[5] != (unsigned char)(was + 1)); waitpid(f, &st, 0); say(WIFEXITED(st) && !WEXITSTATUS(st), "a child has the change");
    say(!munmap(q, s.st_size - at) && !munmap(p, s.st_size), "unmapped"); close(fd);
    return bad;
}
