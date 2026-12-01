//! The Kronos Thunder V006 UI, run from its own code.

use std::collections::{HashMap, VecDeque};
use std::path::Path;

use jlufw::crc::crc16;
use jlufw::fw_ui::scan_external_descriptors;
use jlufw::uipack::{rebuild_for_firmware, RebuildReport, UiPack};

use crate::cpu::{Context, Cpu, Fault, FLASH_BASE};
use crate::dis::{Dis, Region};
use crate::ir::SP;
use crate::render::Renderer;

pub const APP_VA: u32 = 0x0600_0120;
const APP_LEN: usize = 1_612_596;
/// Length and CRC of OEM code that no edit of this tool touches.
const OEM_CODE: (usize, u16) = (0x06_0000, 0x4408);
/// What the system timer calls, with the software timer's tag.
const TIMER_FIRED: u32 = 0x0605_8EB0;
const HEAP: u32 = 0x20_0000;
const HEAP_END: u32 = 0x47_0000;
/// How GPU jobs address the external flash, and what is where in it.
pub const EXT_WINDOW: u32 = 0x400_0000;
pub const EXT_FONT: usize = 0x12_D000;
pub const EXT_DIAL: usize = 0x4A_4000;
pub const EXT_UI: usize = 0x59_4000;
/// The UI task's main loop.
const UI_TASK: u32 = 0x0603_8842;
/// `isBind` in the global configuration.
const BOUND: u32 = CONFIG + 1140;
/// Optical sensor driver state.
const SENSOR_MODEL: u32 = GUI + 4450;
const SENSOR_KIND: u32 = GUI + 574 * 4;
const SENSOR_OUT: u32 = GUI + 7044;
/// Accelerometer chip id found at boot; selects how its samples are scaled and who counts steps.
const ACCEL_ID: u32 = SYS + 8;
/// Stress: start over / add one second's pulse / (value, status).
const STRESS_RESET: u32 = 0x0601_3FF6;
const STRESS_SAMPLE: u32 = 0x0603_2D2A;
const STRESS_RESULT: u32 = 0x0603_2DF0;
/// Three hardware timers: 40-byte objects, 3000 counts per millisecond.
const HW_TIMERS: u32 = 0x15_ADB8;
const HW_TIMER_FIRED: u32 = 0x0605_6166;
/// Global configuration block.
const CONFIG: u32 = 0x15_8058;
pub const GUI: u32 = 0x15_BBF0;
pub const SYS: u32 = 0x15_18B0;

/// One drawing job as the firmware hands it to the GPU (184-byte struct).
#[derive(Clone, Debug)]
pub struct Task(pub Vec<u8>);

impl Task {
    pub fn w(&self, o: usize) -> u32 {
        u32::from_le_bytes(self.0[o..o + 4].try_into().unwrap())
    }
    pub fn h(&self, o: usize) -> u16 {
        u16::from_le_bytes(self.0[o..o + 2].try_into().unwrap())
    }
    pub fn s(&self, o: usize) -> i32 {
        self.h(o) as i16 as i32
    }
}

#[derive(Clone, Debug)]
pub struct Timer {
    pub id: u32,
    pub arg: u32,
    pub period: u32,
    pub repeat: bool,
    pub due: u64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Clock {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub min: u8,
    pub sec: u8,
}

impl Default for Clock {
    fn default() -> Self {
        Clock { year: 2026, month: 1, day: 1, hour: 10, min: 8, sec: 0 }
    }
}

/// What the simulated sensors report. The firmware decides when to measure and what to do with it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sensors {
    pub worn: bool,
    pub hr: u8,
    pub spo2: u8,
    /// Byte 4 of the driver's results; the firmware calls the measurement kind 5.
    pub temp: u8,
    /// How long the optical sensor takes to produce a value. Hardware behaviour: not in our files.
    pub settle_ms: u64,
}

impl Default for Sensors {
    fn default() -> Self {
        Sensors { worn: true, hr: 72, spo2: 98, temp: 0, settle_ms: 6000 }
    }
}

/// Arm movement fed to the accelerometer, 25 samples a second.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Motion {
    /// Steps per second; 0 is at rest.
    pub cadence: f32,
    /// Peak acceleration of a step, in g.
    pub strength: f32,
    /// Orientation of the watch face: 1 looking up, 0 hanging.
    pub face_up: bool,
}

impl Default for Motion {
    fn default() -> Self {
        Motion { cadence: 0.0, strength: 0.35, face_up: true }
    }
}

#[derive(Default)]
pub struct Host {
    pub sensors: Sensors,
    pub motion: Motion,
    /// Accelerometer sample number.
    samples: u64,
    /// Measurement in progress: (kind, started at). Follows the firmware's own driver state.
    pub measuring: Option<(u32, u64)>,
    pub heap: u32,
    sizes: HashMap<u32, u32>,
    free: HashMap<u32, Vec<u32>>,
    /// Milliseconds since power-on.
    pub now: u64,
    pub clock: Clock,
    /// Battery voltage in hundredths of a volt.
    pub battery_cv: u32,
    pub timers: Vec<Timer>,
    next_timer: u32,
    /// Callbacks posted to the UI task from interrupts and drivers: function, then arguments.
    posted: VecDeque<Vec<u32>>,
    tasks: Vec<Task>,
    /// Messages waiting for the UI task, as 32-bit words.
    pub queue: VecDeque<Vec<u32>>,
    pub gpu: Renderer,
    /// Frames presented since the last `take_frames` (RGBA).
    frames: Vec<Vec<u8>>,
    /// Items of the internal `config.dat`.
    config: Vec<(String, Vec<u8>)>,
    pub log: Vec<String>,
    pub ext: Vec<u8>,
}

pub type Core = Cpu<Host>;

/// Menus whose click handler is known (from the list configuration structs in `.data`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Menu {
    Main,
    Settings,
    Tools,
}

impl Menu {
    /// (window, click handler)
    fn handlers(self) -> (u32, u32) {
        match self {
            Menu::Main => (0x15_1F4C, 0x0605_F9BC),
            Menu::Settings => (0x15_1FE8, 0x0606_212E),
            Menu::Tools => (0x15_201C, 0x0606_22BC),
        }
    }
}

/// What the firmware made of a night. Times are minutes of the day.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sleep {
    pub deep: u16,
    pub light: u16,
    pub total: u16,
    pub asleep_at: u16,
    pub awake_at: u16,
    /// Records as stored for key `0x0505`: (time, 17 start / 1 deep / 2 light / 3 awake / 34 end).
    pub stages: Vec<(u32, u8)>,
}

/// Descriptor of the sleep log (`0x0505`).
const LOG_SLEEP: u32 = 0x15_4688 + 3 * 20;

pub struct Watch {
    pub cpu: Core,
    ui: Context,
}

fn ret(c: &mut Core, v: u32) -> Result<(), String> {
    c.r[0] = v;
    Ok(())
}

pub mod hooks {
    use super::*;
    pub fn zero(c: &mut Core) -> Result<(), String> {
        ret(c, 0)
    }
    pub fn one(c: &mut Core) -> Result<(), String> {
        ret(c, 1)
    }
    pub fn nop(_: &mut Core) -> Result<(), String> {
        Ok(())
    }
    // A length of 0 touches no memory, whatever the pointers hold.
    pub fn memcpy(c: &mut Core) -> Result<(), String> {
        if c.r[2] == 0 {
            return Ok(());
        }
        let b = c.bytes(c.r[1], c.r[2] as usize)?;
        c.write(c.r[0], &b)
    }
    pub fn memcmp(c: &mut Core) -> Result<(), String> {
        let n = c.r[2] as usize;
        let (a, b) = (c.bytes(c.r[0], n)?, c.bytes(c.r[1], n)?);
        ret(c, a.cmp(&b) as i32 as u32)
    }
    pub fn memset(c: &mut Core) -> Result<(), String> {
        if c.r[2] == 0 {
            return Ok(());
        }
        let v = vec![c.r[1] as u8; c.r[2] as usize];
        c.write(c.r[0], &v)
    }
    pub fn strcmp(c: &mut Core) -> Result<(), String> {
        let (a, b) = (c.cstr(c.r[0])?, c.cstr(c.r[1])?);
        ret(c, a.cmp(&b) as i32 as u32)
    }
    pub fn strncmp(c: &mut Core) -> Result<(), String> {
        let n = c.r[2] as usize;
        let (mut a, mut b) = (c.cstr(c.r[0])?, c.cstr(c.r[1])?);
        a.truncate(n);
        b.truncate(n);
        ret(c, a.cmp(&b) as i32 as u32)
    }
    pub fn strcpy(c: &mut Core) -> Result<(), String> {
        let mut s = c.cstr(c.r[1])?;
        s.push(0);
        c.write(c.r[0], &s)
    }
    pub fn strlen(c: &mut Core) -> Result<(), String> {
        let n = c.cstr(c.r[0])?.len() as u32;
        ret(c, n)
    }
    fn d(c: &Core, r: usize) -> f64 {
        f64::from_bits(c.r[r] as u64 | (c.r[r + 1] as u64) << 32)
    }
    pub fn adddf3(c: &mut Core) -> Result<(), String> {
        let v = (d(c, 0) + d(c, 2)).to_bits();
        c.r[0] = v as u32;
        c.r[1] = (v >> 32) as u32;
        Ok(())
    }
    pub fn fixdfsi(c: &mut Core) -> Result<(), String> {
        let v = d(c, 0) as i32 as u32;
        ret(c, v)
    }
    pub fn strstr(c: &mut Core) -> Result<(), String> {
        let (h, n) = (c.cstr(c.r[0])?, c.cstr(c.r[1])?);
        let at = if n.is_empty() { Some(0) } else { h.windows(n.len()).position(|w| w == n) };
        let v = at.map_or(0, |i| c.r[0] + i as u32);
        ret(c, v)
    }
    pub fn strchr(c: &mut Core) -> Result<(), String> {
        let (h, n) = (c.cstr(c.r[0])?, c.r[1] as u8);
        let v = h.iter().position(|&x| x == n).map_or(0, |i| c.r[0] + i as u32);
        ret(c, v)
    }
    fn ret64(c: &mut Core, v: u64) -> Result<(), String> {
        c.r[0] = v as u32;
        c.r[1] = (v >> 32) as u32;
        Ok(())
    }
    pub fn divdi3(c: &mut Core) -> Result<(), String> {
        let (a, b) = (c.r[0] as u64 | (c.r[1] as u64) << 32, c.r[2] as u64 | (c.r[3] as u64) << 32);
        ret64(c, if b == 0 { 0 } else { (a as i64).wrapping_div(b as i64) as u64 })
    }
    pub fn udivmoddi4(c: &mut Core) -> Result<(), String> {
        let (a, b) = (c.r[0] as u64 | (c.r[1] as u64) << 32, c.r[2] as u64 | (c.r[3] as u64) << 32);
        let rem = c.arg(0)?;
        let (q, m) = if b == 0 { (0, 0) } else { (a / b, a % b) };
        if rem != 0 {
            c.store(rem, 4, m as u32)?;
            c.store(rem + 4, 4, (m >> 32) as u32)?;
        }
        ret64(c, q)
    }
    /// sprintf(buf, fmt, r2, r3, stack…)
    pub fn sprintf(c: &mut Core) -> Result<(), String> {
        let fmt = c.cstr(c.r[1])?;
        let out = format(c, &fmt, 2)?;
        let len = out.len() as u32;
        let mut out = out;
        out.push(0);
        c.write(c.r[0], &out)?;
        ret(c, len)
    }
    /// C formatting; the first argument after the format is in register `first` (then r3, then the stack).
    fn format(c: &Core, fmt: &[u8], first: u32) -> Result<Vec<u8>, String> {
        let mut n = first;
        let mut next = |c: &Core| -> Result<u32, String> {
            n += 1;
            match n - 1 {
                k @ 0..=3 => Ok(c.r[k as usize]),
                k => c.arg(k - 4),
            }
        };
        let mut out = Vec::new();
        let mut i = 0;
        while i < fmt.len() {
            if fmt[i] != b'%' {
                out.push(fmt[i]);
                i += 1;
                continue;
            }
            i += 1;
            let (mut zero, mut left, mut width, mut prec) = (false, false, 0usize, None);
            while let Some(f) = fmt.get(i).filter(|f| matches!(f, b'0' | b'-' | b'+' | b' ' | b'#')) {
                zero |= *f == b'0';
                left |= *f == b'-';
                i += 1;
            }
            while let Some(d) = fmt.get(i).filter(|d| d.is_ascii_digit()) {
                width = width * 10 + (d - b'0') as usize;
                i += 1;
            }
            if fmt.get(i) == Some(&b'.') {
                i += 1;
                let mut p = 0;
                while let Some(d) = fmt.get(i).filter(|d| d.is_ascii_digit()) {
                    p = p * 10 + (d - b'0') as usize;
                    i += 1;
                }
                prec = Some(p);
            }
            while matches!(fmt.get(i), Some(b'l' | b'h')) {
                i += 1;
            }
            let s: Vec<u8> = match fmt.get(i) {
                Some(b'd' | b'i') => (next(c)? as i32).to_string().into(),
                Some(b'u') => next(c)?.to_string().into(),
                Some(b'x') => format!("{:x}", next(c)?).into(),
                Some(b'X') => format!("{:X}", next(c)?).into(),
                Some(b'c') => vec![next(c)? as u8],
                Some(b's') => {
                    let a = next(c)?;
                    let mut s = c.cstr(a)?;
                    s.truncate(prec.unwrap_or(usize::MAX));
                    s
                }
                Some(b'%') => vec![b'%'],
                other => return Err(format!("sprintf: formato no previsto {other:?}")),
            };
            i += 1;
            let pad = width.saturating_sub(s.len());
            if left {
                out.extend(&s);
                out.extend(std::iter::repeat_n(b' ', pad));
            } else {
                out.extend(std::iter::repeat_n(if zero { b'0' } else { b' ' }, pad));
                out.extend(&s);
            }
        }
        Ok(out)
    }
    /// read(buf, flash address, len)
    pub fn flash_read(c: &mut Core) -> Result<(), String> {
        let (a, n) = (c.r[1] as usize, c.r[2] as usize);
        let mut b = vec![0xFF; n];
        if let Some(s) = c.host.ext.get(a..) {
            let k = n.min(s.len());
            b[..k].copy_from_slice(&s[..k]);
        }
        c.write(c.r[0], &b)?;
        ret(c, n as u32)
    }
    /// write(buf, flash address, len); NOR flash can only clear bits.
    pub fn flash_write(c: &mut Core) -> Result<(), String> {
        let (a, n) = (c.r[1] as usize, c.r[2] as usize);
        let b = c.bytes(c.r[0], n)?;
        if let Some(d) = c.host.ext.get_mut(a..a + n) {
            d.iter_mut().zip(b).for_each(|(d, s)| *d &= s);
        }
        ret(c, 1)
    }
    /// erase(kind, flash address): 0 = 4 KB, 1 = 64 KB
    pub fn flash_erase(c: &mut Core) -> Result<(), String> {
        let (a, n) = (c.r[1] as usize, if c.r[0] == 1 { 0x1_0000 } else { 0x1000 });
        if let Some(d) = c.host.ext.get_mut(a..a + n) {
            d.fill(0xFF);
        }
        ret(c, 1)
    }
    fn alloc(c: &mut Core, n: u32) -> Result<(), String> {
        let n = (n.max(1) + 15) & !15;
        let h = &mut c.host;
        let a = match h.free.get_mut(&n).and_then(Vec::pop) {
            Some(a) => a,
            None => {
                h.heap += n;
                h.heap - n
            }
        };
        if h.heap > HEAP_END {
            return Err("heap agotado".into());
        }
        h.sizes.insert(a, n);
        ret(c, a)
    }
    fn release(c: &mut Core, a: u32) {
        if let Some(n) = c.host.sizes.remove(&a) {
            c.host.free.entry(n).or_default().push(a);
        }
    }
    pub fn free(c: &mut Core) -> Result<(), String> {
        let a = c.r[0];
        release(c, a);
        ret(c, 0)
    }
    pub fn malloc(c: &mut Core) -> Result<(), String> {
        let n = c.r[0];
        alloc(c, n)
    }
    /// doe(key, buffer, length, 0): the chip's cipher engine, run in place (`jlufw::cipher`).
    pub fn doe(c: &mut Core) -> Result<(), String> {
        let (key, buf, n) = (c.r[0] as u16, c.r[1], c.r[2] as usize);
        let mut d = c.bytes(buf, n)?;
        jlufw::cipher::xor_key_inplace(&mut d, key);
        c.write(buf, &d)
    }
    /// CRC-16 of (buffer, length) through the chip's CRC unit (registers 0xFD3500/04).
    pub fn crc_unit(c: &mut Core) -> Result<(), String> {
        let d = c.bytes(c.r[0], c.r[1] as usize)?;
        ret(c, crc16(&d, 0) as u32)
    }
    /// The same unit, continuing from a value: (buffer, length, initial value).
    pub fn crc_unit_from(c: &mut Core) -> Result<(), String> {
        let d = c.bytes(c.r[0], c.r[1] as usize)?;
        ret(c, crc16(&d, c.r[2] as u16) as u32)
    }
    /// zalloc(size)
    pub fn zalloc(c: &mut Core) -> Result<(), String> {
        let n = c.r[0];
        alloc(c, n)?;
        let a = c.r[0];
        c.write(a, &vec![0; n as usize])?;
        ret(c, a)
    }
    pub fn zalloc_kind(c: &mut Core) -> Result<(), String> {
        let n = c.r[1];
        alloc(c, n)?;
        let (a, n) = (c.r[0], n as usize);
        c.write(a, &vec![0; n])?;
        ret(c, a)
    }
    fn timer(c: &mut Core, repeat: bool) -> Result<(), String> {
        c.host.next_timer += 1;
        let t = Timer {
            id: c.host.next_timer,
            arg: c.r[0],
            period: c.r[2].max(1),
            repeat,
            due: c.host.now + c.r[2].max(1) as u64,
        };
        let id = t.id;
        c.host.timers.push(t);
        ret(c, id)
    }
    /// os_taskq_post_type(task, type, argc, argv). Only callbacks are meaningful here: run later, in the UI task.
    pub fn taskq_post_type(c: &mut Core) -> Result<(), String> {
        const Q_CALLBACK: u32 = 0x30_0000;
        // The Bluetooth and audio tasks do not exist here; what is posted to them is dropped.
        if c.r[1] == Q_CALLBACK && c.cstr(c.r[0])? == b"app_core" {
            let (f, n) = (c.w(c.r[3])?, c.w(c.r[3] + 4)?);
            let mut m = vec![f];
            for i in 0..n.min(8) {
                m.push(c.w(c.r[3] + 8 + 4 * i)?);
            }
            c.host.posted.push_back(m);
        }
        ret(c, 0)
    }
    pub fn timer_add(c: &mut Core) -> Result<(), String> {
        timer(c, true)
    }
    pub fn timeout_add(c: &mut Core) -> Result<(), String> {
        timer(c, false)
    }
    pub fn timer_del(c: &mut Core) -> Result<(), String> {
        let id = c.r[0];
        c.host.timers.retain(|t| t.id != id);
        Ok(())
    }
    pub fn gpu(c: &mut Core) -> Result<(), String> {
        let b = c.bytes(c.r[1], 184)?;
        c.host.tasks.push(Task(b));
        ret(c, 1)
    }
    /// The frame's jobs are complete: draw them.
    pub fn present(c: &mut Core) -> Result<(), String> {
        let tasks = std::mem::take(&mut c.host.tasks);
        let mut gpu = std::mem::take(&mut c.host.gpu);
        gpu.clear(c);
        let r = gpu.run(c, &tasks);
        let frame = gpu.image_rgba(c);
        c.host.gpu = gpu;
        c.host.frames.push(frame);
        // The firmware frees callback data along with the job queue.
        for t in tasks.iter().filter(|t| t.w(160) == 1 && t.w(164) != 0) {
            release(c, t.w(168));
        }
        r.map_err(|f| format!("al dibujar: {f}"))?;
        ret(c, 1)
    }
    /// os_taskq_pend(buf, words): 13 when a message arrived.
    pub fn taskq_pend(c: &mut Core) -> Result<(), String> {
        let Some(m) = c.host.queue.pop_front() else {
            c.blocked = true;
            return Ok(());
        };
        for (i, w) in m.iter().enumerate().take(c.r[1] as usize) {
            c.store(c.r[0] + 4 * i as u32, 4, *w)?;
        }
        ret(c, 13)
    }
    /// Post to the UI task: (words, count).
    pub fn ui_post(c: &mut Core) -> Result<(), String> {
        let m: Result<Vec<u32>, _> = (0..c.r[1]).map(|i| c.w(c.r[0] + 4 * i)).collect();
        c.host.queue.push_back(m?);
        ret(c, 0)
    }
    pub fn ticks(c: &mut Core) -> Result<(), String> {
        let t = c.host.now as u32;
        ret(c, t)
    }
    pub fn battery(c: &mut Core) -> Result<(), String> {
        let v = c.host.battery_cv;
        ret(c, v)
    }
    /// Read an item of `config.dat`: (name, buf, max, &len) → 0 on success.
    pub fn config_get(c: &mut Core) -> Result<(), String> {
        let name = c.cstr(c.r[0])?;
        let item = c.host.config.iter().find(|(n, _)| n.as_bytes() == name).map(|i| i.1.clone());
        let Some(v) = item.filter(|v| v.len() <= c.r[2] as usize) else { return ret(c, 5) };
        c.write(c.r[1], &v)?;
        c.store(c.r[3], 2, v.len() as u32)?;
        ret(c, 0)
    }
    /// p11_gsensor_cbuf_read(buf, max, &count): the last second of accelerometer samples, 8192 per g.
    pub fn accel_read(c: &mut Core) -> Result<(), String> {
        let m = c.host.motion;
        let n = (c.r[1]).min(25);
        let mut out = Vec::new();
        for _ in 0..n {
            let t = c.host.samples as f32 / 25.0;
            c.host.samples += 1;
            let w = std::f32::consts::TAU * m.cadence * t;
            let a = if m.cadence > 0.0 { m.strength } else { 0.0 };
            let (up, side) = (1.0 + a * w.sin(), 0.3 * a * (w / 2.0).sin());
            let v = if m.face_up { [side, 0.0, up] } else { [up, side, 0.0] };
            for x in v {
                out.extend(((x * 8192.0).clamp(-32768.0, 32767.0) as i16).to_le_bytes());
            }
        }
        c.write(c.r[0], &out)?;
        c.store(c.r[2], 1, n)?;
        ret(c, 1)
    }
    pub const RTC: u32 = 0x4F_0010;
    pub fn dev_open(c: &mut Core) -> Result<(), String> {
        let rtc = c.cstr(c.r[0])? == b"rtc";
        ret(c, if rtc { RTC } else { 0x4F_0000 })
    }
    pub fn dev_ioctl(c: &mut Core) -> Result<(), String> {
        // IOCTL_GET_SYS_TIME
        if c.r[0] == RTC && c.r[1] == 19 {
            let k = c.host.clock;
            let mut b = k.year.to_le_bytes().to_vec();
            b.extend([k.month, k.day, k.hour, k.min, k.sec]);
            c.write(c.r[2], &b)?;
        }
        // IOCTL_ERASE_SECTOR (200) / IOCTL_ERASE_BLOCK (201) on the external flash (SDK
        // ioctl_cmds.h): the path of ext_flash_erase 0x60046C2, which mods call [L].
        if c.r[0] != RTC && (c.r[1] == 200 || c.r[1] == 201) {
            let n = if c.r[1] == 201 { 0x1_0000 } else { 0x1000 };
            let a = c.r[2] as usize & !(n - 1);
            c.host.log.push(format!("ERASE {a:#x}+{n:#x}"));
            if let Some(d) = c.host.ext.get_mut(a..a + n) {
                d.fill(0xFF);
            }
        }
        ret(c, 0)
    }
    /// log_print(level, format, …)
    pub fn log_print(c: &mut Core) -> Result<(), String> {
        if let Ok(f) = c.cstr(c.r[1]) {
            let f = format(c, &f, 2).unwrap_or(f);
            let s = String::from_utf8_lossy(&f).trim_end().to_string();
            c.host.log.push(s);
        }
        ret(c, 0)
    }
    pub fn printf(c: &mut Core) -> Result<(), String> {
        if let Ok(f) = c.cstr(c.r[0]) {
            let f = format(c, &f, 1).unwrap_or(f);
            let s = String::from_utf8_lossy(&f).into_owned();
            c.host.log.push(s);
        }
        ret(c, 0)
    }
}

impl Watch {
    pub fn new(app: &[u8], config: Vec<(String, Vec<u8>)>, toolchain_bin: &Path) -> Result<Watch, String> {
        // Every address used here belongs to one build. Edits and mods change data and the string
        // pool, never the OEM code before it.
        if app.len() != APP_LEN || crc16(&app[..OEM_CODE.0], 0) != OEM_CODE.1 {
            return Err("el emulador solo conoce el firmware Kronos Thunder V006".into());
        }
        let mut flash = vec![0u8; (APP_VA - FLASH_BASE) as usize];
        flash.extend_from_slice(app);
        // What the C startup copies: .data and the RAM-resident code.
        let (data, code) = (&app[0x16_E51C..0x16_E51C + 0xFDF4], &app[0x17_E310..0x17_E310 + 0xB824]);
        let dis = Dis::new(
            toolchain_bin,
            vec![
                Region { base: APP_VA, bytes: app.to_vec() },
                Region { base: 0x17_10E0, bytes: code.to_vec() },
            ],
        )?;
        let mut cpu = Cpu::new(dis, flash, Host { heap: HEAP, battery_cv: 400, config, ..Default::default() });
        cpu.ext_window = Some(|h: &Host| &h.ext);
        cpu.write(0x14_8040, data)?;
        cpu.write(0x17_10E0, code)?;
        cpu.r[SP as usize] = 0x12_0000;
        let h = &mut cpu.hooks;
        use hooks::*;
        for (a, f) in [
            (0x1FD74, memcpy as crate::cpu::Hook<Host>),
            (0x1FD78, memcpy),
            (0x1FD7C, memcmp),
            (0x1FD80, memset),
            (0x1FD84, strcmp),
            (0x1FD88, strcpy),
            (0x1FD8C, strlen),
            (0x1FD90, strncmp),
            (0x1FD94, strstr),
            (0x1FD98, strchr),
            (0x1FD9C, divdi3),
            (0x1FDA0, udivmoddi4),
            (0x1FE00, sprintf),
            (0x1FE04, zero),
            (0x1FE08, zero),
            (0x1FDAC, nop),
            (0x1FDB0, nop),
            (0x1FDA4, adddf3),
            (0x1FDA8, fixdfsi),
            (0x600_8D04, zalloc_kind),
            (0x612_6794, malloc),
            (0x612_627E, malloc),
            (0x612_6294, malloc),
            (0x612_6598, free),
            (0x600_0F14, free),
            (0x612_6434, free),
            (0x601_140C, one),
            (0x612_59AC, timer_add),
            (0x612_59BA, timeout_add),
            (0x612_57D4, timer_del),
            (0x612_57EE, timer_del),
            (0x600_AE68, gpu),
            (0x600_458A, flash_read),
            (0x612_7158, dev_open),
            (0x612_4AB8, log_print),
            (0x612_4808, zero),
            (0x612_711C, dev_ioctl),
            (0x17_983E, taskq_pend),
            (0x600_19D6, ui_post),
            (0x17_1138, ticks),
            (0x605_9D2C, accel_read),
            (0x17_9432, taskq_post_type),
            (0x17_96C8, nop), // request_irq
            (0x17_9744, nop), // unrequest_irq
            (0x600_32CC, config_get),
            (0x603_DA0E, one),
            // Optical sensor: only its GPIO and I2C traffic. What the firmware does with the
            // registers it reads there is its own code; see `Watch::feed_sensor`.
            (0x611_2F94, zero), // user_send_cmd_prepare: to the Bluetooth stack, which is not here
            (0x614_E710, nop),
            (0x601_44D0, nop),
            (0x601_3EF6, nop),
            (0x600_53EC, nop),
            (0x600_5518, nop),
            (0x600_54F6, nop),
            (0x600_4AA6, battery),
            (0x601_0DAE, present),
            (0x17_94C6, nop),
            (0x17_9344, nop),
            (0x17_8FB2, zero),
            (0x17_8EF8, zero),
            (0x600_465C, flash_write),
            (0x600_48FC, flash_erase),
            (0x605376e, zero),
            (0x6037eea, one),
            (0x6000510, zero),
            (0x60006b2, zero),
            (0x17_94DE, zero),
            (0x603_D29A, zero),
            (0x1FDEC, nop),
            (0x614_B158, zero),
            (0x612_49E2, printf),
            (0x612_4BE6, printf),
            (0x17_1788, nop),
            (0x603_708E, doe),
            (0x600_419C, crc_unit),
            (0x603_A742, crc_unit_from),
            (0x1FDCC, nop), // sfc_drop_cache: no cache here
            (0x17_174E, nop),
        ] {
            h.insert(a, f);
        }
        Ok(Watch { cpu, ui: Context::new(UI_TASK, 0x13_C000) })
    }

    /// Any JL701N `app.bin` laid out like the Thunder's (`.data` and RAM code copied by the C start-up),
    /// without running its start-up or UI: memory as the copy loops leave it and the chip ROM's C
    /// library. For tests of single handlers on firmware this emulator does not know (other models).
    /// `copies` are the start-up copy loops: (RAM destination, flash source address, length).
    pub fn bare(app: &[u8], copies: &[(u32, u32, u32)], toolchain_bin: &Path) -> Result<Watch, String> {
        let mut flash = vec![0u8; (APP_VA - FLASH_BASE) as usize];
        flash.extend_from_slice(app);
        let part = |&(_, src, len): &(u32, u32, u32)| -> Result<Vec<u8>, String> {
            let o = src.checked_sub(APP_VA).ok_or("copy source before app.bin")? as usize;
            app.get(o..o + len as usize).map(<[u8]>::to_vec).ok_or_else(|| "copy source outside app.bin".to_string())
        };
        let mut regions = vec![Region { base: APP_VA, bytes: app.to_vec() }];
        for c in copies.iter().skip(1) {
            regions.push(Region { base: c.0, bytes: part(c)? });
        }
        let dis = Dis::new(toolchain_bin, regions)?;
        let mut cpu = Cpu::new(dis, flash, Host { heap: HEAP, battery_cv: 400, ..Default::default() });
        for c in copies {
            cpu.write(c.0, &part(c)?)?;
        }
        cpu.r[SP as usize] = 0x12_0000;
        use hooks::*;
        // The chip ROM (same address on every JL701N): its C library.
        for (a, f) in [
            (0x1FD74, memcpy as crate::cpu::Hook<Host>),
            (0x1FD78, memcpy),
            (0x1FD7C, memcmp),
            (0x1FD80, memset),
            (0x1FD84, strcmp),
            (0x1FD88, strcpy),
            (0x1FD8C, strlen),
            (0x1FD90, strncmp),
            (0x1FD94, strstr),
            (0x1FD98, strchr),
            (0x1FD9C, divdi3),
            (0x1FDA0, udivmoddi4),
            (0x1FE00, sprintf),
            (0x1FDA4, adddf3),
            (0x1FDA8, fixdfsi),
        ] {
            cpu.hooks.insert(a, f);
        }
        Ok(Watch { cpu, ui: Context::new(0, 0x13_C000) })
    }

    /// Lets the CPU execute `len` bytes of the external flash at `off` through the sfc1 window
    /// (`0x4000000 + off`), e.g. code a mod placed there. Call after `boot` (it reads `host.ext`).
    pub fn map_ext_code(&mut self, off: u32, len: usize) -> Result<(), String> {
        let o = off as usize;
        let bytes = self.cpu.host.ext.get(o..o + len).ok_or("fuera de la flash externa")?.to_vec();
        self.cpu.dis.add_region(crate::dis::Region { base: crate::cpu::EXT_CPU + off, bytes })
    }

    /// Power on with this external flash content: the firmware's own UI initialisation.
    pub fn boot(&mut self, ext: Vec<u8>, bound: bool) -> Result<(), Fault> {
        self.cpu.host.ext = ext;
        self.cpu.host.ext.resize(1 << 24, 0xFF);
        let budget = std::mem::replace(&mut self.cpu.budget, 400_000_000);
        let r = self.cpu.call(0x0603_E636, &[]);
        self.cpu.budget = budget;
        r?;
        self.put(SYS + 72, 2);
        // The chip found on the I2C bus selects the driver. Which one a given watch carries is not
        // in the files; 15 is VC30F-S id 37, whose paths 15 and 16 share.
        self.cpu.store(SENSOR_MODEL, 1, 15).map_err(|m| self.cpu.fault(m))?;
        // Likewise the accelerometer: with id 36 the firmware counts steps in software, which is the
        // path that can run here. Id 24 (SC7A20) would count inside the sensor library.
        self.cpu.store(ACCEL_ID, 1, 36).map_err(|m| self.cpu.fault(m))?;
        // Already paired with a phone; otherwise the firmware starts at its pairing QR.
        self.cpu.store(BOUND, 1, bound as u32).map_err(|m| self.cpu.fault(m))?;
        self.run_ui()
    }

    /// Let the UI task handle everything in its queue.
    fn run_ui(&mut self) -> Result<(), Fault> {
        loop {
            let mut ui = self.ui.clone();
            let r = self.cpu.resume(&mut ui);
            self.ui = ui;
            r?;
            let Some(m) = self.cpu.host.posted.pop_front() else { return Ok(()) };
            self.cpu.call(m[0], &m[1..])?;
        }
    }

    /// Hardware timer `i`, if running: (object, registers).
    fn hw_timer(&self, i: u32) -> Option<(u32, u32)> {
        let obj = HW_TIMERS + 40 * i;
        let reg = self.get(obj);
        let on = self.get(obj + 24) != 0 && self.io(reg) & 1 != 0 && self.io(reg + 8) != 0;
        on.then_some((obj, reg))
    }
    fn io(&self, a: u32) -> u32 {
        self.cpu.io.get(&a).copied().unwrap_or(0)
    }
    /// When the next hardware timer overflows, and which.
    fn hw_due(&self) -> Option<(u64, u32)> {
        (0..3)
            .filter_map(|i| {
                let (_, reg) = self.hw_timer(i)?;
                let left = self.io(reg + 8).saturating_sub(self.io(reg + 4));
                Some((self.cpu.host.now + left.div_ceil(3000) as u64, i))
            })
            .min()
    }
    /// Move the clock, and the hardware counters with it.
    fn advance(&mut self, to: u64) {
        let dt = to.saturating_sub(self.cpu.host.now) as u32;
        for i in 0..3 {
            if let Some((_, reg)) = self.hw_timer(i) {
                let v = self.io(reg + 4).wrapping_add(dt.wrapping_mul(3000));
                self.cpu.io.insert(reg + 4, v);
            }
        }
        self.cpu.host.now = self.cpu.host.now.max(to);
        self.feed_sensor();
    }

    /// Stand in for the optical chip: once it settles, its results appear where its interrupt
    /// handler leaves them. Blood pressure has no such value: the firmware makes it up itself.
    fn feed_sensor(&mut self) {
        let (kind, now) = (self.get(SENSOR_KIND), self.cpu.host.now);
        let s = self.cpu.host.sensors;
        if kind == 0 {
            self.cpu.host.measuring = None;
            return;
        }
        if self.cpu.host.measuring.map(|m| m.0) != Some(kind) {
            self.cpu.host.measuring = Some((kind, now));
        }
        let mut set = |a: u32, v: u8| _ = self.cpu.store(a, 1, v as u32);
        set(SYS + 25, s.worn as u8);
        let ready = s.worn && self.cpu.host.measuring.is_some_and(|m| now >= m.1 + s.settle_ms);
        if ready {
            for (o, v) in [(0, s.hr), (3, s.spo2), (4, s.temp)] {
                _ = self.cpu.store(SENSOR_OUT + o, 1, v as u32);
            }
        }
    }

    /// Stress is not a sensor value: after a minute measuring, the firmware derives it from the pulse.
    fn feed_stress(&mut self) -> Result<(), Fault> {
        let s = self.cpu.host.sensors;
        let due = matches!(self.cpu.host.measuring, Some((6, t)) if self.cpu.host.now >= t + 60_000);
        if due && s.worn && self.cpu.b(SENSOR_OUT + 5) == Ok(0) {
            if let Some(v) = self.stress_for(s.hr)? {
                _ = self.cpu.store(SENSOR_OUT + 5, 1, v as u32);
                _ = self.cpu.store(GUI + 96, 1, 0);
            }
        }
        Ok(())
    }

    /// Advance time, firing the timers that come due.
    pub fn tick(&mut self, ms: u64) -> Result<(), Fault> {
        let end = self.cpu.host.now + ms;
        loop {
            let h = &self.cpu.host;
            let soft = (0..h.timers.len()).map(|i| (h.timers[i].due.max(h.now), i)).min().filter(|t| t.0 <= end);
            let hard = self.hw_due().filter(|t| t.0 <= end);
            match (soft, hard) {
                (None, None) => break,
                (s, Some((due, i))) if s.is_none_or(|s| due <= s.0) => {
                    self.advance(due);
                    let Some((obj, reg)) = self.hw_timer(i) else { continue };
                    let left = self.io(reg + 4).saturating_sub(self.io(reg + 8));
                    self.cpu.io.insert(reg + 4, left);
                    // The interrupt handler: forget the last count and post the callback.
                    self.put(obj + 12, 0);
                    let gen = self.get(obj + 20);
                    self.cpu.call(HW_TIMER_FIRED, &[obj, gen])?;
                }
                (Some((due, i)), _) => {
                    self.advance(due);
                    self.feed_stress()?;
                    let h = &mut self.cpu.host;
                    let arg = h.timers[i].arg;
                    if h.timers[i].repeat {
                        h.timers[i].due = h.now + h.timers[i].period as u64;
                    } else {
                        h.timers.remove(i);
                    }
                    self.cpu.call(TIMER_FIRED, &[arg])?;
                }
                (None, Some(_)) => unreachable!(),
            }
            self.run_ui()?;
        }
        self.advance(end);
        self.run_ui()
    }

    pub fn post(&mut self, words: &[u32]) -> Result<(), Fault> {
        self.cpu.host.queue.push_back(words.to_vec());
        self.run_ui()
    }

    /// Touch panel: 1 press, 2 move, 3 release.
    pub fn touch(&mut self, kind: u32, x: i32, y: i32) -> Result<(), Fault> {
        self.post(&[1, kind, (x as u32 & 0xFFFF) | (y as u32) << 16])
    }

    /// Physical key event as the key driver posts it.
    pub fn key(&mut self, key: u32, event: u32) -> Result<(), Fault> {
        self.post(&[0, event, key])
    }

    pub fn take_frames(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.cpu.host.frames)
    }

    pub fn put(&mut self, a: u32, v: u32) {
        self.cpu.store(a, 4, v).expect("RAM");
    }
    pub fn get(&self, a: u32) -> u32 {
        self.cpu.w(a).unwrap_or(0)
    }

    pub fn window(&self) -> u32 {
        self.get(GUI + 259 * 4)
    }

    /// The firmware's own "load window".
    pub fn load_window(&mut self, win: u32) -> Result<(), Fault> {
        self.cpu.call(0x0601_5D26, &[win, 1, 0]).map(|_| ())
    }

    /// Open row `i` of a menu by calling the list's own click handler.
    pub fn open_item(&mut self, list: Menu, i: u32) -> Result<(), Fault> {
        let (win, click) = list.handlers();
        self.load_window(win)?;
        let widget = self.get(win);
        self.cpu.call(click, &[widget, i])?;
        self.run_ui()
    }

    /// Screen on, as any key does.
    pub fn wake(&mut self) -> Result<(), Fault> {
        if self.get(SYS + 72) != 2 {
            self.cpu.call(0x0601_11DA, &[1])?;
            self.cpu.call(0x0601_11DA, &[2])?;
        }
        self.run_ui()
    }

    /// Steps so far today. Calories and distance are the firmware's own computation.
    pub fn set_steps(&mut self, steps: u32) {
        self.put(GUI + 516, steps);
    }

    /// Live a whole night in an instant: `movement[m]` is how many seconds of minute `m` after 20:00
    /// the arm moved (0..=60, 255 = not worn), up to 11:00. The firmware's own once-a-second sleep
    /// routine decides when sleep began and ended, splits it in stages, stores the totals and logs
    /// the records; returns what it decided.
    pub fn sleep_night(&mut self, movement: &[u8]) -> Result<Sleep, Fault> {
        const TM: u32 = 0x4F_0040;
        const ROUTINE: u32 = 0x0602_9BF6;
        self.cpu.store(GUI + 1500, 1, 0).map_err(|m| self.cpu.fault(m))?; // routine not initialised
        for a in [1044, 1046, 1048] {
            self.cpu.store(CONFIG + a, 2, 0).map_err(|m| self.cpu.fault(m))?;
        }
        let from = self.log_write_ptr(LOG_SLEEP)?;
        for (m, &mv) in movement.iter().take(900).enumerate() {
            let k = self.cpu.host.clock;
            let mut tm = k.year.to_le_bytes().to_vec();
            tm.extend([k.month, k.day, ((20 + m / 60) % 24) as u8, (m % 60) as u8, 0, 0]);
            self.cpu.write(TM, &tm).map_err(|e| self.cpu.fault(e))?;
            for (a, v) in [(GUI + 69, if mv == 255 { 0 } else { mv }), (SYS + 6, (mv != 255) as u8)] {
                self.cpu.store(a, 1, v as u32).map_err(|e| self.cpu.fault(e))?;
            }
            self.cpu.call(ROUTINE, &[0, 0, 0, TM, 0])?;
        }
        let h = |w: &Watch, a: u32| w.cpu.h(CONFIG + a).unwrap_or(0) as u16;
        let to = self.log_write_ptr(LOG_SLEEP)?;
        let (mut stages, mut at) = (Vec::new(), from);
        while at < to {
            let b = self.cpu.host.ext[at as usize..at as usize + 7].to_vec();
            stages.push((u32::from_be_bytes([b[0], b[1], b[2], b[3]]), b[4]));
            at += 8;
        }
        Ok(Sleep {
            deep: h(self, 1044),
            light: h(self, 1046),
            total: h(self, 1048),
            asleep_at: h(self, 1200),
            awake_at: h(self, 1202),
            stages,
        })
    }

    /// Write position of a health log, as the firmware keeps it.
    fn log_write_ptr(&mut self, log: u32) -> Result<u32, Fault> {
        const OUT: u32 = 0x4F_0060;
        self.cpu.call(0x0600_45EA, &[OUT, log])?;
        Ok(self.get(OUT + 4))
    }

    /// The stress the firmware would report for a steady pulse: its own routine, fed 60 samples.
    pub fn stress_for(&mut self, hr: u8) -> Result<Option<u8>, Fault> {
        const OUT: u32 = 0x4F_0060;
        self.cpu.call(STRESS_RESET, &[])?;
        for _ in 0..60 {
            self.cpu.call(STRESS_SAMPLE, &[hr as u32, 95])?;
        }
        self.cpu.call(STRESS_RESULT, &[OUT])?;
        let (v, status) = (self.get(OUT), self.get(OUT + 4) as u8);
        self.cpu.call(STRESS_RESET, &[])?;
        Ok((status == 0).then_some(v as u8))
    }

    /// Inject a simulated 24-hour stress history (`0` = no sample, `1..=99` = stress) into `CONFIG`.
    pub fn set_stress_history(&mut self, hourly: &[u8; 24]) {
        let day = self.cpu.call(0x0600_029E, &[]).map(|ts| ts / 86_400).unwrap_or(0);
        self.put(CONFIG + 836, day);
        for (h, &v) in hourly.iter().enumerate() {
            let base = CONFIG + 644 + (h as u32) * 8;
            if v == 0 {
                self.put(base, 0);
                self.put(base + 4, 0);
            } else {
                let hi = v.saturating_add(5).min(99);
                let lo = v.saturating_sub(5).max(1);
                self.put(base, v as u32);
                let _ = self.cpu.store(base + 4, 2, 1);
                let _ = self.cpu.store(base + 6, 1, hi as u32);
                let _ = self.cpu.store(base + 7, 1, lo as u32);
            }
        }
    }

    /// Inject a simulated 24-hour heart rate `(min, max)` history into `CONFIG + 0x34E`.
    pub fn set_hr_history(&mut self, hourly: &[(u8, u8); 24]) {
        for (h, &(lo, hi)) in hourly.iter().enumerate() {
            let base = 0x15_83A6 + (h as u32) * 8;
            let _ = self.cpu.store(base, 1, hi as u32);
            let _ = self.cpu.store(base + 1, 1, lo as u32);
        }
    }

    /// Re-read the dial partition and select it (dial 7 is the downloaded one).
    pub fn use_custom_dial(&mut self) -> Result<(), Fault> {
        self.cpu.call(0x0605_51EC, &[])?;
        self.put(CONFIG + 334 * 4, 7);
        self.cpu.host.gpu.missing.clear(); // of the factory dial, no longer shown
        self.redraw()
    }

    pub fn screen_on(&self) -> bool {
        matches!(self.get(SYS + 72), 1..=3)
    }

    /// Force a frame.
    pub fn redraw(&mut self) -> Result<(), Fault> {
        self.cpu.call(0x0601_1A1C, &[]).map(|_| ())
    }
}

/// Assemble the external flash from what our files do contain.
///
/// * UI pack: every image of `packs` that matches a descriptor of `app` **exactly**, at the offset
///   `app` expects, under the pack version `config.dat` demands. Anything else stays erased and
///   shows up in [`Renderer::missing`].
/// * Font: the given pack (the Thunder's own font is not published).
pub fn external_flash(
    app: &[u8],
    config: &[(String, Vec<u8>)],
    packs: &[&UiPack],
    font: Option<&[u8]>,
) -> (Vec<u8>, RebuildReport) {
    let wants: Vec<_> = scan_external_descriptors(app).iter().map(|d| d.want()).collect();
    let ver = config.iter().find(|(n, _)| n == "ui_pack_version").map(|(_, v)| v.as_slice()).unwrap_or(b"");
    let ver = String::from_utf8_lossy(&ver[..ver.len().min(21)]).into_owned();
    let (v, build) = ver.split_once('_').unwrap_or(("", ""));
    let (pack, rep) = rebuild_for_firmware(&wants, packs, "G6_NEW_Kronos_T", v, build, true);
    let mut ext = vec![0xFF; 1 << 24];
    ext[EXT_UI..EXT_UI + pack.data.len()].copy_from_slice(&pack.data);
    if let Some(f) = font.filter(|f| EXT_FONT + f.len() <= EXT_DIAL) {
        ext[EXT_FONT..EXT_FONT + f.len()].copy_from_slice(f);
    }
    (ext, rep)
}
