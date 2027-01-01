// mach_vm_read of another program's memory (debuggers, sample, Xcode's previews): the bytes come as memory of one's own; an address with
// nothing there is an error, not half the bytes. As root (task_for_pid).      clang -o vmread vmread.c
typedef unsigned u; typedef unsigned long long q;
extern int printf(const char *, ...), fork(void), kill(int, int), task_for_pid(u, int, u *), mach_vm_read(u, q, q, q *, u *), mach_vm_deallocate(u, q, q);
extern u mach_task_self_, sleep(u); extern void _exit(int);
static char big[300000];
int main(void) {
    int bad = 0, c;
    for (u i = 0; i < sizeof big; i++) big[i] = (char)(i * 7 + (i >> 8));
    if (!(c = fork())) { big[5] = 'c'; sleep(30); _exit(0); }          // the child's memory, not the parent's
    sleep(1);
    u t = 0, n = 0; q at = 0; int r = task_for_pid(mach_task_self_, c, &t);
    printf("%s task_for_pid: %d\n", r ? "FAIL" : "ok  ", r); bad += r != 0;
    r = mach_vm_read(t, (q)big, sizeof big, &at, &n);
    int same = !r && n == sizeof big && ((char *)at)[5] == 'c';
    for (u i = 6; same && i < n; i++) same = ((char *)at)[i] == big[i];
    printf("%s mach_vm_read: %d, %u bytes%s\n", same ? "ok  " : "FAIL", r, n, same ? ", the child's" : ""); bad += !same;
    if (!r) mach_vm_deallocate(mach_task_self_, at, n);
    r = mach_vm_read(t, 0x10, 100, &at, &n);
    printf("%s nothing there: %d (want 1)\n", r == 1 ? "ok  " : "FAIL", r); bad += r != 1;
    kill(c, 9);
    return bad;
}
