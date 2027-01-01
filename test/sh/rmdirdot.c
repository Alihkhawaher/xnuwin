// rmdir("folder/.") fails with EINVAL and rmdir("folder/..") too or with ENOTEMPTY, and the folder stays: diskarbitrationd calls it for each
// name it reads in /Volumes at its start, "." among them, and an empty /Volumes was gone.    clang -o rmdirdot rmdirdot.c
extern int printf(const char *, ...), mkdir(const char *, unsigned short), rmdir(const char *), access(const char *, int), chdir(const char *), unlinkat(int, const char *, int), *__error(void);
static int bad; static void say(int ok, const char *s, int r) { printf("%s %s: %d, errno %d\n", ok ? "ok  " : "FAIL", s, r, r ? *__error() : 0); bad += !ok; }
#define D "/tmp/xw-rmdirdot"
int main(void) {
    int r; mkdir(D, 0755); mkdir(D "/in", 0755);
    r = rmdir(D "/in/."); say(r && *__error() == 22 && !access(D "/in", 0), "folder/.", r);
    r = rmdir(D "/in/./"); say(r && *__error() == 22 && !access(D "/in", 0), "folder/./", r);
    r = unlinkat(-2, D "/in/.", 0x80); say(r && *__error() == 22 && !access(D "/in", 0), "folder/. by unlinkat", r);
    r = rmdir(D "/in/.."); say(r && (*__error() == 66 || *__error() == 22) && !access(D "/in", 0), "folder/..", r);
    chdir(D "/in"); r = rmdir("."); say(r && *__error() == 22 && !access(D "/in", 0), ".", r); chdir("/");
    r = rmdir(D "/in/"); say(!r && access(D "/in", 0), "folder/ goes", r);
    r = rmdir(D); say(!r && access(D, 0), "folder goes", r); return bad != 0;
}
