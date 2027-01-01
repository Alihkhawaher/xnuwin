// The end of another program as a dispatch source reports it: only the notes asked for (Xcode asks for the exit status alone).
//   cc -o procexit procexit.c && ./procexit        prints ok or FAIL for each mask, exit 1 on a FAIL
#include <dispatch/dispatch.h>
struct dispatch_source_extended_data_s { unsigned long data, status; };      // libdispatch's private source_private.h
size_t dispatch_source_get_extended_data(dispatch_source_t, struct dispatch_source_extended_data_s *, size_t);
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/event.h>
#include <sys/wait.h>
extern char **environ;
static int bad;
static void one(unsigned long mask, unsigned long want) {
    pid_t p; char *a[] = { "sh", "-c", "sleep 1; exit 7", NULL };
    if (posix_spawn(&p, "/bin/sh", NULL, NULL, a, environ)) exit(2);
    dispatch_semaphore_t s = dispatch_semaphore_create(0);
    dispatch_source_t d = dispatch_source_create(DISPATCH_SOURCE_TYPE_PROC, p, mask, dispatch_get_global_queue(0, 0));
    __block unsigned long got = 0; __block struct dispatch_source_extended_data_s x = { 0 };
    dispatch_source_set_event_handler(d, ^{ got = dispatch_source_get_data(d); dispatch_source_get_extended_data(d, &x, sizeof x); dispatch_semaphore_signal(s); });
    dispatch_resume(d);
    long late = dispatch_semaphore_wait(s, dispatch_time(DISPATCH_TIME_NOW, 8 * NSEC_PER_SEC));
    int st = (mask & 0x4000000) ? (int)x.status : 7 << 8, ok = !late && got == want && WIFEXITED(st) && WEXITSTATUS(st) == 7;
    printf("%s: asked for %lx, got %lx, status %x%s\n", ok ? "ok" : "FAIL", mask, got, st, late ? " (nothing in 8 s)" : ""); bad |= !ok;
    waitpid(p, &st, 0);
}
int main(void) { one(0x4000000, 0x4000000); one(0x80000000, 0x80000000); one(0x84000000, 0x84000000); return bad; }
