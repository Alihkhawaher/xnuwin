// volattr.c [PATH...]: a volume's name, UUID, abilities, attributes and creation date in one question, as CoreFoundation asks it
#include <stdio.h>
#include <string.h>
#include <sys/attr.h>
#include <sys/stat.h>
#include <unistd.h>
#include <errno.h>
#pragma pack(4)
struct ans { u_int32_t len; attribute_set_t got; struct timespec born; attrreference_t name; vol_capabilities_attr_t caps; uuid_t id; vol_attributes_attr_t at; char s[256]; };
#pragma pack()
static int one(const char *p) {
    struct attrlist a = { ATTR_BIT_MAP_COUNT, 0, ATTR_CMN_RETURNED_ATTRS | ATTR_CMN_CRTIME, ATTR_VOL_INFO | ATTR_VOL_NAME | ATTR_VOL_CAPABILITIES | ATTR_VOL_UUID | ATTR_VOL_ATTRIBUTES, 0, 0, 0 };
    struct ans r; struct stat st; memset(&r, 0, sizeof r);
    if (getattrlist(p, &a, &r, sizeof r, 0)) { printf("FAIL %s: errno %d\n", p, errno); return 1; }
    stat(p, &st);
    const char *name = (char *)&r.name + r.name.attr_dataoffset; int ids = 0; for (int i = 0; i < 16; i++) ids |= r.id[i];
    int ok = r.got.commonattr == a.commonattr && r.got.volattr == a.volattr && r.born.tv_sec == st.st_birthtimespec.tv_sec && r.born.tv_sec > 0 && strlen(name) + 1 == r.name.attr_length && ids && (r.caps.valid[0] & 1);
    printf("%s %s: \"%s\", born %ld, %u bytes\n", ok ? "ok  " : "FAIL", p, name, (long)r.born.tv_sec, r.len);
    return !ok;
}
int main(int n, char **v) {
    int bad = 0;
    if (n < 2) { bad += one("/"); bad += one("/System/Volumes/Data"); }
    for (int i = 1; i < n; i++) bad += one(v[i]);
    return bad;
}
