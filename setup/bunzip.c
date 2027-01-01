// bzip2, as Apple's disk images (UDBZ) hold it: one stream or several after another. The block's checksum is checked.
#include "decode.h"
#include <stdlib.h>
#include <string.h>

typedef struct { const uint8_t *in; size_t n, i; uint32_t acc; int have, bad; } src;
static uint32_t take(src *s, int k) {
    uint32_t v = 0;
    while (k) {
        if (!s->have) { if (s->i == s->n) { s->bad = 1; return 0; } s->acc = s->in[s->i++]; s->have = 8; }
        int c = k < s->have ? k : s->have;
        v = v << c | (s->acc >> (s->have - c) & ((1u << c) - 1)); s->have -= c; k -= c;
    }
    return v;
}
typedef struct { int32_t limit[22], base[22]; uint16_t sym[258]; int lo, hi; } codes;
static void make(codes *t, const uint8_t *len, int n) {
    int cnt[22] = { 0 }, k = 0; int32_t code = 0;
    t->lo = 21; t->hi = 0;
    for (int i = 0; i < n; i++) { cnt[len[i]]++; if (len[i] < t->lo) t->lo = len[i]; if (len[i] > t->hi) t->hi = len[i]; }
    for (int l = 1; l <= 20; l++) for (int i = 0; i < n; i++) if (len[i] == l) t->sym[k++] = (uint16_t)i;
    k = 0;
    for (int l = 1; l <= 20; l++) { t->base[l] = k - code; code += cnt[l]; k += cnt[l]; t->limit[l] = code; code <<= 1; }
}
static int next(src *s, const codes *t, int total) {
    int32_t v = (int32_t)take(s, t->lo);
    for (int l = t->lo; l <= t->hi; l++) {
        if (v < t->limit[l]) { int k = v + t->base[l]; return k >= 0 && k < total ? t->sym[k] : -1; }
        v = v << 1 | (int32_t)take(s, 1);
    }
    return -1;
}
static uint32_t crc_tab[256];

int bunzip(const uint8_t *in, size_t n, uint8_t *out, size_t cap, size_t *len) {
    src s = { in, n, 0, 0, 0, 0 };
    size_t o = 0;
    int r = -1;
    uint32_t *tt = malloc(900000 * 4);
    if (!crc_tab[255]) for (uint32_t i = 0; i < 256; i++) { uint32_t c = i << 24; for (int k = 0; k < 8; k++) c = c & 0x80000000u ? c << 1 ^ 0x04C11DB7u : c << 1; crc_tab[i] = c; }
    while (tt) {
        if (take(&s, 24) != 0x425A68) break;                                       // "BZh"
        int level = (int)take(&s, 8) - '0';
        if (level < 1 || level > 9) break;
        int ended = 0;
        while (!ended) {
            uint32_t a = take(&s, 24), b = take(&s, 24), want = take(&s, 32);
            if (s.bad) goto done;
            if (a == 0x177245 && b == 0x385090) { ended = 1; break; }
            if (a != 0x314159 || b != 0x265359 || take(&s, 1)) goto done;
            uint32_t orig = take(&s, 24), used16 = take(&s, 16);
            uint8_t mtf[256]; int ns = 0;
            for (int i = 0; i < 16; i++) if (used16 & 0x8000u >> i) { uint32_t u = take(&s, 16); for (int k = 0; k < 16; k++) if (u & 0x8000u >> k) mtf[ns++] = (uint8_t)(i * 16 + k); }
            int ng = (int)take(&s, 3), nsel = (int)take(&s, 15), total = ns + 2;
            if (!ns || ng < 2 || ng > 6 || !nsel) goto done;
            static __thread uint8_t sel[32768];
            uint8_t order[6] = { 0, 1, 2, 3, 4, 5 };
            for (int i = 0; i < nsel; i++) { int j = 0; while (take(&s, 1)) if (++j >= ng) goto done; uint8_t v = order[j]; memmove(order + 1, order, (size_t)j); order[0] = v; sel[i] = v; }
            codes t[6];
            for (int g = 0; g < ng; g++) {
                uint8_t l[258]; int v = (int)take(&s, 5);
                for (int i = 0; i < total; i++) { for (;;) { if (v < 1 || v > 20) goto done; if (!take(&s, 1)) break; v += take(&s, 1) ? -1 : 1; } l[i] = (uint8_t)v; }
                make(&t[g], l, total);
            }
            uint32_t cnt[257] = { 0 }, nb = 0, max = (uint32_t)level * 100000, run = 0, bit = 1;
            for (int g = 0, k = 0;; k--) {
                if (!k) { if (g == nsel) goto done; k = 50; g++; }
                int c = next(&s, &t[sel[g - 1]], total);
                if (c < 0 || s.bad) goto done;
                if (c < 2) { if (bit > max) goto done; run += bit << c; bit <<= 1; continue; }
                if (run) { if (run > max - nb) goto done; uint8_t v = mtf[0]; cnt[v + 1] += run; while (run--) tt[nb++] = v; run = 0; }
                bit = 1;
                if (c == total - 1) break;
                if (nb == max) goto done;
                uint8_t v = mtf[c - 1]; memmove(mtf + 1, mtf, (size_t)c - 1); mtf[0] = v; cnt[v + 1]++; tt[nb++] = v;
            }
            if (orig >= nb) goto done;
            for (int i = 0; i < 256; i++) cnt[i + 1] += cnt[i];
            for (uint32_t i = 0; i < nb; i++) tt[cnt[tt[i] & 255]++] |= i << 8;
            uint32_t p = tt[orig] >> 8, crc = 0xFFFFFFFFu; int same = 0, prev = -1;
            for (uint32_t i = 0; i < nb; i++) {
                p = tt[p]; int c = (int)(p & 255); p >>= 8;
                uint32_t k = 1;
                if (same == 4) { k = (uint32_t)c; c = prev; same = 0; }
                else { same = c == prev ? same + 1 : 1; prev = c; }
                if (k > cap - o) goto done;
                while (k--) { out[o++] = (uint8_t)c; crc = crc << 8 ^ crc_tab[crc >> 24 ^ (uint32_t)c]; }
                if (!same) prev = -1;
            }
            if (~crc != want) goto done;
        }
        s.have = 0;                                                                // the next stream starts at a byte
        if (n - s.i < 14) { *len = o; r = 0; break; }
    }
done:
    free(tt);
    return r;
}
