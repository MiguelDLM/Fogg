//! RCSP, JieLi's protocol (service AE00): packets, the E1 challenge and the firmware update.
//! The same as the app's `Rcsp`, `JlAuth` and `JlOta`, checked against the same transcript of
//! the firmware run in the emulator (firmware/docs/07 §4.1).

use uuid::Uuid;

pub const SERVICE: Uuid = Uuid::from_u128(0x0000ae00_0000_1000_8000_00805f9b34fb);
pub const WRITE: Uuid = Uuid::from_u128(0x0000ae01_0000_1000_8000_00805f9b34fb);
pub const NOTIFY: Uuid = Uuid::from_u128(0x0000ae02_0000_1000_8000_00805f9b34fb);
/// The loader advertises manufacturer 0x05D6: "ATOLJ", 1, the old address reversed.
pub const COMPANY: u16 = 0x05D6;

pub const FLAG_COMMAND: u8 = 0x80;
pub const FLAG_WANTS_ANSWER: u8 = 0x40;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    pub flag: u8,
    pub op: u8,
    pub sn: u8,
    /// Responses only.
    pub status: u8,
    pub data: Vec<u8>,
}

impl Packet {
    pub fn is_command(&self) -> bool {
        self.flag & FLAG_COMMAND != 0
    }
    pub fn wants_answer(&self) -> bool {
        self.flag & FLAG_WANTS_ANSWER != 0
    }
}

fn frame(flag: u8, op: u8, payload: &[u8]) -> Vec<u8> {
    let mut f = vec![0xFE, 0xDC, 0xBA, flag, op];
    f.extend((payload.len() as u16).to_be_bytes());
    f.extend_from_slice(payload);
    f.push(0xEF);
    f
}

pub fn command(op: u8, sn: u8, params: &[u8]) -> Vec<u8> {
    let mut p = vec![sn];
    p.extend_from_slice(params);
    frame(FLAG_COMMAND | FLAG_WANTS_ANSWER, op, &p)
}

pub fn response(op: u8, sn: u8, status: u8, data: &[u8]) -> Vec<u8> {
    let mut p = vec![status, sn];
    p.extend_from_slice(data);
    frame(0, op, &p)
}

#[derive(Default)]
pub struct Reader {
    buf: Vec<u8>,
}

impl Reader {
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<Packet> {
        self.buf.extend_from_slice(chunk);
        let b = &self.buf;
        let mut out = Vec::new();
        let mut i = 0;
        loop {
            while i + 3 <= b.len() && b[i..i + 3] != [0xFE, 0xDC, 0xBA] {
                i += 1;
            }
            if i + 7 > b.len() {
                break;
            }
            let len = u16::from_be_bytes([b[i + 5], b[i + 6]]) as usize;
            if i + 8 + len > b.len() {
                break;
            }
            if b[i + 7 + len] == 0xEF && len >= 1 {
                let (flag, op, p) = (b[i + 3], b[i + 4], &b[i + 7..i + 7 + len]);
                out.push(if flag & FLAG_COMMAND != 0 {
                    Packet { flag, op, sn: p[0], status: 0, data: p[1..].to_vec() }
                } else {
                    Packet { flag, op, sn: *p.get(1).unwrap_or(&0), status: p[0], data: p.get(2..).unwrap_or(&[]).to_vec() }
                });
                i += 8 + len;
            } else {
                i += 1;
            }
        }
        self.buf.drain(..i.min(self.buf.len()));
        out
    }
}

// ------------------------------------------------------------------ E1 (SAFER+)

/// The firmware's fixed key (`0x610D550`) and six-byte "address" (`.data`).
pub const KEY: [u8; 16] = [0x06, 0x77, 0x5f, 0x87, 0x91, 0x8d, 0xd4, 0x23, 0x00, 0x5d, 0xf1, 0xd8, 0xcf, 0x0c, 0x14, 0x2b];
pub const ADDRESS: [u8; 6] = [0x11, 0x22, 0x33, 0x33, 0x22, 0x11];
pub const PASS: [u8; 5] = [2, b'p', b'a', b's', b's'];

const XOR: [bool; 16] = [true, false, false, true, true, false, false, true, true, false, false, true, true, false, false, true];
const SHUFFLE: [usize; 16] = [8, 11, 12, 15, 2, 1, 6, 5, 10, 9, 14, 13, 0, 7, 4, 3];
const OFF: [u8; 16] = [233, 229, 223, 193, 179, 167, 149, 131, 233, 229, 223, 193, 179, 167, 149, 131];
const OFF_ADD: [bool; 16] = [true, false, true, false, true, false, true, false, false, true, false, true, false, true, false, true];

fn tables() -> ([u8; 256], [u8; 256]) {
    let (mut e, mut l) = ([0u8; 256], [0u8; 256]);
    let mut v: u32 = 1;
    for i in 0..256 {
        e[i] = if v == 256 { 0 } else { v as u8 };
        v = v * 45 % 257;
    }
    for i in 0..256 {
        l[e[i] as usize] = i as u8;
    }
    (e, l)
}

fn mix(x: [u8; 16], k: &[u8; 16], xor_first: bool) -> [u8; 16] {
    let mut y = [0u8; 16];
    for i in 0..16 {
        y[i] = if XOR[i] == xor_first { x[i] ^ k[i] } else { x[i].wrapping_add(k[i]) };
    }
    y
}

fn pht(mut y: [u8; 16]) -> [u8; 16] {
    for level in 0..4 {
        let mut z = [0u8; 16];
        for i in 0..8 {
            let (a, b) = (y[2 * i], y[2 * i + 1]);
            z[2 * i] = a.wrapping_mul(2).wrapping_add(b);
            z[2 * i + 1] = a.wrapping_add(b);
        }
        y = z;
        if level < 3 {
            let mut s = [0u8; 16];
            for i in 0..16 {
                s[i] = y[SHUFFLE[i]];
            }
            y = s;
        }
    }
    y
}

fn ar(key: &[u8; 16], input: &[u8; 16], prime: bool) -> [u8; 16] {
    let (e, l) = tables();
    let mut k = [0u8; 17];
    k[..16].copy_from_slice(key);
    k[16] = key.iter().fold(0, |a, b| a ^ b);
    let mut ks = [[0u8; 16]; 17];
    ks[0].copy_from_slice(&k[..16]);
    for p in 2..=17usize {
        for b in k.iter_mut() {
            *b = b.rotate_left(3);
        }
        for i in 0..16 {
            let bias = e[e[(17 * p + i + 1) & 0xFF] as usize];
            ks[p - 1][i] = k[(p - 1 + i) % 17].wrapping_add(bias);
        }
    }
    let mut x = *input;
    for round in 0..8 {
        if prime && round == 2 {
            for i in 0..16 {
                x[i] = if XOR[i] { x[i] ^ input[i] } else { x[i].wrapping_add(input[i]) };
            }
        }
        x = mix(x, &ks[2 * round], true);
        for i in 0..16 {
            x[i] = if XOR[i] { e[x[i] as usize] } else { l[x[i] as usize] };
        }
        x = mix(x, &ks[2 * round + 1], false);
        x = pht(x);
    }
    mix(x, &ks[16], true)
}

/// Bluetooth's E1 (Core spec Vol 2 Part H §6.3), the 16 bytes SRES ‖ ACO.
pub fn e1(key: &[u8; 16], rand: &[u8; 16], address: &[u8]) -> [u8; 16] {
    let mut kt = [0u8; 16];
    for i in 0..16 {
        kt[i] = if OFF_ADD[i] { key[i].wrapping_add(OFF[i]) } else { key[i] ^ OFF[i] };
    }
    let a = ar(key, rand, false);
    let mut t = [0u8; 16];
    for i in 0..16 {
        t[i] = (a[i] ^ rand[i]).wrapping_add(address[i % address.len()]);
    }
    ar(&kt, &t, true)
}

pub fn answer(challenge: &[u8; 16]) -> [u8; 16] {
    e1(&KEY, challenge, &ADDRESS)
}

// ------------------------------------------------------------------ the update

pub const OP_INFO: u8 = 0x03;
pub const OP_WAY: u8 = 0x0B;
pub const OP_OFFSET: u8 = 0xE1;
pub const OP_INQUIRE: u8 = 0xE2;
pub const OP_ENTER: u8 = 0xE3;
pub const OP_BLOCK: u8 = 0xE5;
pub const OP_RESULT: u8 = 0xE6;
pub const OP_REBOOT: u8 = 0xE7;
pub const OP_SIZE: u8 = 0xE8;

/// What the watch says about itself (command 03).
#[derive(Clone, Debug, Default)]
pub struct Info {
    pub version: Option<u16>,
    pub sdk: Option<u8>,
    pub double_backup: bool,
    pub need_loader: bool,
    pub mandatory: bool,
    pub ble_address: Option<[u8; 6]>,
    pub name: Option<String>,
    pub vid_pid: Option<(u16, u16)>,
}

impl Info {
    pub fn parse(d: &[u8]) -> Info {
        let mut r = Info::default();
        let mut i = 0;
        while i + 2 <= d.len() {
            let len = d[i] as usize;
            if len == 0 || i + 1 + len > d.len() {
                break;
            }
            let (t, v) = (d[i + 1], &d[i + 2..i + 1 + len]);
            match t {
                2 if !v.is_empty() => r.name = Some(String::from_utf8_lossy(v).into_owned()),
                5 if v.len() >= 2 => r.version = Some(u16::from_be_bytes([v[0], v[1]])),
                6 if !v.is_empty() => r.sdk = Some(v[0]),
                8 => {
                    r.double_backup = v.first() == Some(&1);
                    r.need_loader = v.get(1) == Some(&1);
                }
                9 => r.mandatory = v.first() == Some(&1),
                10 if v.len() >= 4 => r.vid_pid = Some((u16::from_be_bytes([v[0], v[1]]), u16::from_be_bytes([v[2], v[3]]))),
                0x11 if v.len() >= 7 => r.ble_address = v[1..7].try_into().ok(),
                _ => {}
            }
            i += 1 + len;
        }
        r
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Bytes for AE01.
    Write(Vec<u8>),
    /// Stage 1 = the loader, 2 = the firmware; bytes asked so far of how many.
    Progress(u8, u64, u64),
    /// Authenticated and described.
    Ready,
    /// The watch restarts into its loader; find it (by advertisement if true) and start again.
    Reconnect(bool),
    Done,
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    Challenge,
    Pass,
    Answer,
    Info,
    Offset,
    Inquire,
    Enter,
    Blocks,
    Result,
    Way,
    Idle,
    Over,
}

/// The update, as the original app's library runs it. Without `ufw` it stops after the
/// challenge and the information (to look at the watch).
pub struct Session {
    ufw: Option<Vec<u8>>,
    state: State,
    challenge: [u8; 16],
    sn: u8,
    reader: Reader,
    pub info: Option<Info>,
    sent: u64,
    total: u64,
}

impl Session {
    pub fn new(ufw: Option<Vec<u8>>, challenge: [u8; 16]) -> Session {
        Session { ufw, state: State::Challenge, challenge, sn: 0, reader: Reader::default(), info: None, sent: 0, total: 0 }
    }

    /// Start sequence numbers from `sn` (the watch remembers the last `sn` across BLE reconnects).
    pub fn with_sn(mut self, sn: u8) -> Self {
        self.sn = sn;
        self
    }

    /// Whether it carries a file (an update), or only looks.
    pub fn updating(&self) -> bool {
        self.ufw.is_some()
    }

    pub fn start(&mut self) -> Vec<Event> {
        let mut q = vec![0u8];
        q.extend(self.challenge);
        vec![Event::Write(q)]
    }

    fn command(&mut self, op: u8, params: &[u8]) -> Event {
        self.sn = self.sn.wrapping_add(1);
        Event::Write(command(op, self.sn, params))
    }

    fn fail(&mut self, why: String) -> Vec<Event> {
        self.state = State::Over;
        vec![Event::Failed(why)]
    }

    /// An RCSP command of our own once authenticated (e.g. information again).
    pub fn ask(&mut self, op: u8, params: &[u8]) -> Vec<Event> {
        vec![self.command(op, params)]
    }

    pub fn received(&mut self, chunk: &[u8]) -> Vec<Event> {
        match self.state {
            State::Challenge => {
                if chunk.len() != 17 || chunk[0] != 1 || chunk[1..] != answer(&self.challenge) {
                    return self.fail("el reloj no contestó bien al desafío E1".into());
                }
                self.state = State::Pass;
                vec![Event::Write(PASS.to_vec())]
            }
            State::Pass => {
                if chunk.len() != 17 || chunk[0] != 0 {
                    return self.fail("el reloj no envió su desafío".into());
                }
                let mut a = vec![1u8];
                a.extend(answer(chunk[1..].try_into().unwrap()));
                self.state = State::Answer;
                vec![Event::Write(a)]
            }
            State::Answer => {
                if chunk != PASS {
                    return self.fail("el reloj no aceptó nuestra respuesta".into());
                }
                self.state = State::Info;
                vec![self.command(OP_INFO, &[0xFF; 4])]
            }
            State::Over => vec![],
            _ => {
                let mut out = Vec::new();
                for p in self.reader.feed(chunk) {
                    if self.state == State::Over {
                        break;
                    }
                    out.extend(if p.is_command() { self.from_watch(p) } else { self.answer(p) });
                }
                out
            }
        }
    }

    fn answer(&mut self, p: Packet) -> Vec<Event> {
        if p.status != 0 {
            return self.fail(format!("orden {:02X}: estado {}", p.op, p.status));
        }
        match (p.op, self.state) {
            (OP_INFO, State::Info) => {
                self.info = Some(Info::parse(&p.data));
                if self.ufw.is_none() {
                    self.state = State::Idle;
                    return vec![Event::Ready];
                }
                self.state = State::Offset;
                vec![Event::Ready, self.command(OP_OFFSET, &[])]
            }
            (OP_OFFSET, State::Offset) if p.data.len() >= 6 => {
                let off = u32::from_be_bytes([p.data[0], p.data[1], p.data[2], p.data[3]]) as usize;
                let len = u16::from_be_bytes([p.data[4], p.data[5]]) as usize;
                let ufw = self.ufw.as_ref().unwrap();
                let marker = if off == 0 && len == 0 {
                    vec![0] // the link: 0 = BLE
                } else if off + len <= ufw.len() {
                    ufw[off..off + len].to_vec()
                } else {
                    return self.fail(format!("el reloj pide {off:#x}+{len} fuera del fichero"));
                };
                self.state = State::Inquire;
                vec![self.command(OP_INQUIRE, &marker)]
            }
            (OP_INQUIRE, State::Inquire) => {
                let can = *p.data.first().unwrap_or(&0xFF);
                if can != 0 {
                    return self.fail(match can {
                        1 => "batería por debajo del 20 %".into(),
                        c => format!("el reloj no acepta la actualización (código {c})"),
                    });
                }
                let i = self.info.clone().unwrap_or_default();
                if i.double_backup || (!i.need_loader && i.mandatory) {
                    self.state = State::Enter;
                    vec![self.command(OP_ENTER, &[])]
                } else if i.need_loader {
                    self.state = State::Blocks;
                    vec![]
                } else {
                    self.way()
                }
            }
            (OP_ENTER, State::Enter) => {
                if p.data.first() != Some(&0) {
                    return self.fail(format!("el reloj no entra en modo actualización ({:?})", p.data.first()));
                }
                self.state = State::Blocks;
                vec![]
            }
            (OP_RESULT, State::Result) => match p.data.first().copied().unwrap_or(0xFF) {
                0 => {
                    self.state = State::Over;
                    vec![self.command(OP_REBOOT, &[0]), Event::Done]
                }
                0x80 => {
                    self.sent = 0;
                    self.total = 0;
                    if self.info.as_ref().is_some_and(|i| i.double_backup) {
                        self.state = State::Enter;
                        vec![self.command(OP_ENTER, &[])]
                    } else {
                        self.way()
                    }
                }
                r => self.fail(format!("el reloj rechazó el firmware (resultado {r})")),
            },
            (OP_WAY, State::Way) => {
                self.state = State::Over;
                vec![Event::Reconnect(p.data.first() == Some(&1))]
            }
            _ => vec![],
        }
    }

    fn from_watch(&mut self, p: Packet) -> Vec<Event> {
        let stage = if self.info.as_ref().is_some_and(|i| i.need_loader) { 1 } else { 2 };
        match p.op {
            OP_SIZE => {
                if p.data.len() >= 4 {
                    self.total = u32::from_be_bytes([p.data[0], p.data[1], p.data[2], p.data[3]]) as u64;
                    self.sent = if p.data.len() >= 8 { u32::from_be_bytes([p.data[4], p.data[5], p.data[6], p.data[7]]) as u64 } else { 0 };
                }
                let mut out = vec![Event::Progress(stage, self.sent, self.total)];
                if p.wants_answer() {
                    out.push(Event::Write(response(p.op, p.sn, 0, &[])));
                }
                out
            }
            OP_BLOCK if p.data.len() >= 6 => {
                let off = u32::from_be_bytes([p.data[0], p.data[1], p.data[2], p.data[3]]) as usize;
                let len = u16::from_be_bytes([p.data[4], p.data[5]]) as usize;
                if off == 0 && len == 0 {
                    self.state = State::Result;
                    return vec![Event::Write(response(p.op, p.sn, 0, &[])), self.command(OP_RESULT, &[])];
                }
                let Some(ufw) = self.ufw.as_ref().filter(|u| off + len <= u.len()) else {
                    let w = Event::Write(response(p.op, p.sn, 1, &[]));
                    let mut f = self.fail(format!("el reloj pide {off:#x}+{len} fuera del fichero"));
                    f.insert(0, w);
                    return f;
                };
                let w = Event::Write(response(p.op, p.sn, 0, &ufw[off..off + len]));
                self.sent += len as u64;
                vec![w, Event::Progress(stage, self.sent, self.total)]
            }
            _ if p.wants_answer() => vec![Event::Write(response(p.op, p.sn, 0, &[]))],
            _ => vec![],
        }
    }

    fn way(&mut self) -> Vec<Event> {
        self.state = State::Way;
        vec![self.command(OP_WAY, &[0, 1])]
    }
}

/// Manufacturer data of 0x05D6 from the loader: "ATOLJ", version, old address reversed.
/// With no address, any loader (repair).
pub fn is_loader(m: &[u8], address: Option<&str>) -> bool {
    if m.len() < 12 || &m[..5] != b"ATOLJ" {
        return false;
    }
    let Some(a) = address else { return true };
    let mac = |rev: bool| {
        (0..6).map(|i| format!("{:02X}", m[6 + if rev { 5 - i } else { i }])).collect::<Vec<_>>().join(":")
    };
    mac(true).eq_ignore_ascii_case(a) || mac(false).eq_ignore_ascii_case(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    /// The firmware's own E1 results (0x6080980, in the emulator).
    #[test]
    fn e1_is_the_watchs() {
        for (r, o) in [
            ("000102030405060708090a0b0c0d0e0f", "e5807e887bde07630b4d0e715b3e8991"),
            ("11111111111111111111111111111111", "2253b8a2d229a5434340aa0e2efa5eff"),
            ("fffdfbf9f7f5f3f1efedebe9e7e5e3e1", "b60dac91342efbc8885c93efeef421ed"),
        ] {
            assert_eq!(answer(&hex(r).try_into().unwrap()).to_vec(), hex(o));
        }
    }

    /// The transcript of the firmware updating in the emulator, as the app's test replays it.
    #[test]
    fn the_loader_half_as_the_firmware_ran_it() {
        let t = include_str!("../../../../../dial-sender/app/src/test/resources/rcsp/phase1.txt");
        let mut lines = t.lines();
        let size: usize = lines.next().unwrap()[5..].parse().unwrap();
        let ufw: Vec<u8> = (0..size).map(|i| (i * 31 + (i >> 8)) as u8).collect();
        let challenge: [u8; 16] = core::array::from_fn(|i| i as u8 + 1);
        let mut s = Session::new(Some(ufw.clone()), challenge);
        let mut writes = Vec::new();
        let mut events = Vec::new();
        let mut take = |ev: Vec<Event>, writes: &mut Vec<Vec<u8>>| {
            for e in ev {
                match e {
                    Event::Write(b) => writes.push(b),
                    e => events.push(e),
                }
            }
        };
        take(s.start(), &mut writes);
        let mut w = 0;
        for l in lines {
            let f: Vec<&str> = l.split(' ').collect();
            if f[0] == "W" {
                let ev = s.received(&hex(f[1]));
                take(ev, &mut writes);
            } else if f.len() == 2 {
                assert_eq!(writes[w], hex(f[1]), "phone write {w}");
                w += 1;
            } else {
                let (sn, off, len): (u8, usize, usize) = (f[2].parse().unwrap(), f[3].parse().unwrap(), f[4].parse().unwrap());
                assert_eq!(writes[w], response(OP_BLOCK, sn, 0, &ufw[off..off + len]));
                w += 1;
            }
        }
        assert_eq!(w, writes.len());
        assert_eq!(events.last(), Some(&Event::Reconnect(true)));
        assert!(events.contains(&Event::Progress(1, 0, 0xE8C3)));
        let i = s.info.unwrap();
        assert!(i.need_loader && !i.double_backup && !i.mandatory);
        assert_eq!(i.version, Some(6));
    }

    #[test]
    fn the_loader_is_known_by_its_advertisement() {
        let m = hex("41544f4c4a01ffeeddccbbaa0000");
        assert!(is_loader(&m, Some("AA:BB:CC:DD:EE:FF")));
        assert!(!is_loader(&m, Some("AA:BB:CC:DD:EE:00")));
        assert!(is_loader(&m, None));
    }
}
