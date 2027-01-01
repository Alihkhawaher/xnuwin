// ptrace(PT_DENY_ATTACH, ...) succeeds, whatever pid is given: programs that ask for passwords end without it
extern int printf(const char *, ...), ptrace(int, int, char *, int), getpid(void);
int main(void) { int a = ptrace(31, getpid(), 0, 0), b = ptrace(31, 0, 0, 0); printf("%s  PT_DENY_ATTACH: %d %d\n", a || b ? "FAIL" : "ok", a, b); return a || b; }
