// route.c: a routing socket's RTM_GET, as iOS' nw_route_get_ifindex asks (loader/necp.c).   clang -w -o route route.c; exit status: how many were wrong
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include <errno.h>
#include <fcntl.h>
#include <sys/socket.h>
#include <net/if.h>
#include <net/if_dl.h>
#include <net/route.h>
#include <netinet/in.h>
#include <arpa/inet.h>
static int bad;
static void ask(const char *ip, const char *want) {
    struct { struct rt_msghdr h; char b[256]; } m; memset(&m, 0, sizeof m); static int seq; char got[32] = "none"; int e = 0;
    int v6 = strchr(ip, ':') != NULL, l = v6 ? sizeof(struct sockaddr_in6) : sizeof(struct sockaddr_in);
    if (v6) { struct sockaddr_in6 *a = (void *)m.b; a->sin6_len = l; a->sin6_family = AF_INET6; inet_pton(AF_INET6, ip, &a->sin6_addr); }
    else { struct sockaddr_in *a = (void *)m.b; a->sin_len = l; a->sin_family = AF_INET; inet_pton(AF_INET, ip, &a->sin_addr); }
    struct sockaddr_dl *d = (void *)(m.b + l); d->sdl_len = sizeof *d; d->sdl_family = AF_LINK;
    m.h.rtm_msglen = sizeof m.h + l + sizeof *d; m.h.rtm_version = RTM_VERSION; m.h.rtm_type = RTM_GET; m.h.rtm_flags = RTF_UP | RTF_HOST | RTF_GATEWAY; m.h.rtm_addrs = RTA_DST | RTA_IFP; m.h.rtm_pid = getpid(); m.h.rtm_seq = ++seq;
    int s = socket(PF_ROUTE, SOCK_RAW, PF_ROUTE); if (s < 0) e = errno;
    else if (write(s, &m, m.h.rtm_msglen) < 0) e = errno;
    else { long n = read(s, &m, sizeof m); if (n > (long)sizeof m.h && m.h.rtm_seq == seq && m.h.rtm_pid == getpid() && (m.h.rtm_addrs & RTA_IFP)) { char *p = m.b; p += (p[0] + 3) & ~3; if (m.h.rtm_addrs & RTA_GATEWAY) p += (p[0] + 3) & ~3; if (m.h.rtm_addrs & RTA_NETMASK) p += p[0] ? (p[0] + 3) & ~3 : 4; int ix = ((struct sockaddr_dl *)p)->sdl_index; if (!if_indextoname(ix, got)) snprintf(got, sizeof got, "number %d", ix); }
        fcntl(s, F_SETFL, O_NONBLOCK); char c; int r = read(s, &c, 1), x = errno; if (r != -1 || x != EAGAIN) { bad++; printf("FAIL nothing more to read: %d, errno %d\n", r, x); } }
    if (s >= 0) close(s); int ok = !strcmp(got, want); bad += !ok; printf("%s %s: %s (%s), errno %d\n", ok ? "ok  " : "FAIL", ip, got, want, e);
}
int main(void) { ask("0.0.0.0", "en0"); ask("93.184.215.14", "en0"); ask("127.0.0.1", "lo0"); ask("::1", "lo0"); ask("2606:2800::1", "none"); printf(bad ? "%d WRONG\n" : "all ok\n", bad); return bad; }
