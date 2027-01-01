// surfent.m: can a surface's memory be handed on as a memory entry (what xpc_shmem_create does)?
#import <Foundation/Foundation.h>
#import <IOSurface/IOSurface.h>
#include <mach/mach.h>
#include <mach/mach_vm.h>
#include <xpc/xpc.h>
int main(void) {
  NSDictionary *d = @{ @"IOSurfaceWidth": @1179, @"IOSurfaceHeight": @2556, @"IOSurfaceBytesPerElement": @4, @"IOSurfacePixelFormat": @((int)'BGRA') };
  IOSurfaceRef s = IOSurfaceCreate((__bridge CFDictionaryRef)d); printf("surface %p\n", s); if (!s) return 1;
  void *b = IOSurfaceGetBaseAddress(s); size_t n = IOSurfaceGetAllocSize(s); printf("base %p size 0x%zx\n", b, n);
  int prots[] = { 3, 1, 3 | 0x20000, 3 | 0x400000, 3 | 0x2000000, 3 | 0x200000, 3 | 0x20000 | 0x400000 };
  for (int i = 0; i < 7; i++) { mach_vm_size_t sz = n; mach_port_t e = 0; kern_return_t kr = mach_make_memory_entry_64(mach_task_self(), &sz, (mach_vm_offset_t)b, prots[i], &e, 0);
    mach_vm_address_t a = 0; kern_return_t k2 = kr ? -1 : mach_vm_map(mach_task_self(), &a, sz, 0, 1, e, 0, 0, 3, 3, 1); int same = 0; if (!k2) { ((int *)b)[5] = 77 + i; same = ((int *)a)[5] == 77 + i; }
    printf("%s entry prot 0x%x: kr %d size 0x%llx, map kr %d, same memory %d\n", !kr && !k2 && same == !(prots[i] & 0x220000) ? "ok  " : "FAIL", prots[i], kr, sz, k2, same); }
  xpc_object_t x = xpc_shmem_create(b, n); void *m = 0; size_t g = x ? xpc_shmem_map(x, &m) : 0; if (m) ((int *)b)[6] = 1234; printf("%s xpc_shmem %p mapped 0x%zx same %d\n", g && ((int *)m)[6] == 1234 ? "ok  " : "FAIL", x, g, m ? ((int *)m)[6] == 1234 : 0);
  return 0; }
