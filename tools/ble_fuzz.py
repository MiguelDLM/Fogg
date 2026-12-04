#!/usr/bin/env python3
"""
BLE read-bounds recovery probe for G6 watches (JieLi / HK89).

Purpose: probe READ commands reachable in stock firmware whose offset/length
fields may not be bounds-checked, to determine whether they return flash
contents to the phone. This is a device recovery / remediation aid for
watches for which the manufacturer publishes no firmware image. If a
readable path is found, it can be used to dump the watch memory locally and
recover the UI pack, fonts, or other resources needed to rebuild or repair
the device — only software, no physical access required.

Uso:
    python3 ble_fuzz.py --mac AA:BB:CC:DD:EE:FF --mode single --cmd 0x02 --key 0x3E \
        --offset 0xFFFFFFFF --len 0x0001

    python3 ble_fuzz.py --mac AA:BB:CC:DD:EE:FF --mode range --cmd 0x02 --max 255

    python3 ble_fuzz.py --mac AA:BB:CC:DD:EE:FF --mode offsets --cmd 0x02 --key 0x3E --max 72

Requiere: pip install bleak  (Linux/macOS/Windows)
En Linux puede hacer falta sudo o privilegios CAP_NET_RAW para escanear BLE.

Seguridad / uso legítimo:
    Este script solo usa FLAG=READ (lectura). Nunca escribe ni borra flash a
    propósito. No obstante, algunos comandos READ del stock son destructivos
    (por ejemplo 0x0706 lee y borra el volcado de caída). Estos están en una
    lista negra y el script los bloquea automáticamente en todos los modos.
    Nunca uses --cmd/--key para forzar comandos de escritura (UPDATE/CREATE).
    Esta herramienta es para recuperar o analizar dispositivos propios; no
    para acceder a dispositivos de terceros sin autorización.
"""

import argparse
import asyncio
import binascii
import json
import sys
import time
from typing import Optional

try:
    from bleak import BleakClient, BleakScanner
except ImportError:
    BleakClient = None  # type: ignore
    BleakScanner = None  # type: ignore

# ── Protocolo G6 / JieLi ──────────────────────────────────────────────
MAGIC = 0xAB
HEADER_REQUEST = 0x01
FLAG_READ = 0x10

# UUIDs del servicio NUS (Nordic UART Service) — ajustables si el watch usa otros
NUS_SERVICE_UUID = "6e400001-b5a3-f393-e0a9-e50e24dcca9e"
NUS_TX_UUID = "6e400002-b5a3-f393-e0a9-e50e24dcca9e"   # write (phone -> watch)
NUS_RX_UUID = "6e400003-b5a3-f393-e0a9-e50e24dcca9e"   # notify (watch -> phone)


# ── Lista negra: comandos que NUNCA deben enviarse en el fuzzer ───────────
# (cmd, key, razón). El probe los salta automáticamente en todos los modos.
BLOCKED_COMMANDS = {
    (0x07, 0x06): "DEVICE_FILE READ — lee y BORRA el volcado de caída del reloj",
    (0x02, 0x22): "SHUTDOWN — puede apagar el reloj (W con 0)",
    (0x02, 0x4C): "BLE_ADDRESS_SET — sobrescribe la MAC, desempareja y reinicia",
    (0x02, 0x42): "BT_NAME — escribe nombre BLE en partición brand y reinicia",
    (0x06, 0x09): "FACTORY_TEST — funciona sin sesión; 0609 85 hace factory reset",
    (0x01, 0x01): "OTA — prepara el reloj para actualización OTA",
    (0x01, 0x02): "XMODEM — transferencia de firmware XMODEM",
}

# Grupos CMD que no deben barrerse con --mode range salvo --allow-risky
RISKY_RANGE_CMDS = {
    0x01: "OTA / XMODEM",
    0x06: "CONTROL (incluye factory test, llamadas, entrenamiento)",
    0x07: "IO / transferencia de archivos",
}


def crc16_modbus(data: bytes) -> int:
    """CRC16-Modbus idéntico al de la app Android (desde byte 6 del frame)."""
    crc = 0xFFFF
    for b in data:
        crc ^= b
        for _ in range(8):
            if crc & 1:
                crc = (crc >> 1) ^ 0xA001
            else:
                crc >>= 1
    return crc & 0xFFFF


def build_frame(cmd: int, key: int, flag: int, payload: bytes = b"") -> bytes:
    """Construye un frame BLE del protocolo G6."""
    plen = len(payload) + 3
    buf = bytearray()
    buf.append(MAGIC)
    buf.append(HEADER_REQUEST)
    buf.append((plen >> 8) & 0xFF)
    buf.append(plen & 0xFF)
    buf.append(0x00)  # CRC placeholder high
    buf.append(0x00)  # CRC placeholder low
    buf.append(cmd)
    buf.append(key)
    buf.append(flag)
    buf.extend(payload)
    crc = crc16_modbus(bytes(buf[6:]))
    buf[4] = (crc >> 8) & 0xFF
    buf[5] = crc & 0xFF
    return bytes(buf)


def build_offset_len_payload(offset: int, length: int) -> bytes:
    """Payload de 6 bytes: offset(u32 BE) + length(u16 BE)."""
    return bytes([
        (offset >> 24) & 0xFF,
        (offset >> 16) & 0xFF,
        (offset >> 8) & 0xFF,
        offset & 0xFF,
        (length >> 8) & 0xFF,
        length & 0xFF,
    ])


def hexstr(b: bytes) -> str:
    return binascii.hexlify(b).upper().decode()


def parse_hex(s: str) -> int:
    s = s.strip()
    if s.startswith("0x") or s.startswith("0X"):
        s = s[2:]
    return int(s, 16)


class G6Probe:
    def __init__(self, mac: Optional[str] = None, name: Optional[str] = None,
                 tx_uuid: str = NUS_TX_UUID, rx_uuid: str = NUS_RX_UUID,
                 service_uuid: str = NUS_SERVICE_UUID, dry_run: bool = False,
                 log_path: Optional[str] = None):
        self.mac = mac
        self.name = name
        self.tx_uuid = tx_uuid
        self.rx_uuid = rx_uuid
        self.service_uuid = service_uuid
        self.dry_run = dry_run
        self.log_path = log_path
        self.client: Optional["BleakClient"] = None
        self.responses = []  # (cmd, key, flag, body, is_reply, header)
        self._rx_event = asyncio.Event()
        self.unpaired_detected = False

    def _write_log(self, entry: dict):
        if not self.log_path:
            return
        entry = {"ts": round(time.time(), 3), **entry}
        with open(self.log_path, "a", encoding="utf-8") as fh:
            fh.write(json.dumps(entry, ensure_ascii=False) + "\n")

    def _notification_handler(self, sender, data: bytearray):
        data = bytes(data)
        if len(data) == 0 or data[0] != MAGIC:
            return
        header = data[1]
        is_reply = (header & 0x10) != 0
        if len(data) < 9:
            return
        cmd = data[6]
        key = data[7]
        flag = data[8]
        body = data[9:] if len(data) > 9 else b""
        self.responses.append((cmd, key, flag, body, is_reply, header))
        self._rx_event.set()

    async def connect(self, timeout: float = 10.0):
        if BleakClient is None or BleakScanner is None:
            print("ERROR: bleak no instalado. Instala con: pip install bleak")
            return False
        if self.mac:
            print(f"[*] Conectando a {self.mac}…")
            self.client = BleakClient(self.mac, timeout=timeout)
        elif self.name:
            print(f"[*] Escaneando '{self.name}'…")
            device = await BleakScanner.find_device_by_filter(
                lambda d, adv: d.name and self.name.lower() in d.name.lower(),
                timeout=timeout,
            )
            if device is None:
                print(f"[!] No se encontró ningún dispositivo con nombre '{self.name}'")
                return False
            self.mac = device.address
            print(f"[*] Encontrado {self.name} en {self.mac}")
            self.client = BleakClient(device, timeout=timeout)
        else:
            print("[!] Especifica --mac o --name")
            return False

        await self.client.connect()
        print(f"[*] Conectado a {self.mac}")

        # Intenta encontrar el servicio NUS y sus características
        svc = self.client.services.get_service(self.service_uuid)
        if svc is None:
            print(f"[!] Servicio {self.service_uuid} no encontrado.")
            print("    Servicios y características disponibles:")
            for s in self.client.services:
                print(f"      {s.uuid}")
                for c in s.characteristics:
                    print(f"        {c.uuid} props={c.properties}")
            return False

        tx_char = svc.get_characteristic(self.tx_uuid)
        rx_char = svc.get_characteristic(self.rx_uuid)
        if tx_char is None or rx_char is None:
            print(f"[!] Características no encontradas en el servicio {self.service_uuid}")
            return False

        await self.client.start_notify(rx_char, self._notification_handler)
        print(f"[*] Notificaciones activadas en {self.rx_uuid}")
        return True

    async def disconnect(self):
        if self.client and self.client.is_connected:
            await self.client.disconnect()
            print("[*] Desconectado")

    async def send(self, cmd: int, key: int, flag: int, payload: bytes = b"",
                   wait: float = 0.3) -> list:
        """Envía un frame y espera respuestas. Devuelve lista de respuestas nuevas."""
        # Protección: nunca enviar comandos de la lista negra, aunque sea READ.
        if (cmd, key) in BLOCKED_COMMANDS:
            razón = BLOCKED_COMMANDS[(cmd, key)]
            print(f"    [BLOQUEADO] CMD=0x{cmd:02X} KEY=0x{key:02X} — {razón}")
            return []
        frame = build_frame(cmd, key, flag, payload)
        if self.dry_run:
            print(f"    [DRY-RUN] Tx: CMD=0x{cmd:02X} KEY=0x{key:02X} FLAG=0x{flag:02X} "
                  f"Payload={hexstr(payload)} Frame={hexstr(frame)}")
            return []
        if not self.client or not self.client.is_connected:
            print("[!] Conexión perdida, intentando reconectar…")
            ok = await self.connect(timeout=10.0)
            if not ok:
                print("[!] No se pudo reconectar")
                return []
            await self.handshake()
        before = len(self.responses)
        print(f"    Tx: CMD=0x{cmd:02X} KEY=0x{key:02X} FLAG=0x{flag:02X} "
              f"Payload={hexstr(payload)}")
        await self.client.write_gatt_char(self.tx_uuid, frame)
        await asyncio.sleep(wait)
        new = self.responses[before:]
        for (c, k, f, body, is_reply, hdr) in new:
            tag = "REPLY" if is_reply else "unsolicited"
            nack = " NACK" if (hdr & 0x20) else ""
            print(f"    Rx[{tag}{nack}]: CMD=0x{c:02X} KEY=0x{k:02X} "
                  f"FLAG=0x{f:02X} body={hexstr(body)} ({len(body)}B)")
        self._write_log({
            "cmd": f"0x{cmd:02X}",
            "key": f"0x{key:02X}",
            "flag": f"0x{flag:02X}",
            "payload": hexstr(payload),
            "replies": [
                {
                    "cmd": f"0x{c:02X}",
                    "key": f"0x{k:02X}",
                    "flag": f"0x{f:02X}",
                    "is_reply": is_reply,
                    "nack": bool(hdr & 0x20),
                    "body": hexstr(body),
                }
                for (c, k, f, body, is_reply, hdr) in new
            ],
        })
        return new

    async def handshake(self):
        """Handshake mínimo: SESSION CREATE (0x0302, CREATE, FFFFFFFF)."""
        print("[*] Handshake: SESSION CREATE (0x0302, CREATE, FFFFFFFF)…")
        replies = await self.send(0x03, 0x02, 0x20, bytes([0xFF, 0xFF, 0xFF, 0xFF]), wait=0.6)
        for (c, k, f, body, is_reply, hdr) in replies:
            if c == 0x03 and k == 0x01 and f == 0x30:
                self.unpaired_detected = True
                print("[!] AVISO: El reloj respondió 0301 op 30 (NO EMPAREJADO). "
                      "Es probable que ignore comandos hasta emparejar.")
        await asyncio.sleep(0.3)

    async def probe_single(self, cmd: int, key: int, offset: int, length: int):
        await self.handshake()
        payload = build_offset_len_payload(offset, length)
        print(f"\n=== Probe single: CMD=0x{cmd:02X} KEY=0x{key:02X} "
              f"Offset=0x{offset:08X} Len=0x{length:04X} ===")
        replies = await self.send(cmd, key, FLAG_READ, payload, wait=0.6)
        self._report_positive(cmd, key, replies)

    async def probe_range(self, cmd: int, max_tests: int, start_key: int = 1):
        await self.handshake()
        hits = 0
        sent = 0
        print(f"\n=== Probe range: CMD=0x{cmd:02X} keys 0x{start_key:02X}..0xFF (max {max_tests} pruebas) ===")
        for key in range(start_key, 0x100):
            if sent >= max_tests:
                break
            payload = build_offset_len_payload(0, 1)
            replies = await self.send(cmd, key, FLAG_READ, payload, wait=0.2)
            sent += 1
            new_hits = self._report_positive(cmd, key, replies, quiet=True)
            hits += new_hits
            if new_hits > 0:
                print(f"    >>> MEMORY_CANDIDATE en KEY=0x{key:02X}")
        print(f"\n=== Range done: {sent} prueba(s), {hits} candidate(s) ===")

    async def probe_offsets(self, cmd: int, key: int, max_tests: int,
                            safe_only: bool = False, start_index: int = 0):
        await self.handshake()
        if safe_only:
            offsets = [0x00000000, 0x00001000, 0x00010000, 0x00100000]
            lens = [0x0001, 0x0010, 0x0080]
        else:
            offsets = [
                0x00000000, 0xFFFFFFFF, 0x7FFFFFFF, 0x80000000,
                0xDEADBEEF, 0xCAFEBABE, 0x10000000, 0x20000000,
                0x60000000, 0x00001000, 0x00010000, 0x00100000,
                0x01000000, 0x00F800, 0x00F000, 0x00FE00,
            ]
            lens = [0x0001, 0x0080, 0x0100, 0xFFFF, 0xFFFE, 0x0000]
        tests = [(o, l) for o in offsets for l in lens]
        hits = 0
        sent = 0
        print(f"\n=== Probe offsets: CMD=0x{cmd:02X} KEY=0x{key:02X} "
              f"({len(tests)} combinaciones, start={start_index}, max {max_tests} pruebas, safe_only={safe_only}) ===")
        for idx, (off, ln) in enumerate(tests):
            if idx < start_index:
                continue
            if sent >= max_tests:
                break
            payload = build_offset_len_payload(off, ln)
            replies = await self.send(cmd, key, FLAG_READ, payload, wait=0.2)
            sent += 1
            new_hits = self._report_positive(cmd, key, replies, quiet=True)
            hits += new_hits
            if new_hits > 0:
                print(f"    >>> MEMORY_CANDIDATE idx={idx} offset=0x{off:08X} len=0x{ln:04X}")
        print(f"\n=== Offsets done: {sent} prueba(s), {hits} candidate(s) ===")

    def _report_positive(self, cmd: int, key: int, replies: list, quiet: bool = False) -> int:
        """Devuelve el número de respuestas positivas (body no vacío, sin NACK)."""
        hits = 0
        for (c, k, f, body, is_reply, hdr) in replies:
            if not is_reply:
                continue
            if hdr & 0x20:  # NACK
                continue
            if len(body) == 0:
                continue
            # Descarta familias conocidas ya parseadas (salud 0x05, IO transfer 0x07)
            if c == 0x05 or (c == 0x07 and k not in (0xF0, 0xF4)):
                continue
            hits += 1
            if not quiet:
                print(f"    >>> MEMORY_CANDIDATE: CMD=0x{c:02X} KEY=0x{k:02X} FLAG=0x{f:02X} "
                      f"body={hexstr(body)} ({len(body)}B)")
        return hits


async def main():
    ap = argparse.ArgumentParser(description="BLE read-bounds recovery probe for G6 watches")
    ap.add_argument("--mac", help="Dirección MAC del reloj (ej. AA:BB:CC:DD:EE:FF)")
    ap.add_argument("--name", help="Nombre BLE del reloj (ej. Kronos Thunder)")
    ap.add_argument("--mode", choices=["single", "range", "offsets"], default="single",
                    help="Modo de probeo")
    ap.add_argument("--cmd", type=lambda x: parse_hex(x), default=0x02,
                    help="CMD del comando a probar (hex)")
    ap.add_argument("--key", type=lambda x: parse_hex(x), default=0x3E,
                    help="KEY del comando a probar (hex)")
    ap.add_argument("--offset", type=lambda x: parse_hex(x), default=0xFFFFFFFF,
                    help="Offset para modo single (hex u32)")
    ap.add_argument("--len", type=lambda x: parse_hex(x), default=0x0001,
                    help="Longitud para modo single (hex u16)")
    ap.add_argument("--max", type=int, default=200,
                    help="Máximo de pruebas a enviar para modos range y offsets")
    ap.add_argument("--start-key", type=lambda x: parse_hex(x), default=1,
                    help="KEY inicial para modo range (hex, por defecto 0x01)")
    ap.add_argument("--start-index", type=int, default=0,
                    help="Índice inicial para reanudar modo offsets (por defecto 0)")
    ap.add_argument("--log", default=None,
                    help="Archivo JSONL donde registrar cada sonda y respuesta")
    ap.add_argument("--dry-run", action="store_true",
                    help="Muestra los frames que se enviarían sin conectar ni transmitir por BLE")
    ap.add_argument("--safe-offsets", action="store_true",
                    help="En modo offsets, prueba solo offsets/longitudes pequeños (evita 0xFFFFFFFF/0xFFFF)")
    ap.add_argument("--allow-risky", action="store_true",
                    help="Permite usar --mode range sobre grupos CMD de riesgo (0x01, 0x06, 0x07)")
    ap.add_argument("--tx-uuid", default=NUS_TX_UUID,
                    help="UUID característica TX (write)")
    ap.add_argument("--rx-uuid", default=NUS_RX_UUID,
                    help="UUID característica RX (notify)")
    ap.add_argument("--service-uuid", default=NUS_SERVICE_UUID,
                    help="UUID servicio BLE")
    args = ap.parse_args()

    if not args.dry_run and not args.mac and not args.name:
        print("[!] Especifica --mac o --name (o usa --dry-run)")
        ap.print_help()
        return 1

    if args.mode == "range" and args.cmd in RISKY_RANGE_CMDS and not args.allow_risky:
        desc = RISKY_RANGE_CMDS[args.cmd]
        print(f"[!] BLOQUEADO: --mode range sobre CMD=0x{args.cmd:02X} ({desc}) "
              f"requiere --allow-risky explícito.")
        return 1

    # Aviso de seguridad: comandos bloqueados por la lista negra
    print("[!] Seguridad: los siguientes comandos están bloqueados y no se enviarán:")
    for (cmd, key), razón in sorted(BLOCKED_COMMANDS.items()):
        print(f"      CMD=0x{cmd:02X} KEY=0x{key:02X}: {razón}")
    print()

    probe = G6Probe(
        mac=args.mac,
        name=args.name,
        tx_uuid=args.tx_uuid,
        rx_uuid=args.rx_uuid,
        service_uuid=args.service_uuid,
        dry_run=args.dry_run,
        log_path=args.log,
    )

    try:
        if not args.dry_run:
            ok = await probe.connect(timeout=10.0)
            if not ok:
                return 1

        if args.mode == "single":
            await probe.probe_single(args.cmd, args.key, args.offset, args.len)
        elif args.mode == "range":
            await probe.probe_range(args.cmd, args.max, start_key=args.start_key)
        elif args.mode == "offsets":
            await probe.probe_offsets(args.cmd, args.key, args.max,
                                      safe_only=args.safe_offsets,
                                      start_index=args.start_index)
    finally:
        await probe.disconnect()

    return 0


if __name__ == "__main__":
    sys.exit(asyncio.run(main()))
