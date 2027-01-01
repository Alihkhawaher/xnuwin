// pread and pwrite leave a file's position alone, also beside read and lseek in other threads, through a dup, and at the
// file's end.      clang -o preadpos preadpos.c; preadpos [FOLDER, default /tmp]
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <fcntl.h>
#include <unistd.h>
#include <errno.h>
#include <pthread.h>
#include <sys/wait.h>
static int bad; static void say(int ok, const char *what) { printf("%s %s\n", ok ? "ok  " : "FAIL", what); fflush(stdout); bad |= !ok; }
enum { N = 1 << 20 };                                      // the file: 32-bit numbers, each its own index
static int fd; static volatile int stop; static volatile long wrong, done;
static void *pr(void *a) { unsigned r = (unsigned)(long)a, v; while (!stop) { r = r * 1103515245 + 12345; unsigned i = (r >> 8) % N; if (pread(fd, &v, 4, i * 4ll) != 4 || v != i) wrong++; done++; } return 0; }
static void *pw(void *a) { unsigned r = 7; while (!stop) { r = r * 1103515245 + 12345; unsigned i = (r >> 8) % N; if (pwrite(fd, &i, 4, i * 4ll) != 4) wrong++; done++; } return 0; }
int main(int c, char **v) {
    char p[1024]; snprintf(p, sizeof p, "%s/preadpos.%d", c > 1 ? v[1] : "/tmp", getpid());
    static unsigned b[N]; for (unsigned i = 0; i < N; i++) b[i] = i;
    fd = open(p, O_RDWR | O_CREAT | O_TRUNC, 0600); if (fd < 0 || write(fd, b, sizeof b) != sizeof b) { perror(p); return 2; }
    unsigned x = 0; char z[16];
    lseek(fd, 400, SEEK_SET); say(pread(fd, &x, 4, 8000) == 4 && x == 2000 && lseek(fd, 0, SEEK_CUR) == 400, "pread");
    say(pwrite(fd, &x, 4, 8000) == 4 && lseek(fd, 0, SEEK_CUR) == 400, "pwrite");
    say(read(fd, &x, 4) == 4 && x == 100 && lseek(fd, 0, SEEK_CUR) == 404, "a read after them goes on where it was");
    say(pread(fd, z, 16, sizeof b) == 0 && pread(fd, z, 16, sizeof b - 4) == 4 && lseek(fd, 0, SEEK_CUR) == 404, "pread at the end, and past it");
    int d = dup(fd); pread(d, &x, 4, 40); say(lseek(fd, 0, SEEK_CUR) == 404 && lseek(d, 0, SEEK_CUR) == 404, "through a dup"); close(d);
    pid_t f = fork(); if (!f) { pread(fd, &x, 4, 80); _exit(x != 20 || lseek(fd, 0, SEEK_CUR) != 404); }
    int st; waitpid(f, &st, 0); say(WIFEXITED(st) && !WEXITSTATUS(st) && lseek(fd, 0, SEEK_CUR) == 404, "in a fork's child");
    int e = open(p, O_WRONLY | O_APPEND); lseek(e, 12, SEEK_SET); pwrite(e, b, 4, 0); say(lseek(e, 0, SEEK_CUR) == 12, "pwrite, opened to append"); close(e);
    pthread_t t[4]; long k = 0, off = 0; lseek(fd, 0, SEEK_SET); d = dup(fd);
    for (long i = 0; i < 3; i++) pthread_create(&t[i], 0, pr, (void *)(i + 1)); pthread_create(&t[3], 0, pw, 0);
    for (int r = 0; r < 4; r++) { lseek(d, 0, SEEK_SET); for (unsigned i = 0; i < N / 16; i++, k++) if (read(i & 1 ? d : fd, &x, 4) != 4 || x != i) { off++; lseek(d, (i + 1) * 4ll, SEEK_SET); } }
    stop = 1; for (int i = 0; i < 4; i++) pthread_join(t[i], 0);
    printf("%s reading in order beside 4 threads: %ld of %ld reads off, %ld of %ld preads and pwrites wrong\n", off || wrong ? "FAIL" : "ok  ", off, k, wrong, done);
    unlink(p); say(pread(fd, &x, 4, 444) == 4 && x == 111, "a file already deleted"); return bad || off || wrong; }
