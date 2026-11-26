#include "fw_test.h"
#include <cstdio>
#include <cstdlib>
#include <string>
#include <unordered_map>
#include <vector>
namespace fw {
typedef void (*Run)(const u32 *, u32 *);
struct Fn { Run run; u32 addr; u32 nargs; u32 rets; u32 varargs; const u32 *dict; u32 ndict; };
extern const Fn table[];
extern const u32 ntable;
static u32 seed, nlog, logh;
u32 g_calls;
static std::unordered_map<u32, u8> mem;
static std::vector<u8> flash, ram;
static long budget;
static jmp_buf out;
u32 mix(u32 a, u32 b) {
    u32 h = a ^ b * 0x9E3779B1u;
    h ^= h >> 15; h *= 0x85EBCA77u; h ^= h >> 13; h *= 0xC2B2AE3Du;
    return h ^ h >> 16;
}
static const u32 *g_d;
static u32 g_nd;
static u32 made_up(u32 s, u32 k) {
    u32 h = mix(s, k);
    if (s & 4 && h & 0x30 && g_nd) return g_d[(h >> 8) % g_nd] + ((h & 1) & (h >> 1));
    switch (s & 3) {
    case 0: return h % 3 == 0 ? 0 : h >> 8 & 7;
    case 1: return h >> 8 & 63;
    case 2: return h;
    }
    switch (h >> 30) {
    case 0: return 0;
    case 1: return h & 0xFF;
    case 2: return 0x100000 + (h & 0x3FFFC);
    }
    return h * 0x2545F491u;
}
void lim() { if (--budget < 0) ::longjmp(out, 1); }
void done() { ::longjmp(out, 2); }
static u8 byte(u32 a) {
    auto i = mem.find(a);
    if (i != mem.end()) return i->second;
    if (a - 0x6000000u < flash.size()) return flash[a - 0x6000000u];
    if (a - 0x1710E0u < ram.size()) return ram[a - 0x1710E0u];
    return (u8)(made_up(seed, a & ~3u) >> (8 * (a & 3)));
}
u32 ld(u32 a, int n) { u32 v = 0; for (int i = 0; i < n; i++) v |= (u32)byte(a + i) << (8 * i); return v; }
void st(u32 a, int n, u32 v) { lim(); for (int i = 0; i < n; i++) mem[a + i] = (u8)(v >> (8 * i)); }
static int g_dump;
static void put(u32 v) { if (g_dump) ::fprintf(stderr, "%u log %x\n", seed, v); logh = mix(logh, v); nlog++; }
u32 stub(u32 t, std::initializer_list<u32> args) { lim(); put(t); for (u32 v : args) put(v); g_calls++; return 0; }
u32 retv(u32 r) { return made_up(seed, 0x80000000u | g_calls * 16 + r); }
static std::vector<u8> slurp(const char *n) {
    std::vector<u8> v; FILE *f = ::fopen(n, "rb"); int c; while ((c = ::fgetc(f)) != EOF) v.push_back((u8)c); ::fclose(f); return v;
}
int run(int argc, char **argv) {
    flash = slurp("flash.bin"); ram = slurp("ram.bin");
    static std::vector<u32> ok, bad, why;
    ok.resize(ntable); bad.resize(ntable); why.resize(ntable);
    static FILE *f; f = ::fopen("cases.txt", "r");
    static u32 idx, en, el, em, er;
    g_dump = argc > 2;
    u32 only = argc > 1 ? ::strtoul(argv[1], 0, 16) : 0;
    while (::fscanf(f, "%u %u %u %u %u %u", &idx, &seed, &en, &el, &em, &er) == 6) {
        const Fn &t = table[idx];
        static u32 a[4096], r[64]; memset(r, 0, sizeof r);
        for (u32 i = 0; i < t.nargs; i++) if (::fscanf(f, "%u", a + i) != 1) return 1;
        if (only && t.addr != only) continue;
        g_d = t.dict; g_nd = t.ndict;
        mem.clear(); nlog = 0; logh = 7; g_calls = 0; budget = 400000;
        u32 w = 0;
        volatile bool stopped = false;
        int how = setjmp(out);
        if (how == 2) stopped = true;
        if (how == 0) t.run(a, r);
        if (how == 1) w = 1;
        else {
            u32 hi = t.varargs ? 0x120000u : 0x120100u, mh = 0, rh = 3;
            for (auto &m : mem) if (!(m.first >= 0x110000u && m.first < hi)) mh += mix(m.first, m.second);
            for (u32 i = 0; i < 16; i++) if (t.rets >> i & 1 && !stopped) rh = mix(rh, r[i]);
            if (nlog != en || logh != el) w |= 2;
            if (mh != em) w |= 4;
            if (rh != er) w |= 8;
        }
        if (only && argc > 2) {
            for (auto &m : mem) if (!(m.first >= 0x110000u && m.first < 0x120000u)) ::fprintf(stderr, "%u %x %x\n", seed, m.first, m.second);
            ::fprintf(stderr, "%u r %x %x\n", seed, r[0], r[1]);
        }
        if (w) { bad[idx]++; why[idx] |= w; if (only) ::printf("seed %u why %u log %u/%u\n", seed, w, nlog, en); } else ok[idx]++;
    }
    u32 good = 0, wrong = 0, none = 0;
    FILE *o = ::fopen("result.tsv", "w");
    for (u32 i = 0; i < ntable; i++) {
        if (!ok[i] && !bad[i]) none++; else if (bad[i]) wrong++; else good++;
        ::fprintf(o, "%x\t%u\t%u\t%u\n", table[i].addr, ok[i], bad[i], why[i]);
    }
    ::fclose(o);
    ::printf("%u functions agree on every run, %u differ, %u had no run\n", good, wrong, none);
    fflush(stdout);
    _Exit(0);
}
}
