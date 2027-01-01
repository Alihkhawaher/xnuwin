// The disk of the Data volume as macOS's disk service knows it: its storage device is among its parents, it matches APFS and not HFS, and
// diskarbitrationd gives its UUID. Without that CacheDelete takes the volume for a bad one, and Photos imports nothing.    clang -o diskinfo diskinfo.c
extern int printf(const char *, ...); extern void *dlopen(const char *, int), *dlsym(void *, const char *); extern unsigned sleep(unsigned);
static int bad; static void say(int ok, const char *s) { printf("%s %s\n", ok ? "ok  " : "FAIL", s); bad += !ok; }
#define F(l, r, f, ...) r (*f)(__VA_ARGS__) = dlsym(l, #f)
int main(void) {
    void *k = dlopen("/System/Library/Frameworks/IOKit.framework/IOKit", 2), *c = dlopen("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation", 2);
    void *d = dlopen("/System/Library/Frameworks/DiskArbitration.framework/DiskArbitration", 2);
    F(k, void *, IOBSDNameMatching, unsigned, unsigned, const char *); F(k, unsigned, IOServiceGetMatchingService, unsigned, void *); F(k, unsigned, IOIteratorNext, unsigned);
    F(k, int, IOServiceMatchPropertyTable, unsigned, void *, int *); F(k, int, IORegistryEntryCreateIterator, unsigned, const char *, unsigned, unsigned *); F(k, int, IOObjectConformsTo, unsigned, const char *);
    F(c, void *, CFStringCreateWithCString, void *, const char *, unsigned); F(c, void *, CFDictionaryCreateMutable, void *, long, void *, void *); F(c, void, CFDictionarySetValue, void *, void *, void *);
    F(c, void *, CFDictionaryGetValue, void *, void *); F(c, void *, CFURLCreateFromFileSystemRepresentation, void *, const char *, long, unsigned char);
    F(d, void *, DASessionCreate, void *); F(d, void *, DADiskCreateFromVolumePath, void *, void *, void *); F(d, void *, DADiskCopyDescription, void *);
    void *kc = dlsym(c, "kCFTypeDictionaryKeyCallBacks"), *vc = dlsym(c, "kCFTypeDictionaryValueCallBacks");
    unsigned s = IOServiceGetMatchingService(0, IOBSDNameMatching(0, 0, "disk1s2")), it = 0, o; int drive = 0;
    IORegistryEntryCreateIterator(s, "IOService", 3, &it); while ((o = IOIteratorNext(it))) drive |= IOObjectConformsTo(o, "IOBlockStorageDevice");
    say(s && drive, "the volume's disk has a storage device above it");
    const char *type[] = {"41504653-0000-11AA-AA11-00306543ECAC", "48465300-0000-11AA-AA11-00306543ECAC"};
    for (int i = 0; i < 2; i++) {
        void *m = CFDictionaryCreateMutable(0, 0, kc, vc); int yes = -1; CFDictionarySetValue(m, CFStringCreateWithCString(0, "Content Hint", 0x600), CFStringCreateWithCString(0, type[i], 0x600));
        int r = IOServiceMatchPropertyTable(s, m, &yes); say(!r && yes == !i, i ? "it does not match HFS" : "it matches APFS");
    }
    void *ses = DASessionCreate(0), *url = CFURLCreateFromFileSystemRepresentation(0, "/System/Volumes/Data", 20, 1), *key = *(void **)dlsym(d, "kDADiskDescriptionVolumeUUIDKey"), *id = 0;
    for (int i = 0; i < 10 && !id; i++) {                              // its probe takes a second or two after the start
        void *disk = DADiskCreateFromVolumePath(0, ses, url), *desc = disk ? DADiskCopyDescription(disk) : 0; id = desc ? CFDictionaryGetValue(desc, key) : 0; if (!id) sleep(1);
    }
    say(id != 0, "diskarbitrationd knows the volume's UUID"); return bad != 0;
}
