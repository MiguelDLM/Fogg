#!/usr/bin/env python3
"""Draft a target file for another JL701N firmware from a known one (firmware/docs/10-other-models.md).

    python3 firmware/tools/port/port.py REF_APP.bin REF_TARGET.txt NEW_APP.bin -o draft.txt [--names more.txt]

REF_APP / NEW_APP are decrypted app.bin files (`jlufw unpack <ufw> <dir>` -> <dir>/app/app.bin).
REF_TARGET is a target file (`sym` / `slot` / `icon` / `title` lines) whose addresses are right for REF_APP.
Every entry is searched for in NEW_APP and written to the draft with how it was found:

  sym   functions in flash   - the same function, found by its body (addresses ignored) or through the
                               call graph of functions already found, or between found neighbours
  sym   RAM addresses        - the operand of the same instruction in functions found in both (votes)
  sym   RAM code             - the same bytes in the block of code the start-up copies to RAM
  sym   fw_digits_*          - the run of 10 image descriptors of that size
  slot  .data pointers       - the code that reads the slot, translated from RAM to file offset; checked
                               against what the slot holds and the pattern of its 52-byte window

Nothing here is proof: every line is a hint to confirm in the disassembly and in the emulator. Lines it
cannot find are written as `# TODO`. The tool only reads files; it never writes firmware.
"""
import argparse, bisect, hashlib, os, re, struct, subprocess, sys, tempfile
from collections import Counter, defaultdict
from difflib import SequenceMatcher

BASE = 0x6000120
LINE = re.compile(r'\s*([0-9a-f]+):\s+((?:[0-9a-f]{2} )+)\s*\t(.*)')
NUM = re.compile(r'-?\d+')
HERE = os.path.dirname(os.path.abspath(__file__))
TOOLCHAIN = os.path.join(HERE, '../../sdk-build/toolchain')


# ---------------------------------------------------------------------------------------- disassembly

def objdump():
    for root, dirs, files in os.walk(TOOLCHAIN):
        if root.endswith('pi32v2/bin') and 'objdump' in files:
            return os.path.join(root, 'objdump')
    sys.exit('pi32v2 objdump not found: run firmware/sdk-build/setup-toolchain.sh')


def elf(code, base):
    """A minimal ELF around raw code so that objdump disassembles it at `base`."""
    names = b"\0.text\0.shstrtab\0"
    pad = (len(code) + 3) // 4 * 4
    to = 0x40; no = to + pad; sh = no + 32
    e = bytearray(b"\x7fELF\x01\x01\x01\0\0\0\0\0\0\0\0\0")
    e += struct.pack('<HH', 2, 0xF1) + struct.pack('<5I', 1, base, 0, sh, 0) + struct.pack('<6H', 52, 32, 0, 40, 3, 2)
    e += bytes(to - len(e)); e += code; e += bytes(no - len(e)); e += names; e += bytes(sh + 40 - len(e))
    e += struct.pack('<10I', 1, 1, 6, base, to, len(code), 0, 0, 4, 0)
    e += struct.pack('<10I', 7, 3, 0, 0, no, len(names), 0, 0, 1, 0)
    return bytes(e)


def disassemble(raw):
    with tempfile.TemporaryDirectory() as d:
        p = os.path.join(d, 'app.elf')
        open(p, 'wb').write(elf(raw, BASE))
        out = subprocess.run([objdump(), '-d', p], capture_output=True, text=True).stdout
    ins = []
    for l in out.splitlines():
        m = LINE.match(l)
        if m:
            ins.append((int(m.group(1), 16), len(m.group(2).split()), m.group(3).strip()))
    return ins


class Image:
    """One app.bin: its functions with bodies normalised (addresses hidden), calls and 32-bit operands."""

    def __init__(self, raw):
        self.raw = raw
        self.ins = disassemble(raw)
        self.copies = self._copies()
        end = BASE + len(raw)
        calls = {}
        for a, n, t in self.ins:
            if t.startswith('call '):
                try:
                    off = int(t.split()[1])
                except ValueError:
                    continue
                calls[a] = a + n + off if n == 4 else off
        addrs = {a for a, n, t in self.ins}
        st = {t for t in calls.values() if BASE <= t < end}
        st |= {a for a, n, t in self.ins if (t.startswith('[--sp] = {rets') or t == '[--sp] = rets')}
        for o in range(0, len(raw) - 3, 4):
            v = struct.unpack_from('<I', raw, o)[0]
            if BASE <= v < end and v in addrs:
                st.add(v)
        self.starts = sorted(st)
        idx = {a: i for i, (a, n, t) in enumerate(self.ins)}
        self.funcs = {}
        for k, s in enumerate(self.starts):
            e = min(self.starts[k + 1] if k + 1 < len(self.starts) else s + 4096, s + 16384)
            i = idx.get(s)
            if i is None:
                continue
            body, cl, imms = [], [], []
            while i < len(self.ins) and self.ins[i][0] < e:
                a, n, t = self.ins[i]
                if t.startswith('call '):
                    body.append('call'); cl.append(calls.get(a))
                elif 'goto' in t:
                    nums = NUM.findall(t.split('goto')[-1])
                    inside = bool(nums) and s <= a + n + int(nums[-1]) < e
                    body.append(t if inside else re.sub(r'goto.*', 'goto #', t))
                elif n == 6:
                    body.append(NUM.sub('#', t)); imms.append((len(body) - 1, [int(x) for x in NUM.findall(t)]))
                else:
                    body.append(t)
                i += 1
            self.funcs[s] = dict(body=body, calls=cl, imms=imms,
                                 h=hashlib.sha1('\n'.join(body).encode()).hexdigest())

    def _copies(self):
        """The start-up copy loops: (RAM destination, flash source, length) of .data and of RAM code."""
        vals = [(t.split(' = ')[0], int(t.split(' = ')[1])) for a, n, t in self.ins[:60]
                if n == 6 and re.fullmatch(r'r\d+ = \d+', t)]
        out = []
        for k in range(len(vals) - 2):
            (_, a), (rb, b), (_, c) = vals[k:k + 3]
            if 0x100000 <= a < 0x200000 and 0x6000000 <= b < 0x6400000 and c < 0x40000 and rb == 'r1':
                out.append((a, b, c))
        return out

    def ram2off(self, ram):
        for d, s, n in self.copies:
            if d <= ram < d + n:
                return s - BASE + ram - d

    def off2ram(self, off):
        for d, s, n in self.copies:
            if s <= off + BASE < s + n:
                return d + off + BASE - s


# ---------------------------------------------------------------------------------------- matching

def aligned(fa, fb):
    if fa['h'] == fb['h']:
        return [(i, i) for i in range(len(fa['body']))]
    sm = SequenceMatcher(None, fa['body'], fb['body'], autojunk=False)
    return [(i1 + k, j1 + k) for t, i1, i2, j1, j2 in sm.get_opcodes() if t == 'equal' for k in range(i2 - i1)]


def similarity(fa, fb):
    la, lb = len(fa['body']), len(fb['body'])
    if min(la, lb) == 0 or max(la, lb) > 2 * min(la, lb) + 8:
        return 0.0
    sm = SequenceMatcher(None, fa['body'], fb['body'], autojunk=False)
    return sm.ratio() if sm.quick_ratio() > 0.5 else 0.0


def match(A, B, log=print):
    FA, FB = A.funcs, B.funcs
    ha = Counter(f['h'] for f in FA.values()); hb = Counter(f['h'] for f in FB.values())
    byh = {f['h']: a for a, f in FB.items() if hb[f['h']] == 1}
    m = {a: byh[f['h']] for a, f in FA.items() if ha[f['h']] == 1 and f['h'] in byh and len(f['body']) >= 4}
    log(f'  identical bodies: {len(m)}')
    # The call graph of identical pairs.
    changed = True
    while changed:
        changed = False
        used = set(m.values())
        for a, b in list(m.items()):
            fa, fb = FA[a], FB[b]
            if fa['h'] != fb['h']:
                continue
            pairs = list(zip(fa['calls'], fb['calls'])) + [(x, y) for (_, va), (_, vb) in zip(fa['imms'], fb['imms']) for x, y in zip(va, vb)]
            for x, y in pairs:
                if x in FA and y in FB and x not in m and y not in used:
                    m[x] = y; used.add(y); changed = True
    log(f'  + call graph of identical functions: {len(m)}')
    # Similar bodies: equal stretches map their calls and code pointers.
    done = set()
    for _ in range(6):
        votes = Counter(); used = set(m.values())
        for a, b in list(m.items()):
            if (a, b) in done:
                continue
            done.add((a, b))
            fa, fb = FA[a], FB[b]
            if fa['h'] == fb['h'] or len(fa['body']) > 3000 or len(fb['body']) > 3000:
                continue
            ca = {p: k for k, p in enumerate(i for i, t in enumerate(fa['body']) if t == 'call')}
            cb = {p: k for k, p in enumerate(i for i, t in enumerate(fb['body']) if t == 'call')}
            ima, imb = dict(fa['imms']), dict(fb['imms'])
            for pa, pb in aligned(fa, fb):
                if pa in ca and pb in cb:
                    x, y = fa['calls'][ca[pa]], fb['calls'][cb[pb]]
                    if x in FA and y in FB and x not in m and y not in used:
                        votes[(x, y)] += 1
                if pa in ima and pb in imb:
                    for x, y in zip(ima[pa], imb[pb]):
                        if x in FA and y in FB and x not in m and y not in used:
                            votes[(x, y)] += 1
        best = {}
        for (x, y), n in votes.items():
            if x not in best or n > best[x][1]:
                best[x] = (y, n)
        taken = set(m.values()); new = 0
        for x, (y, n) in sorted(best.items(), key=lambda t: -t[1][1]):
            if y not in taken and (n >= 2 or similarity(FA[x], FB[y]) >= 0.6):
                m[x] = y; taken.add(y); new += 1
        if not new:
            break
    log(f'  + similar functions: {len(m)}')
    # Small wrappers: the only identical body that calls the counterparts of its callees.
    for _ in range(4):
        byh = defaultdict(list)
        for y, f in FB.items():
            byh[f['h']].append(y)
        taken = set(m.values()); new = 0
        for x, f in FA.items():
            if x in m or not any(c in m for c in f['calls']):
                continue
            cands = [y for y in byh.get(f['h'], []) if y not in taken
                     and all(c not in m or m[c] == d for c, d in zip(f['calls'], FB[y]['calls']))]
            if len(cands) == 1:
                m[x] = cands[0]; taken.add(cands[0]); new += 1
        if not new:
            break
    log(f'  + wrappers: {len(m)}')
    return m


def by_fingerprint(A, B, m, oem):
    """Counterpart of the reference function `oem` found by the company it keeps, not its body.

    The dispatch handlers (io_read/io_write/dial_draw) change body across the G6 generations, so a
    direct body match or a neighbour search can miss them. But they still call the same helpers and
    load the same RAM objects, and those are resolved first. So fingerprint `oem` by the B addresses
    of the callees already matched (`m`) and of the RAM immediates it loads (voted through `m`), and
    keep the one B function whose own callees and immediates cover that whole set. Returns the single
    match or None; deliberately silent on ambiguity, since a wrong handler would aim the hook wrong.
    """
    fa = A.funcs.get(oem)
    if not fa:
        return None
    want_calls = {m[c] for c in fa['calls'] if c in m}
    want_imms = set()
    for _, vs in fa['imms']:
        for v in vs:
            if 0x100000 <= v < 0x200000:               # a RAM object (e.g. fw_rx_frame)
                b, _ = verdict(witnesses(A, B, m, v))
                if b is not None:
                    want_imms.add(b)
    if len(want_calls) + len(want_imms) < 3:            # too weak to be unique
        return None
    cands = []
    for y, fb in B.funcs.items():
        if want_calls <= set(fb['calls']) and want_imms <= {x for _, vs in fb['imms'] for x in vs}:
            cands.append(y)
    return cands[0] if len(cands) == 1 else None


def between(A, B, m, x, min_sim=0.55):
    """Link order is kept: look for x between the counterparts of its nearest found neighbours."""
    keys = sorted(m)
    i = bisect.bisect_left(keys, x)
    lo = m[keys[i - 1]] if i > 0 else BASE
    hi = m[keys[i]] if i < len(keys) else BASE + len(B.raw)
    if hi <= lo or hi - lo > 0x4000:
        return None
    taken = set(m.values())
    scored = sorted(((similarity(A.funcs[x], B.funcs[y]), y) for y in B.funcs if lo < y < hi and y not in taken), reverse=True)
    if scored and scored[0][0] >= min_sim and (len(scored) == 1 or scored[0][0] - scored[1][0] >= 0.1):
        return scored[0]


def witnesses(A, B, m, val, near=64):
    """Votes for what the matched code of B loads where A's loads `val` (or a field of it)."""
    votes = Counter()
    for a, b in m.items():
        fa, fb = A.funcs[a], B.funcs[b]
        if not any(abs(val - x) <= near for _, v in fa['imms'] for x in v) and val not in fa['calls']:
            continue
        ima, imb = dict(fa['imms']), dict(fb['imms'])
        ca = {p: k for k, p in enumerate(i for i, t in enumerate(fa['body']) if t == 'call')}
        cb = {p: k for k, p in enumerate(i for i, t in enumerate(fb['body']) if t == 'call')}
        for pa, pb in aligned(fa, fb):
            if pa in ima and pb in imb:
                for x, y in zip(ima[pa], imb[pb]):
                    if abs(val - x) <= near and (0x100000 <= x < 0x200000):
                        votes[y + val - x] += 1
            if pa in ca and pb in cb and fa['calls'][ca[pa]] == val:
                votes[fb['calls'][cb[pb]]] += 1
    return votes


def verdict(v):
    if not v:
        return None, 'not found'
    (best, n), = v.most_common(1)
    tot = sum(v.values())
    if n >= 2 and n / tot >= 0.8:
        return best, f'ok: {n}/{tot} witnesses'
    if n / tot >= 0.6:
        return best, f'CHECK: {n}/{tot} witness(es)'
    return None, f'conflict: {dict(v.most_common(3))}'


# ---------------------------------------------------------------------------------------- the entries

def read_target(path):
    out = []
    for l in open(path):
        p = l.split('#')[0].split()
        if p and p[0] in ('sym', 'slot', 'icon', 'title'):
            out.append(p)
    return out


def port(A, B, entries, log=print):
    m = match(A, B, log)
    realA = [a for a, f in A.funcs.items() if f['body'] and f['body'][0].startswith('[--sp] = ')]
    log(f'  functions of the reference found: {sum(a in m for a in realA)}/{len(realA)}')
    ramA, ramB = A.copies[1], B.copies[1]
    res = []
    slot_ok = {}
    for p in entries:
        kind, name, addr = p[0], p[1], int(p[2], 16)
        val, how = None, 'not found'
        if kind == 'sym' and name.startswith('fw_digits'):
            o = addr - BASE
            w, h = struct.unpack_from('<HH', A.raw, o + 8)
            run = lambda raw, q: all(raw[q + 16 * i:q + 16 * i + 4] == b'\xff' * 4 and struct.unpack_from('<HH', raw, q + 16 * i + 8) == (w, h) for i in range(10))
            hits = [q for q in range(0, len(B.raw) - 160, 4) if B.raw[q:q + 4] == b'\xff' * 4 and run(B.raw, q) and not run(B.raw, q - 16)]
            if len(hits) == 1:
                val, how = hits[0] + BASE, f'ok: the only run of 10 {w}x{h} descriptors'
            else:
                how = f'{len(hits)} runs of {w}x{h} descriptors'
        elif kind == 'sym' and ramA[0] <= addr < ramA[0] + ramA[2]:
            ta = A.raw[ramA[1] - BASE:ramA[1] - BASE + ramA[2]]; tb = B.raw[ramB[1] - BASE:ramB[1] - BASE + ramB[2]]
            o = addr - ramA[0]
            for mb in SequenceMatcher(None, ta, tb, autojunk=False).get_matching_blocks():
                if mb.a <= o < mb.a + mb.size and mb.size >= 12:
                    val, how = ramB[0] + mb.b + o - mb.a, f'ok: same {mb.size} bytes of RAM code'
        elif kind == 'sym' and BASE <= addr < BASE + len(A.raw):
            if addr in m:
                val, how = m[addr], 'ok: function matched'
            elif addr in A.funcs:
                r = between(A, B, m, addr)
                if r:
                    val, how = r[1], f'CHECK: most similar between found neighbours ({r[0]:.2f})'
            else:
                val, how = verdict(witnesses(A, B, m, addr, near=0))
        elif kind == 'sym':
            val, how = verdict(witnesses(A, B, m, addr))
        elif kind == 'slot':
            oem = int(p[3], 16)
            ram = A.off2ram(addr)
            v, how = verdict(witnesses(A, B, m, ram)) if ram else (None, 'not in .data')
            if v is not None:
                off = B.ram2off(v)
                if off is None:
                    how = 'outside .data'
                else:
                    held = struct.unpack_from('<I', B.raw, off)[0]
                    if oem == 0 and held != 0 or oem and not (BASE <= held < BASE + len(B.raw)):
                        how = f'rejected: holds {held:#x}'
                    elif oem and oem in m and m[oem] != held:
                        how = f'rejected: holds {held:#x}, the matched function is {m[oem]:#x}'
                    else:
                        val = off
                        slot_ok[name] = (addr, off)
            target, why = (m[oem], 'matched function') if oem in m else (None, '')
            if val is None and oem and target is None and oem in A.funcs:
                r = between(A, B, m, oem)
                if r:
                    target, why = r[1], f'function most similar between found neighbours ({r[0]:.2f})'
            if val is None and oem and target is None:
                t = by_fingerprint(A, B, m, oem)
                if t is not None:
                    target, why = t, 'function by its matched callees and RAM loads'
            if val is None and target is not None:
                # The other way: where B keeps a pointer to that function.
                hits = [o for o in range(0, len(B.raw) - 3, 4) if struct.unpack_from('<I', B.raw, o)[0] == target]
                if len(hits) == 1:
                    val, how = hits[0], f'CHECK: the only pointer to the {why}'
                    slot_ok[name] = (addr, hits[0])
                else:
                    how += f'; {len(hits)} pointers to the {why} {target:#x}'
        else:
            how = 'by hand'
        res.append([p, val, how])
    # Empty slots of a window found next to them, and the 52-byte window pattern.
    for r in res:
        p, val, how = r
        if p[0] == 'slot' and val is None:
            addr = int(p[2], 16)
            near = [(abs(addr - a), o - a) for a, o in slot_ok.values() if abs(addr - a) <= 0x30]
            if near:
                d = min(near)[1]
                held = struct.unpack_from('<I', B.raw, addr + d)[0]
                oem = int(p[3], 16)
                if (oem == 0) == (held == 0):
                    r[1], r[2] = addr + d, 'CHECK: same window as a found slot'
    for r in res:
        p, val, how = r
        if p[0] == 'slot' and val is not None:
            a = int(p[2], 16)
            pa = [struct.unpack_from('<I', A.raw, a + k)[0] == 0 for k in range(-12, 16, 4)]
            pb = [struct.unpack_from('<I', B.raw, val + k)[0] == 0 for k in range(-12, 16, 4)]
            r[2] += '; window pattern ' + ('same' if pa == pb else 'DIFFERENT')
    return res


def string_pool(raw):
    """Where the UI strings and their 18-language pointer tables are (file offsets), for `strings`."""
    def utf16(o):
        if o < 0 or o >= len(raw) - 2 or o % 2:
            return False
        e = o
        while e < len(raw) - 1 and e - o < 600:
            u = raw[e] | raw[e + 1] << 8
            if u == 0:
                return e > o
            if u < 32 and u not in (9, 10, 13) or 0xD800 <= u <= 0xDFFF or u == 0xFFFF:
                return False
            e += 2
        return False
    tables, o = [], 0
    while o + 72 <= len(raw):
        if all(utf16(struct.unpack_from('<I', raw, o + 4 * i)[0] - BASE) for i in range(18)):
            tables.append(o); o += 72
        else:
            o += 4
    if not tables:
        return None
    ptr = [struct.unpack_from('<I', raw, t + 4 * i)[0] - BASE for t in tables for i in range(18)]
    lo = min(min(ptr), tables[0]) & ~0xFFF
    return lo, (max(ptr) + 0x1000) & ~0xFFF, lo, (tables[-1] + 72 + 0xFFF) & ~0xFFF, len(tables)


def crc16(d):
    c = 0
    for b in d:
        c ^= b << 8
        for _ in range(8):
            c = ((c << 1) ^ 0x1021) & 0xFFFF if c & 0x8000 else (c << 1) & 0xFFFF
    return c


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('ref_app'); ap.add_argument('ref_target'); ap.add_argument('new_app')
    ap.add_argument('-o', '--out', required=True)
    a = ap.parse_args()
    print('disassembling…')
    A = Image(open(a.ref_app, 'rb').read()); B = Image(open(a.new_app, 'rb').read())
    if len(A.copies) < 2 or len(B.copies) < 2:
        sys.exit('start-up copy loops not found: not a JL701N app.bin like the reference')
    print(f'reference .data {A.copies[0][0]:#x}, new .data {B.copies[0][0]:#x}')
    res = port(A, B, read_target(a.ref_target))
    # Slots keep the value the new firmware holds (what a mod's orig_ pointer must be).
    for r in res:
        if r[0][0] == 'slot' and r[1] is not None:
            r[0] = r[0][:3] + [f'{struct.unpack_from("<I", B.raw, r[1])[0]:#x}']
    found = sum(r[1] is not None for r in res if r[0][0] in ('sym', 'slot'))
    total = sum(r[0][0] in ('sym', 'slot') for r in res)
    write_slots(res, a.out, os.path.basename(a.ref_target), os.path.basename(a.new_app), len(B.raw), crc16(B.raw), string_pool(B.raw))
    print(f'{found}/{total} entries proposed (icons and titles are by hand) -> {a.out}')


def write_slots(res, out, ref_name, new_name, app_len, app_crc, pool=None):
    with open(out, 'w') as f:
        f.write(f'# DRAFT made by firmware/tools/port/port.py from {ref_name}\n')
        f.write(f'# for {new_name}. Hints, not facts: confirm every line ([L]) and test in the emulator ([E]).\n')
        f.write(f'app_len {app_len}\napp_crc {app_crc:#06x}\n')
        if pool:
            f.write(f'# {pool[4]} language tables\nstrings {pool[0]:#x} {pool[1]:#x} tables {pool[2]:#x} {pool[3]:#x}\n')
        f.write('\n')
        for p, val, how in res:
            kind, name = p[0], p[1]
            if val is None:
                f.write(f'# TODO {kind:5s} {name:20s} ({how})\n')
            elif kind == 'slot':
                f.write(f'{kind:5s} {name:20s} {val:#010x} {p[3]:>10s}  # {how}\n')
            else:
                f.write(f'{kind:5s} {name:20s} {val:#010x}  # {how}\n')


if __name__ == '__main__':
    main()
