# A big program's places to patch are kept after its first start (loader/inject.c). Another program put at its path, of
# the same size and with the same date, must be looked at again: its own system calls are elsewhere.   Needs clang.   bigscan.sh
D=/Users/Shared/bigscan.$$; mkdir -p $D; cd $D; export PATH=/Library/Developer/CommandLineTools/usr/bin:$PATH SDKROOT=$(xcrun --show-sdk-path)
cat > a.c <<'C'
#include <stdio.h>
const unsigned char pad[6 << 20] = { 1, 2, 3 };
__attribute__((noinline)) long pid(void) { long r; __asm__ volatile(
#ifdef B
    " .space 64, 0x90\n"
#endif
    " movl $0x2000014, %%eax\n movq %%rcx, %%r10\n syscall" : "=a"(r) :: "rcx", "r10", "r11", "memory"); return r; }
int getpid(void);
int main(int c, char **v) {
    printf("%s %s%d\n", pid() == getpid() ? "ok  " : "FAIL",
#ifdef B
           "the 2nd program: its own system call ",
#else
           "the 1st program: its own system call ",
#endif
           pad[c & 1] > 0); return 0; }
C
clang -O1 -o one a.c && clang -O1 -DB -o two a.c || exit 1
s1=$(stat -f %z one); s2=$(stat -f %z two); [ $s1 = $s2 ] && echo "ok   both $s1 bytes" || echo "FAIL sizes $s1 $s2: the test needs them alike"
cp one p; touch -t 202601010101 p; ./p; ./p
cat two > p; touch -t 202601010101 p; ./p; ./p                  # written into the same file
rm p; cp one p; touch -t 202601010101 p; ./p                   # a new file at the path
(./p & ./p & ./p & ./p & wait) | sort | uniq -c
cd /; rm -rf $D
