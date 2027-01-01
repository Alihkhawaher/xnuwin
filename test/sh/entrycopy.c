// entrycopy.c: a memory entry that is a copy (MAP_MEM_VM_COPY, what XPC sends large data with), of memory of every kind of making:
// whole, the end given back, over two allocations, inside one, a file's.    clang -w -o entrycopy entrycopy.c; exit status: how many were wrong
#include <mach/mach.h>
#include <mach/mach_vm.h>
#include <stdio.h>
#include <string.h>
#include <fcntl.h>
#include <sys/mman.h>
static int bad;
static void try(const char *what, mach_vm_address_t a, memory_object_size_t n) {
    mach_port_t e = 0; memory_object_size_t got = n; mach_vm_address_t to = 0; mach_port_t t = mach_task_self();
    kern_return_t k = mach_make_memory_entry_64(t, &got, a, MAP_MEM_VM_COPY | 0x40 | VM_PROT_READ | VM_PROT_WRITE, &e, 0), k2 = -1; int same = 0, own = 0;
    if (!k) k2 = mach_vm_map(t, &to, got, 0, VM_FLAGS_ANYWHERE, e, 0, TRUE, VM_PROT_READ | VM_PROT_WRITE, VM_PROT_READ | VM_PROT_WRITE, VM_INHERIT_NONE);
    if (!k && !k2) { same = !memcmp((void *)a, (void *)to, n); *(char *)to ^= 1; own = *(char *)to != *(char *)a; }
    int ok = same && own && got >= n; bad += !ok; printf("%s %s: entry %d, map %d, same %d, own %d\n", ok ? "ok  " : "FAIL", what, k, k2, same, own);
}
int main(void) {
    mach_port_t t = mach_task_self(); mach_vm_address_t a = 0, b; size_t K = 0x40000;
    mach_vm_allocate(t, &a, K, VM_FLAGS_ANYWHERE); memset((void *)a, 'a', K); try("whole", a, K); try("inside", a + 0x3000, 0x9000);
    mach_vm_deallocate(t, a + 0x33000, 0xd000); try("the end given back", a, 0x33000); try("the end given back, 100 bytes less", a, 0x33000 - 100);
    a = 0; mach_vm_allocate(t, &a, 2 * K, VM_FLAGS_ANYWHERE); mach_vm_deallocate(t, a, 2 * K); b = a + K;
    if (!mach_vm_allocate(t, &a, K, 0) && !mach_vm_allocate(t, &b, K, 0)) { memset((void *)a, 'b', 2 * K); try("over two", a + 0x1000, 2 * K - 0x2000); } else puts("over two: no room");
    int f = open("/bin/ls", O_RDONLY); void *p = mmap(0, 0x8000, PROT_READ, MAP_PRIVATE, f, 0); try("a file", (mach_vm_address_t)p, 0x8000);
    b = 0; mach_vm_allocate(t, &b, K, VM_FLAGS_ANYWHERE); mach_vm_deallocate(t, b, K);
    mach_port_t e = 0; memory_object_size_t n = K; kern_return_t k = mach_make_memory_entry_64(t, &n, b, MAP_MEM_VM_COPY | 3, &e, 0);
    bad += !k; printf("%s nothing there: %d\n", k ? "ok  " : "FAIL", k); printf(bad ? "%d WRONG\n" : "all ok\n", bad); return bad;
}
