#!/usr/bin/env python3
"""Prepare other models' firmwares for the emulator test crates/jlufw-emu/tests/port_models.rs.

    python3 firmware/tools/port/emu_models.py OEM.ufw... [--out firmware/siblings/port]

For each .ufw (other JL701N models; Bring Your Own Firmware, nothing here is committed):
  <out>/<name>/firmware.ufw   the .ufw
  <out>/<name>/target.txt     port.py's draft from the Thunder's target and emu_thunder_v006.txt
  <out>/<name>/profile.txt    rx_profile.py: how to hand it a frame, found independently [L]

The test builds mem-read with target.txt as port.py proposed it. Where port.py left an entry the mod needs
as TODO, the test takes it from profile.txt and says so: that run then tests the rest of the port, not
port.py's answer for that entry.
"""
from concurrent.futures import ThreadPoolExecutor
import argparse, os, shutil, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
FW = os.path.normpath(os.path.join(HERE, '../..'))
THUNDER = os.path.join(FW, '1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw')
JLUFW = os.path.join(FW, 'customizer/target/release/jlufw')


def unpack(ufw, d):
    subprocess.run([JLUFW, 'unpack', ufw, d], check=True, capture_output=True)
    return os.path.join(d, 'app', 'app.bin')


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('ufw', nargs='+'); ap.add_argument('--out', default=os.path.join(FW, 'siblings/port'))
    a = ap.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        ref_app = unpack(THUNDER, os.path.join(tmp, 'thunder'))
        ref = os.path.join(tmp, 'ref.txt')
        with open(ref, 'w') as f:
            for p in (os.path.join(FW, 'mods/targets/thunder_v006.txt'), os.path.join(HERE, 'emu_thunder_v006.txt')):
                f.write(open(p).read() + '\n')
        def one(ufw):
            name = os.path.basename(ufw)[:-4]
            d = os.path.join(a.out, name)
            os.makedirs(d, exist_ok=True)
            app = unpack(ufw, os.path.join(tmp, name))
            r = subprocess.run([sys.executable, os.path.join(HERE, 'rx_profile.py'), app, '-o', os.path.join(d, 'profile.txt')],
                               capture_output=True, text=True)
            if r.returncode:
                shutil.rmtree(d); return f'{name}: {r.stderr.strip()}'
            r = subprocess.run([sys.executable, os.path.join(HERE, 'port.py'), ref_app, ref, app, '-o', os.path.join(d, 'target.txt')],
                               capture_output=True, text=True)
            if r.returncode:
                shutil.rmtree(d); return f'{name}: {r.stdout.strip().splitlines()[-1]}'
            shutil.copy(ufw, os.path.join(d, 'firmware.ufw'))
            return f'{name}: ready'
        with ThreadPoolExecutor(os.cpu_count()) as ex:
            for line in ex.map(one, a.ufw):
                print(line)


if __name__ == '__main__':
    main()
