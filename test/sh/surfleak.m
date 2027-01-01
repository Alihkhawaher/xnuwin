// surfleak.m: 300 surfaces of 12 MB made, written and released: does the program's address space come back? And looked-up ones?
#import <Foundation/Foundation.h>
#import <IOSurface/IOSurface.h>
#include <mach/mach.h>
static double vmb(void) { struct task_vm_info t; mach_msg_type_number_t n = TASK_VM_INFO_COUNT; task_info(mach_task_self(), TASK_VM_INFO, (task_info_t)&t, &n); return t.virtual_size / 1048576.0; }
int main(void) {
  NSDictionary *d = @{ @"IOSurfaceWidth": @1179, @"IOSurfaceHeight": @2556, @"IOSurfaceBytesPerElement": @4, @"IOSurfacePixelFormat": @((int)'BGRA') };
  void *last = 0; int same = 0; double a = vmb();
  for (int i = 0; i < 300; i++) { if (i == 20) { printf("first 20: +%.0f MB\n", vmb() - a); a = vmb(); } IOSurfaceRef s = IOSurfaceCreate((__bridge CFDictionaryRef)d); if (!s) { printf("FAIL no surface at %d\n", i); return 1; } IOSurfaceLock(s, 0, 0); void *b = IOSurfaceGetBaseAddress(s); memset(b, i, IOSurfaceGetAllocSize(s)); IOSurfaceUnlock(s, 0, 0); same += b == last; last = b;
    IOSurfaceRef l = IOSurfaceLookup(IOSurfaceGetID(s)); void *lb = l ? IOSurfaceGetBaseAddress(l) : 0; if (!lb || ((unsigned char *)lb)[99] != (unsigned char)i) { printf("FAIL lookup %d\n", i); return 1; } if (l) CFRelease(l); if (((unsigned char *)b)[100] != (unsigned char)i) { printf("FAIL after\n"); return 1; } CFRelease(s); }
  printf("%s address space +%.0f MB after 300 surfaces, same address %d times\n", vmb() - a < 60 ? "ok  " : "FAIL", vmb() - a, same); sleep(3); return 0; }
