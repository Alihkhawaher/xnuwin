// Many files mapped at once (Xcode's simulator maps the libraries of iOS, 2,600): each mapping has the file's contents, takes no
// memory of its own, and a fork's child has them all too.   cc -o manyviews manyviews.c && ./manyviews
#include <fcntl.h>
#include <mach/mach.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>
#define N 3000
static uint64_t footprint(void) {
    task_vm_info_data_t t; mach_msg_type_number_t n = TASK_VM_INFO_COUNT;
    return task_info(mach_task_self(), TASK_VM_INFO, (task_info_t)&t, &n) ? 0 : t.phys_footprint;
}
int main(int argc, char **argv) {
    const char *f = argc > 1 ? argv[1] : "/usr/share/icu/icudt74l.dat";      // a file that has a section of its own
    static unsigned char *p[N]; int fd = open(f, O_RDONLY), bad = 0, st = 0; struct stat s;
    if (fd < 0 || fstat(fd, &s)) { perror(f); return 1; }
    size_t len = s.st_size < 4 << 20 ? s.st_size : 4 << 20;
    unsigned char *want = malloc(len);
    if (pread(fd, want, len, 0) != (ssize_t)len) { perror("pread"); return 1; }
    uint64_t was = footprint();
    for (int i = 0; i < N; i++) if ((p[i] = mmap(0, len, PROT_READ, MAP_PRIVATE, fd, 0)) == MAP_FAILED) { perror("mmap"); return 1; }
    uint64_t now = footprint();
    for (int i = 0; i < N; i++) if (memcmp(p[i] + (i * 4096ul) % (len - 4096), want + (i * 4096ul) % (len - 4096), 4096)) bad++;
    printf("%s %d mappings of %zu KB: %d wrong\n", bad ? "FAIL" : "ok  ", N, len >> 10, bad);
    long long mb = (long long)(now - was) >> 20;
    printf("%s memory of their own: %lld MB\n", mb > 200 ? "FAIL" : "ok  ", mb);
    fflush(stdout);
    pid_t c = fork();
    if (!c) { int b = 0; for (int i = 0; i < N; i++) if (memcmp(p[i], want, 4096)) b++; _exit(b ? 1 : 0); }
    waitpid(c, &st, 0);
    printf("%s a fork's child reads them all (status 0x%x)\n", st ? "FAIL" : "ok  ", st);
    for (int i = 0; i < N; i++) if (munmap(p[i], len)) bad++;
    return bad || st || mb > 200;
}
