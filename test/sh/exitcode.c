// A program that ends with a negative or large number has ended, and wait gives its low 8 bits (exit(-1): 255). Apple's file system
// tools answer so: apfs.util -p says -1 for "mine", and diskarbitrationd knows no volume without it.      clang -o exitcode exitcode.c
extern int printf(const char *, ...), fork(void), waitpid(int, int *, int), fflush(void *); extern void _exit(int);
int main(void) {
    int codes[] = {0, 1, 255, 256, -1, -2, -6, 0x5EC00006}, bad = 0;
    for (unsigned i = 0; i < sizeof codes / sizeof *codes; i++) {
        int st = -1, p = fork(); if (!p) _exit(codes[i]);
        waitpid(p, &st, 0); int ok = st == (codes[i] & 0xFF) << 8; bad += !ok;
        printf("%s exit(%d): status %x\n", ok ? "ok  " : "FAIL", codes[i], st); fflush(0);
    }
    return bad != 0;
}
