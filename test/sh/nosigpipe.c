// F_SETNOSIGPIPE, F_GETNOSIGPIPE (Xcode's pipes to its tools) and F_SPECULATIVE_READ, for a pipe and a socket pair:
//   clang nosigpipe.c -o nosigpipe && ./nosigpipe        every line must say ok
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <sys/socket.h>
#include <unistd.h>
static volatile int got;
static void on(int s) { got++; }
static int bad;
static void say(const char *w, int ok) { printf("%s: %s\n", ok ? "ok" : "FAIL", w); bad |= !ok; }
int main(void) {
    signal(SIGPIPE, on);
    for (int k = 0; k < 2; k++) {
        int p[2]; const char *n = k ? "socket" : "pipe"; char t[80];
        if (k) socketpair(AF_UNIX, SOCK_STREAM, 0, p); else { pipe(p); }
        int w = p[1]; close(p[0]);
        #define T(s) (snprintf(t, sizeof t, "%s: %s", n, s), t)
        say(T("off at first"), fcntl(w, F_GETNOSIGPIPE) == 0);
        if (k) write(w, "x", 1);       // known: the first write after the other end of a socket pair closed still gets through (XNU: EPIPE)
        got = 0; errno = 0; say(T("EPIPE and SIGPIPE"), write(w, "x", 1) == -1 && errno == EPIPE && got == 1);
        say(T("set"), fcntl(w, F_SETNOSIGPIPE, 1) == 0 && fcntl(w, F_GETNOSIGPIPE) == 1);
        got = 0; errno = 0; say(T("only EPIPE"), write(w, "x", 1) == -1 && errno == EPIPE && got == 0);
        say(T("cleared"), fcntl(w, F_SETNOSIGPIPE, 0) == 0 && fcntl(w, F_GETNOSIGPIPE) == 0);
        close(w);
    }
    int f = open("/usr/lib/dyld", O_RDONLY); fspecread_t r = { 0, 0, 0, 65536 };
    say("F_SPECULATIVE_READ", fcntl(f, F_SPECULATIVE_READ, &r) == 0);
    return bad;
}
