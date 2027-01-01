// pidpath0.c: proc_pidinfo(PROC_PIDPATHINFO) gives 0 and the path, as XNU; proc_pidpath its length (loader/bsd.c, case 336). CloudKit takes a
// client for ended if the first is not 0.      clang -w -o pidpath0 pidpath0.c; exit status: how many were wrong
#include <libproc.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
static int bad;
static void is(const char *w, int ok, long got) { bad += !ok; printf("%s %s: %ld\n", ok ? "ok  " : "FAIL", w, got); }
int main(void) {
    char b[4096] = "", c[4096] = ""; int p[2] = { getpid(), 1 };
    for (int i = 0; i < 2; i++) {
        *b = *c = 0; int r = proc_pidinfo(p[i], 11, 1, b, 1024), l = proc_pidpath(p[i], c, sizeof c);
        is("proc_pidinfo", r == 0, r); is("its path", b[0] == '/' && !strcmp(b, c), (long)strlen(b)); is("proc_pidpath", l == (int)strlen(c) && l > 0, l);
    }
    *b = 0; int r = proc_pidinfo(99999, 11, 1, b, 1024); is("nobody: 0 and no path", r == 0 && !*b, r); r = proc_pidpath(99999, b, sizeof b); is("nobody's path", r <= 0, r);
    printf(bad ? "%d WRONG\n" : "all ok\n", bad); return bad;
}
