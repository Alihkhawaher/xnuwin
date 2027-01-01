// entrycount.c: ATTR_DIR_ENTRYCOUNT by path, by fd and in getattrlistbulk (loader/bsd.c, dir_entries): the simulated phone's installer asks
// it before it copies an app.     clang -w -o entrycount entrycount.c; exit status: how many were wrong
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <fcntl.h>
#include <sys/attr.h>
#include <sys/stat.h>
static int bad;
static void is(const char *w, int got, int want) { bad += got != want; printf("%s %s: %d (%d)\n", got == want ? "ok  " : "FAIL", w, got, want); }
int main(void) {
    char d[64], c[256]; snprintf(d, sizeof d, "/private/tmp/entrycount.%d", getpid());
    snprintf(c, sizeof c, "mkdir -p %s/sub/deep %s/none; touch %s/a %s/b %s/sub/x; ln -s a %s/l", d, d, d, d, d, d); system(c);
    struct attrlist al = { ATTR_BIT_MAP_COUNT, 0, 0, 0, ATTR_DIR_ENTRYCOUNT, 0, 0 }; struct { unsigned len; int n; } r = { 0, -1 }; int f = open(d, O_RDONLY);
    getattrlist(d, &al, &r, sizeof r, 0); is("by path", r.n, 5); r.n = -1; fgetattrlist(f, &al, &r, sizeof r, 0); is("by fd", r.n, 5);
    snprintf(c, sizeof c, "%s/none", d); r.n = -1; getattrlist(c, &al, &r, sizeof r, 0); is("empty", r.n, 0);
    struct attrlist bl = { ATTR_BIT_MAP_COUNT, 0, ATTR_CMN_RETURNED_ATTRS | ATTR_CMN_NAME, 0, ATTR_DIR_ENTRYCOUNT, 0, 0 }; char buf[4096], *p = buf; int n = getattrlistbulk(f, &bl, buf, sizeof buf, 0), seen = 0;
    for (int i = 0; i < n; i++, p += *(unsigned *)p) {
        attribute_set_t *s = (void *)(p + 4); attrreference_t *nr = (void *)(p + 24); char *nm = (char *)nr + nr->attr_dataoffset;
        if (s->dirattr & ATTR_DIR_ENTRYCOUNT) { is(nm, *(int *)(p + 32), strcmp(nm, "sub") ? 0 : 2); seen++; }
    }
    is("folders in the listing", seen, 2); close(f); snprintf(c, sizeof c, "rm -r %s", d); system(c); printf(bad ? "%d WRONG\n" : "all ok\n", bad); return bad;
}
