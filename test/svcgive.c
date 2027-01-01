// svcgive UID on|load|off NAME...: launchd's enable, bootstrap and disable for many jobs in one message each, as session.c gives the apps their services
// (launchctl takes half a second for each). Run it as root. NAME: a job of /System/Library/LaunchAgents without "com.apple."
typedef unsigned long long u64; typedef unsigned int u32; typedef void *xpc;
int printf(const char *, ...); int snprintf(char *, unsigned long, const char *, ...); int strcmp(const char *, const char *); u64 strtoull(const char *, char **, int);
void *dlsym(void *, const char *); extern u32 bootstrap_port; u64 mach_absolute_time(void); char *xpc_copy_description(xpc);
xpc xpc_dictionary_create(void *, void *, unsigned long), xpc_array_create(void *, unsigned long), xpc_pipe_create_from_port(u32, u32);
void xpc_dictionary_set_uint64(xpc, const char *, u64), xpc_dictionary_set_bool(xpc, const char *, _Bool), xpc_dictionary_set_value(xpc, const char *, xpc), xpc_array_set_string(xpc, unsigned long, const char *);
int main(int argc, char **argv) {
    int (*routine)(xpc, u64, xpc, xpc *, u64) = dlsym((void *)-2, "_xpc_pipe_interface_routine");
    if (argc < 4 || !routine) return printf("routine %p\n", routine), 2;
    int op = !strcmp(argv[2], "on") ? 808 : !strcmp(argv[2], "off") ? 809 : 800;
    xpc d = xpc_dictionary_create(0, 0, 0), a = xpc_array_create(0, 0), r = 0; char s[256];
    for (int i = 3; i < argc; i++) { snprintf(s, sizeof s, op == 800 ? "/System/Library/LaunchAgents/com.apple.%s.plist" : "com.apple.%s", argv[i]); xpc_array_set_string(a, ~0ul, s); }
    xpc_dictionary_set_uint64(d, "type", 8); xpc_dictionary_set_uint64(d, "handle", strtoull(argv[1], 0, 10)); xpc_dictionary_set_value(d, op == 800 ? "paths" : "names", a);
    if (op == 800) xpc_dictionary_set_bool(d, "by-cli", 1);
    xpc_dictionary_set_uint64(d, "subsystem", 3); xpc_dictionary_set_uint64(d, "routine", (u64)op);
    u64 t = mach_absolute_time(); int e = routine(xpc_pipe_create_from_port(bootstrap_port, 0), 0, d, &r, 0);
    printf("%s: %d in %d ms: %s\n", argv[2], e, (int)((mach_absolute_time() - t) / 1000000), r ? xpc_copy_description(r) : "no answer"); return e;
}
