#!/usr/bin/env python3
"""What the emulator needs to hand a received SMA frame to a JL701N firmware it cannot boot.

    python3 firmware/tools/port/rx_profile.py APP.bin [-o profile.txt]

Found by shape in the disassembly [L], independently of port.py (its answers can be checked against these):

  copies       the start-up copy loops (RAM, flash source, length)
  rx_func      the frame handler as a function (frame, len): 2024 firmwares (Thunder, Quantum, Element)
  rx_inline    or the same code inlined in the receive loop: 2022-23 firmwares. Entry is just after the call
               that fetched the frame; the GUI struct is in a register and the length on the stack.
  gui, frame, link, resp
               the GUI struct, and the offsets in it of the frame pointer (fw_rx_frame), of the "phone
               link up" flag and of the reply being built ({buffer, capacity, bit position u64})
  io_read      the .data slot (file offset) of the 07xx read handler: the only function that compares the
               key with 1798 (0706) and is pointed to from .data; io_write is the next slot

The tool only reads files.
"""
import argparse, bisect, os, re, struct, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import port  # noqa: E402


def profile(raw):
    im = port.Image(raw)
    ins = [(a, n, re.sub(r'\s*#$', '', t)) for a, n, t in im.ins]
    T = [t for a, n, t in ins]
    out = {'copies': im.copies}
    for i in range(len(ins) - 7):
        m = re.fullmatch(r'(r\d+) = (r\d+) \+ 1', T[i])
        if not m:
            continue
        y, x = m.groups()
        w = ' | '.join(T[i + 1:i + 7])
        if not all(f'b[{y}+{k}] (u)' in w for k in (0, 5, 6)):
            continue
        rest = T[i:i + 60]
        resp = None
        for q, t in enumerate(rest):
            mm = re.fullmatch(r'r0 = (r\d+) \+ (\d+)', t)
            if mm and any('d[r0+8] = r3_r2' in z for z in rest[q:q + 8]):
                resp = mm.groups()
                break
        if not resp:
            continue
        g = resp[0]
        f = next(k for k in range(i, max(i - 400, 0), -1) if T[k].startswith('[--sp] = {rets'))
        link = next((int(mm.group(1)) for t in rest if (mm := re.fullmatch(rf'r1 = \[{g}\+(\d+)\]', t))), None)
        gui = next((int(mm.group(1)) for k in range(i + 30, f - 1, -1) if (mm := re.fullmatch(rf'{g} = (\d+)', T[k]))), None)
        load = next((k for k in range(i - 1, f, -1) if re.fullmatch(rf'{x} = \[{g}\+\d+\]', T[k])), None)
        if 'rx' in out:
            sys.exit('more than one frame handler shape: check by hand')
        out.update(gui=gui, link=link, resp=int(resp[1]))
        if load is None:
            out['rx'] = ('rx_func', ins[f][0])
        else:
            frame = int(re.fullmatch(rf'{x} = \[{g}\+(\d+)\]', T[load]).group(1))
            e = load
            while not T[e - 1].startswith('call '):
                e -= 1
            lens = [re.fullmatch(r'(r\d+) = \[sp\+(\d+)\]', T[q]).groups() for q in range(e, load)
                    if re.fullmatch(r'r\d+ = \[sp\+\d+\]', T[q])]
            if len(lens) != 1:
                sys.exit(f'inlined handler at {ins[i][0]:#x}: {len(lens)} stack loads before the frame')
            out['rx'] = ('rx_inline', ins[e][0], g, int(lens[0][1]))
            out['frame'] = frame
    # io_read: the function testing key 1798, and its only .data pointer
    slots = []
    for a, n, t in ins:
        if re.fullmatch(r'if \(r0 != 1798\) goto \d+', t):
            fn = im.starts[bisect.bisect_right(im.starts, a) - 1]
            d, s, n = im.copies[0]
            slots += [(o, fn) for o in range(s - port.BASE, s - port.BASE + n, 4)
                      if struct.unpack_from('<I', raw, o)[0] == fn]
    if len(slots) == 1:
        o, fn = slots[0]
        out['io_read'] = (o, fn)
        out['io_write'] = (o + 4, struct.unpack_from('<I', raw, o + 4)[0])
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('app'); ap.add_argument('-o', '--out')
    a = ap.parse_args()
    p = profile(open(a.app, 'rb').read())
    if 'rx' not in p:
        sys.exit('frame handler not found')
    lines = [f'# made by firmware/tools/port/rx_profile.py from {os.path.basename(a.app)} [L]']
    lines += [f'copy      {d:#x} {s:#x} {n:#x}' for d, s, n in p['copies']]
    rx = p['rx']
    lines.append(f'rx_func   {rx[1]:#010x}' if rx[0] == 'rx_func' else f'rx_inline {rx[1]:#010x} {rx[2]} sp+{rx[3]}')
    lines.append(f'gui       {p["gui"]:#x}')
    if 'frame' in p:
        lines.append(f'frame     {p["frame"]}')
    lines += [f'link      {p["link"]}', f'resp      {p["resp"]}']
    for k in ('io_read', 'io_write'):
        if k in p:
            lines.append(f'{k:9} {p[k][0]:#010x} {p[k][1]:#x}')
    text = '\n'.join(lines) + '\n'
    if a.out:
        open(a.out, 'w').write(text)
    print(text, end='')


if __name__ == '__main__':
    main()
