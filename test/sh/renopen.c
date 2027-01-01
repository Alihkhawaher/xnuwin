// A folder is renamed while files in it, and a folder in that, are open: by this program and by another one. Windows alone refuses that.
// The open files go on being the same files, the folder keeps its permissions and time, and a rename that cannot be leaves everything as it was.
// simdiskimaged (Xcode's simulator) moves its finished library file so.        clang -o renopen renopen.c
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <unistd.h>
#include <fcntl.h>
#include <errno.h>
#include <signal.h>
#include <sys/stat.h>
#include <utime.h>
static int bad; static void say(int ok, const char *s) { printf("%s %s\n", ok ? "ok  " : "FAIL", s); bad += !ok; }
static int is(const char *p, const char *want) { char b[64] = ""; int f = open(p, O_RDONLY), n = f < 0 ? -1 : (int)read(f, b, 63); close(f); return n >= 0 && !strcmp(b, want); }
static void put(const char *p, const char *t) { int f = open(p, O_CREAT | O_WRONLY, 0600); write(f, t, strlen(t)); close(f); }
int main(void) {
    char d[64]; snprintf(d, sizeof d, "/private/tmp/renopen-%d", getpid()); mkdir(d, 0755); chdir(d);
    mkdir("a", 0750); mkdir("a/in", 0700); put("a/one", "1"); put("a/in/two", "2"); put("a/three", "3"); symlink("one", "a/link");
    struct utimbuf t = { 1000000000, 1000000000 }; utime("a", &t);
    int f = open("a/one", O_RDWR | O_APPEND), g = open("a/in/two", O_RDONLY), df = open("a", O_RDONLY | O_DIRECTORY);
    say(rename("a", "b") == 0, "a folder with open files, one of them deeper");
    struct stat s, u;
    say(stat("a", &s) == -1 && errno == ENOENT, "the old name is gone");
    say(is("b/one", "1") && is("b/in/two", "2") && is("b/three", "3") && is("b/link", "1"), "all of it is there, a link too");
    write(f, "+", 1); say(is("b/one", "1+"), "what the open file gets is in the moved one");
    say(!fstat(f, &s) && !stat("b/one", &u) && s.st_ino == u.st_ino, "it is the same file");
    stat("b", &s); say((s.st_mode & 0777) == 0750, "the folder's permissions"); say(s.st_mtime == 1000000000, "its time");
    stat("b/in", &s); say((s.st_mode & 0777) == 0700, "those of the folder in it");
    int o = openat(df, "three", O_RDONLY); say(o >= 0, "the open folder leads to its files"); close(o);
    close(f); close(g); close(df);
    int p[2]; pipe(p); pid_t c = fork();                          // another program has the file open
    if (!c) { int h = open("b/one", O_RDONLY); write(p[1], "x", 1); sleep(20); close(h); _exit(0); }
    char x; read(p[0], &x, 1);
    say(rename("b", "c") == 0 && is("c/one", "1+"), "open in another program");
    mkdir("e", 0755); say(rename("c", "e") == 0 && is("e/one", "1+"), "over an empty folder");
    mkdir("full", 0755); put("full/x", "x"); say(rename("e", "full") == -1 && errno == ENOTEMPTY && is("e/one", "1+") && is("full/x", "x"), "not over a full one, and nothing moved");
    say(rename("e", "e/sub") == -1 && is("e/one", "1+"), "not into itself");
    kill(c, SIGKILL); chdir("/"); char r[100]; snprintf(r, sizeof r, "/bin/rm -r %s", d); system(r);
    return bad;
}
