// The values of an IOSurface (IOSurfaceSetValue) are the same in every program that has it, also large ones, and "CreationProperties" is among
// them.        clang -fobjc-arc -framework Foundation -framework IOSurface -o surfvals surfvals.m; surfvals      exit status: how many were wrong
#import <Foundation/Foundation.h>
#import <IOSurface/IOSurface.h>
static int bad; static void ok(const char *w, int good) { printf("%s %s\n", good ? "ok  " : "FAIL", w); bad += !good; }
static id val(IOSurfaceRef s, NSString *k) { return (__bridge_transfer id)IOSurfaceCopyValue(s, (__bridge CFStringRef)k); }
static void set(IOSurfaceRef s, NSString *k, id v) { IOSurfaceSetValue(s, (__bridge CFStringRef)k, (__bridge CFTypeRef)v); }
static NSData *big(int n, int seed) { NSMutableData *d = [NSMutableData dataWithLength:n]; for (int i = 0; i < n; i++) ((char *)d.mutableBytes)[i] = i * 7 + seed; return d; }
int main(int c, char **v) { @autoreleasepool {
    NSDictionary *nest = @{ @"a": @[ @1, @"two", @YES, @{ @"x": @-3 } ], @"empty": @{}, @"last": [@"d" dataUsingEncoding:4] };
    if (c > 1) {                       // the other program
        IOSurfaceRef s = IOSurfaceLookup(atoi(v[1])); ok("the other program finds it", s != NULL); if (!s) return 1;
        ok("a string", [val(s, @"word") isEqual:@"h\u00e9llo"]); ok("a number", [val(s, @"num") isEqual:@123456789012]);
        ok("dictionaries and lists in one another", [val(s, @"nest") isEqual:nest]); ok("100 KB", [val(s, @"big") isEqual:big(100000, 3)]);
        ok("what it was made with", [val(s, @"CreationProperties")[(id)kIOSurfaceWidth] intValue] == 64);
        ok("all of them at once", [(__bridge_transfer NSDictionary *)IOSurfaceCopyAllValues(s) count] >= 5);
        set(s, @"word", @"back"); set(s, @"big2", big(50000, 9)); IOSurfaceRemoveValue(s, CFSTR("num")); return bad;
    }
    IOSurfaceRef s = IOSurfaceCreate((__bridge CFDictionaryRef)@{ (id)kIOSurfaceWidth: @64, (id)kIOSurfaceHeight: @32, (id)kIOSurfaceBytesPerElement: @4, @"IOSurfaceIsGlobal": @YES });
    ok("what it was made with, here", [val(s, @"CreationProperties")[(id)kIOSurfaceHeight] intValue] == 32);
    ok("a value nobody set", val(s, @"nothing") == nil);
    set(s, @"word", @"h\u00e9llo"); set(s, @"num", @123456789012); set(s, @"nest", nest); set(s, @"big", big(100000, 3));
    ok("its own, read back", [val(s, @"word") isEqual:@"h\u00e9llo"]);
    fflush(stdout); NSTask *t = [NSTask launchedTaskWithLaunchPath:@(v[0]) arguments:@[ @(IOSurfaceGetID(s)).stringValue ]]; [t waitUntilExit]; bad += t.terminationStatus;
    ok("the other one's change", [val(s, @"word") isEqual:@"back"]); ok("its large one", [val(s, @"big2") isEqual:big(50000, 9)]); ok("what it removed", val(s, @"num") == nil);
    IOSurfaceRemoveAllValues(s); ok("all removed", val(s, @"word") == nil && val(s, @"nest") == nil);
    CFRelease(s);
    return bad;
} }
