// LZFSE and LZVN, as Apple's disk images (ULFO) and compressed files (decmpfs types 7, 8, 11, 12) hold them. After Apple's
// published reference (github.com/lzfse/lzfse, BSD), decoding only, the whole output in one buffer.
#include "decode.h"
#include <string.h>

static uint32_t r32(const uint8_t *p) { uint32_t v; memcpy(&v, p, 4); return v; }
static uint64_t r64(const uint8_t *p) { uint64_t v; memcpy(&v, p, 8); return v; }

// One match, byte by byte: it may overlap itself
static int copy_match(uint8_t *out, size_t *o, size_t cap, size_t m, size_t d) {
    if (!d || d > *o || m > cap - *o) return -1;
    for (uint8_t *q = out + *o, *e = q + m; q < e; q++) *q = q[-(ptrdiff_t)d];
    *o += m;
    return 0;
}

int lzvn_decode(const uint8_t *in, size_t n, uint8_t *out, size_t cap, size_t *len) {
    size_t i = 0, o = *len, d = 0;
    while (i < n) {
        uint8_t c = in[i];
        size_t l = 0, m = 0;
        if (c == 0x06) { *len = o; return 0; }                                     // the end
        if (c == 0x0E || c == 0x16) { i++; continue; }                             // nothing
        if ((c & 0xF0) == 0x70 || (c & 0xF0) == 0xD0) return -1;
        if (c >= 0xE0) {
            if (c == 0xE0) { if (i + 2 > n) return -1; l = in[i + 1] + 16u; i += 2; }
            else if (c < 0xF0) { l = c & 15; i++; }
            else if (c == 0xF0) { if (i + 2 > n) return -1; m = in[i + 1] + 16u; i += 2; }
            else { m = c & 15; i++; }
        } else if ((c & 0xE0) == 0xA0) {
            if (i + 3 > n) return -1;
            uint32_t w = in[i + 1] | (uint32_t)in[i + 2] << 8;
            l = c >> 3 & 3; m = ((c & 7u) << 2 | (w & 3)) + 3; d = w >> 2; i += 3;
        } else {
            l = c >> 6; m = (c >> 3 & 7u) + 3;
            if ((c & 7) == 7) { if (i + 3 > n) return -1; d = in[i + 1] | (size_t)in[i + 2] << 8; i += 3; }
            else if ((c & 7) == 6) { if (c < 0x40) return -1; i++; }
            else { if (i + 2 > n) return -1; d = (size_t)(c & 7) << 8 | in[i + 1]; i += 2; }
        }
        if (l > n - i || l > cap - o) return -1;
        memcpy(out + o, in + i, l); i += l; o += l;
        if (m && copy_match(out, &o, cap, m, d)) return -1;
    }
    return -1;
}

// ---- the entropy coder: tables of states, bits read from the end backwards ----
typedef struct { uint8_t k, value_bits; int16_t delta; int32_t base; } state;      // k: all bits of a step; base: the symbol, or the value's lowest
typedef struct { uint64_t acc; int bits; const uint8_t *p, *start; } bitsrc;

static int table(state *t, int states, const uint16_t *f, int symbols, const uint8_t *extra, const int32_t *base) {
    int lead = __builtin_clz((unsigned)states), sum = 0;
    for (int s = 0; s < symbols; s++) {
        int c = f[s];
        if (!c) continue;
        if ((sum += c) > states) return -1;
        int k = __builtin_clz((unsigned)c) - lead, j0 = ((2 * states) >> k) - c, x = extra ? extra[s] : 0;
        for (int j = 0; j < c; j++, t++) {
            int kk = j < j0 ? k : k - 1;
            t->k = (uint8_t)(kk + x); t->value_bits = (uint8_t)x; t->base = base ? base[s] : s;
            t->delta = (int16_t)(j < j0 ? ((c + j) << k) - states : (j - j0) << (k - 1));
        }
    }
    return sum == states ? 0 : 1;                                                  // 1: not all states have a meaning (empty tables)
}
static int bits_start(bitsrc *b, int n, const uint8_t *end, const uint8_t *start) {   // n: -7..0
    b->start = start;
    if (n) { if (end - start < 8) return -1; b->p = end - 8; b->acc = r64(b->p); b->bits = n + 64; }
    else { if (end - start < 7) return -1; b->p = end - 7; b->acc = 0; memcpy(&b->acc, b->p, 7); b->bits = 56; }
    return b->bits < 56 || b->bits > 63 || b->acc >> b->bits ? -1 : 0;
}
static int bits_fill(bitsrc *b) {
    int n = (63 - b->bits) & -8;
    if (!n) return 0;
    if (b->p - b->start < n >> 3) return -1;
    b->p -= n >> 3;
    uint64_t v = 0;
    memcpy(&v, b->p, (size_t)n >> 3);
    b->acc = b->acc << n | v; b->bits += n;
    return 0;
}
static uint64_t bits_take(bitsrc *b, int n) {
    b->bits -= n;
    uint64_t v = b->acc >> b->bits;
    b->acc &= (1ull << b->bits) - 1;
    return v;
}
static int32_t step(const state *t, uint32_t *s, bitsrc *b) {
    const state *e = &t[*s];
    uint32_t v = (uint32_t)bits_take(b, e->k);
    *s = (uint32_t)(e->delta + (int32_t)(v >> e->value_bits));
    return e->base + (int32_t)(v & ((1u << e->value_bits) - 1));
}

static int block(const uint8_t *in, size_t n, uint8_t *out, size_t *o, size_t cap, size_t *used) {
    static const uint8_t len_of[32] = { 2,3,2,5,2,3,2,8,2,3,2,5,2,3,2,14,2,3,2,5,2,3,2,8,2,3,2,5,2,3,2,14 };
    static const int8_t val_of[32] = { 0,2,1,4,0,3,1,-1,0,2,1,5,0,3,1,-1,0,2,1,6,0,3,1,-1,0,2,1,7,0,3,1,-1 };
    static const uint8_t lx[20] = { 0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,2,3,5,8 }, mx[20] = { 0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,3,5,8,11 };
    if (n < 32) return -1;
    uint32_t raw = r32(in + 4);
    uint64_t a = r64(in + 8), b = r64(in + 16), c = r64(in + 24);
#define F(v, at, w) ((uint32_t)((v) >> (at) & ((1ull << (w)) - 1)))
    uint32_t nlit = F(a, 0, 20), lit_bytes = F(a, 20, 20), nmatch = F(a, 40, 20), lmd_bytes = F(b, 40, 20), head = F(c, 0, 32);
    uint32_t ls[4] = { F(b, 0, 10), F(b, 10, 10), F(b, 20, 10), F(b, 30, 10) }, st[3] = { F(c, 32, 10), F(c, 42, 10), F(c, 52, 10) };
    if (head < 32 || head > n || (uint64_t)lit_bytes + lmd_bytes > n - head || raw > cap - *o || nlit > 40000 || nlit & 3 || nmatch > 10000 ||
        ls[0] > 1023 || st[0] > 63 || st[1] > 63 || st[2] > 255) return -1;
    uint16_t f[20 + 20 + 64 + 256] = { 0 };
    if (head > 32) {
        const uint8_t *p = in + 32, *e = in + head;
        uint32_t acc = 0; int have = 0;
        for (int i = 0; i < 360; i++) {
            while (p < e && have <= 24) { acc |= (uint32_t)*p++ << have; have += 8; }
            int k = len_of[acc & 31];
            if (k > have) return -1;
            f[i] = (uint16_t)(k == 8 ? 8 + (acc >> 4 & 15) : k == 14 ? 24 + (acc >> 4 & 0x3FF) : val_of[acc & 31]);
            acc >>= k; have -= k;
        }
        if (have >= 8 || p != e) return -1;
    }
    uint8_t dx[64]; int32_t lb[20], mb[20], db[64];
    for (int i = 0; i < 64; i++) { dx[i] = (uint8_t)(i / 4); db[i] = i ? db[i - 1] + (1 << dx[i - 1]) : 0; }
    for (int i = 0; i < 20; i++) { lb[i] = i ? lb[i - 1] + (1 << lx[i - 1]) : 0; mb[i] = i ? mb[i - 1] + (1 << mx[i - 1]) : 0; }
    state tl[64] = { 0 }, tm[64] = { 0 }, td[256] = { 0 }, tt[1024] = { 0 };
    if (table(tl, 64, f, 20, lx, lb) < 0 || table(tm, 64, f + 20, 20, mx, mb) < 0 || table(td, 256, f + 40, 64, dx, db) < 0 || table(tt, 1024, f + 104, 256, NULL, NULL) < 0) return -1;
    uint8_t lit[40000 + 4];
    bitsrc s;
    const uint8_t *p = in + head;
    if (nlit) {
        if (bits_start(&s, (int)F(a, 60, 3) - 7, p + lit_bytes, in)) return -1;
        for (uint32_t i = 0; i < nlit; i += 4) {
            if (bits_fill(&s)) return -1;
            for (int k = 0; k < 4; k++) lit[i + (uint32_t)k] = (uint8_t)step(tt, &ls[k], &s);
        }
    }
    p += lit_bytes;
    size_t end = *o + raw, at = 0, d = 0;
    if (nmatch && bits_start(&s, (int)F(b, 60, 3) - 7, p + lmd_bytes, in)) return -1;
    for (uint32_t i = 0; i < nmatch; i++) {
        if (bits_fill(&s)) return -1;
        size_t l = (size_t)step(tl, &st[0], &s), m = (size_t)step(tm, &st[1], &s), nd = (size_t)step(td, &st[2], &s);
        if (nd) d = nd;
        if (l > nlit - at || l > end - *o) return -1;
        memcpy(out + *o, lit + at, l); *o += l; at += l;
        if (m && copy_match(out, o, end, m, d)) return -1;
    }
    *used = head + (size_t)lit_bytes + lmd_bytes;
    return *o == end ? 0 : -1;
}

int lzfse_decode(const uint8_t *in, size_t n, uint8_t *out, size_t cap, size_t *len) {
    size_t i = 0, o = 0, used;
    while (n - i >= 4) {
        const uint8_t *p = in + i;
        size_t left = n - i;
        if (!memcmp(p, "bvx$", 4)) { *len = o; return 0; }
        if (left < 12) return -1;
        uint32_t raw = r32(p + 4);
        if (!memcmp(p, "bvx-", 4)) {
            if (raw > left - 8 || raw > cap - o) return -1;
            memcpy(out + o, p + 8, raw); o += raw; i += 8 + (size_t)raw;
        } else if (!memcmp(p, "bvxn", 4)) {
            uint32_t packed = r32(p + 8);
            size_t was = o;
            if (packed > left - 12 || raw > cap - o || lzvn_decode(p + 12, packed, out, o + raw, &o) || o - was != raw) return -1;
            i += 12 + (size_t)packed;
        } else if (!memcmp(p, "bvx2", 4)) {
            if (block(p, left, out, &o, cap, &used)) return -1;
            i += used;
        } else return -1;
    }
    return -1;
}
