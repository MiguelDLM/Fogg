//! Direct Linux L2CAP ATT transport (AF_BLUETOOTH, CID 4).
//!
//! BlueZ's `Device1.Connect()` picks BR/EDR on dual-mode watches that share one public MAC
//! between Classic Audio/SPP and BLE GATT, leaving GATT services unresolved. Opening an
//! L2CAP ATT socket directly connects over LE without touching system Bluetooth settings.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use uuid::Uuid;

use crate::{rcsp, sma};

const AF_BLUETOOTH: libc::sa_family_t = 31;
const BTPROTO_L2CAP: libc::c_int = 0;
const ATT_CID: u16 = 4;
const BDADDR_LE_PUBLIC: u8 = 1;
const BDADDR_LE_RANDOM: u8 = 2;

const ATT_OP_ERROR: u8 = 0x01;
const ATT_OP_MTU_REQ: u8 = 0x02;
const ATT_OP_MTU_RSP: u8 = 0x03;
const ATT_OP_FIND_INFO_REQ: u8 = 0x04;
const ATT_OP_FIND_INFO_RSP: u8 = 0x05;
const ATT_OP_READ_BY_TYPE_REQ: u8 = 0x08;
const ATT_OP_READ_BY_TYPE_RSP: u8 = 0x09;
const ATT_OP_WRITE_REQ: u8 = 0x12;
const ATT_OP_WRITE_RSP: u8 = 0x13;
const ATT_OP_NOTIFY: u8 = 0x1B;
const ATT_OP_INDICATE: u8 = 0x1D;
const ATT_OP_CONFIRM: u8 = 0x1E;
const ATT_OP_WRITE_CMD: u8 = 0x52;

const WANT_MTU: u16 = 517;

#[repr(C)]
struct SockAddrL2 {
    l2_family: libc::sa_family_t,
    l2_psm: u16,
    l2_bdaddr: [u8; 6],
    l2_cid: u16,
    l2_bdaddr_type: u8,
}

fn parse_mac(s: &str) -> Result<[u8; 6], String> {
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() != 6 {
        return Err(format!("MAC no válida: {s}"));
    }
    let mut b = [0u8; 6];
    for (i, p) in parts.iter().enumerate() {
        b[5 - i] = u8::from_str_radix(p, 16).map_err(|_| format!("MAC no válida: {s}"))?;
    }
    Ok(b)
}

fn uuid16(u: u16) -> Uuid {
    Uuid::from_u128(((u as u128) << 96) | 0x0000_0000_0000_1000_8000_0080_5f9b_34fb)
}

fn connect_fd(bdaddr: [u8; 6], addr_type: u8, timeout: Duration) -> Result<OwnedFd, String> {
    let raw = unsafe { libc::socket(AF_BLUETOOTH as libc::c_int, libc::SOCK_SEQPACKET | libc::SOCK_NONBLOCK, BTPROTO_L2CAP) };
    if raw < 0 {
        return Err(format!("socket L2CAP: {}", io::Error::last_os_error()));
    }
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };

    let local = SockAddrL2 {
        l2_family: AF_BLUETOOTH,
        l2_psm: 0,
        l2_bdaddr: [0; 6],
        l2_cid: ATT_CID.to_le(),
        l2_bdaddr_type: BDADDR_LE_PUBLIC,
    };
    let rc = unsafe {
        libc::bind(
            fd.as_raw_fd(),
            (&local as *const SockAddrL2).cast::<libc::sockaddr>(),
            std::mem::size_of::<SockAddrL2>() as libc::socklen_t,
        )
    };
    if rc < 0 {
        return Err(format!("bind L2CAP: {}", io::Error::last_os_error()));
    }

    let remote = SockAddrL2 {
        l2_family: AF_BLUETOOTH,
        l2_psm: 0,
        l2_bdaddr: bdaddr,
        l2_cid: ATT_CID.to_le(),
        l2_bdaddr_type: addr_type,
    };
    let rc = unsafe {
        libc::connect(
            fd.as_raw_fd(),
            (&remote as *const SockAddrL2).cast::<libc::sockaddr>(),
            std::mem::size_of::<SockAddrL2>() as libc::socklen_t,
        )
    };
    if rc < 0 {
        let err = io::Error::last_os_error();
        if err.raw_os_error() != Some(libc::EINPROGRESS) {
            return Err(format!("connect L2CAP: {err}"));
        }
        let mut pfd = libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLOUT, revents: 0 };
        let n = unsafe { libc::poll(&mut pfd, 1, timeout.as_millis() as libc::c_int) };
        if n == 0 {
            return Err("tiempo agotado conectando por BLE".into());
        }
        if n < 0 {
            return Err(format!("poll L2CAP: {}", io::Error::last_os_error()));
        }
        let mut so_err: libc::c_int = 0;
        let mut len = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
        unsafe {
            libc::getsockopt(
                fd.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_ERROR,
                (&mut so_err as *mut libc::c_int).cast(),
                &mut len,
            );
        }
        if so_err != 0 {
            return Err(format!("connect L2CAP: {}", io::Error::from_raw_os_error(so_err)));
        }
    }
    Ok(fd)
}

fn send_pkt(fd: &OwnedFd, pkt: &[u8]) -> Result<(), String> {
    let n = unsafe { libc::send(fd.as_raw_fd(), pkt.as_ptr().cast(), pkt.len(), libc::MSG_NOSIGNAL) };
    if n < 0 {
        return Err(format!("send ATT: {}", io::Error::last_os_error()));
    }
    Ok(())
}

fn recv_pkt(fd: &OwnedFd, timeout: Duration) -> Result<Vec<u8>, String> {
    let mut pfd = libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    let n = unsafe { libc::poll(&mut pfd, 1, timeout.as_millis() as libc::c_int) };
    if n == 0 {
        return Err("sin respuesta ATT".into());
    }
    if n < 0 {
        return Err(format!("poll ATT: {}", io::Error::last_os_error()));
    }
    let mut buf = vec![0u8; 600];
    let got = unsafe { libc::recv(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len(), 0) };
    if got <= 0 {
        return Err("desconectado".into());
    }
    buf.truncate(got as usize);
    Ok(buf)
}

/// Send an ATT request and wait for its matching response (or ATT_OP_ERROR).
fn att_exchange(fd: &OwnedFd, req: &[u8], expect_op: u8, mtu: u16) -> Result<Vec<u8>, String> {
    send_pkt(fd, req)?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("tiempo agotado esperando respuesta ATT".into());
        }
        let pkt = recv_pkt(fd, left)?;
        if pkt.is_empty() {
            continue;
        }
        match pkt[0] {
            op if op == expect_op || op == ATT_OP_ERROR => return Ok(pkt),
            ATT_OP_MTU_REQ if pkt.len() >= 3 => {
                let _ = send_pkt(fd, &[ATT_OP_MTU_RSP, mtu as u8, (mtu >> 8) as u8]);
            }
            ATT_OP_INDICATE => {
                let _ = send_pkt(fd, &[ATT_OP_CONFIRM]);
            }
            _ => {}
        }
    }
}

struct CharDecl {
    decl_handle: u16,
    val_handle: u16,
    uuid: Uuid,
}

fn discover_chars(fd: &OwnedFd, mtu: u16) -> Result<Vec<CharDecl>, String> {
    let mut out = Vec::new();
    let mut start: u16 = 0x0001;
    loop {
        let req = [
            ATT_OP_READ_BY_TYPE_REQ,
            start as u8,
            (start >> 8) as u8,
            0xFF,
            0xFF,
            0x03,
            0x28,
        ];
        let rsp = att_exchange(fd, &req, ATT_OP_READ_BY_TYPE_RSP, mtu)?;
        if rsp[0] == ATT_OP_ERROR || rsp.len() < 2 {
            break;
        }
        let step = rsp[1] as usize;
        if step < 7 || rsp.len() < 2 + step {
            break;
        }
        let mut last = start;
        for chunk in rsp[2..].chunks_exact(step) {
            let decl_handle = u16::from_le_bytes([chunk[0], chunk[1]]);
            let val_handle = u16::from_le_bytes([chunk[3], chunk[4]]);
            let uuid = if step == 7 {
                uuid16(u16::from_le_bytes([chunk[5], chunk[6]]))
            } else if step == 21 {
                let mut b = [0u8; 16];
                for i in 0..16 {
                    b[15 - i] = chunk[5 + i];
                }
                Uuid::from_bytes(b)
            } else {
                continue;
            };
            last = decl_handle;
            out.push(CharDecl { decl_handle, val_handle, uuid });
        }
        if last == 0xFFFF {
            break;
        }
        start = last + 1;
    }
    Ok(out)
}

fn find_cccd(fd: &OwnedFd, start: u16, end: u16, mtu: u16) -> Result<Option<u16>, String> {
    if start > end {
        return Ok(None);
    }
    let req = [
        ATT_OP_FIND_INFO_REQ,
        start as u8,
        (start >> 8) as u8,
        end as u8,
        (end >> 8) as u8,
    ];
    let rsp = att_exchange(fd, &req, ATT_OP_FIND_INFO_RSP, mtu)?;
    if rsp[0] != ATT_OP_FIND_INFO_RSP || rsp.len() < 2 {
        return Ok(None);
    }
    if rsp[1] == 1 {
        for chunk in rsp[2..].chunks_exact(4) {
            let h = u16::from_le_bytes([chunk[0], chunk[1]]);
            let u = u16::from_le_bytes([chunk[2], chunk[3]]);
            if u == 0x2902 {
                return Ok(Some(h));
            }
        }
    }
    Ok(None)
}

pub struct L2capLink {
    fd: Arc<OwnedFd>,
    pub sma_w: Option<u16>,
    pub rcsp_w: Option<u16>,
    pub chunk: usize,
}

impl L2capLink {
    pub fn write_without_response(&self, handle: u16, data: &[u8]) -> Result<(), String> {
        let mut pkt = Vec::with_capacity(3 + data.len());
        pkt.push(ATT_OP_WRITE_CMD);
        pkt.push(handle as u8);
        pkt.push((handle >> 8) as u8);
        pkt.extend_from_slice(data);
        send_pkt(&self.fd, &pkt)
    }

    pub fn close(&self) {
        unsafe {
            libc::shutdown(self.fd.as_raw_fd(), libc::SHUT_RDWR);
        }
    }
}

pub async fn connect(
    address: &str,
) -> Result<(L2capLink, UnboundedReceiver<Vec<u8>>, UnboundedReceiver<Vec<u8>>), String> {
    let addr = address.to_string();
    tokio::task::spawn_blocking(move || connect_sync(&addr))
        .await
        .map_err(|e| e.to_string())?
}

fn connect_sync(
    address: &str,
) -> Result<(L2capLink, UnboundedReceiver<Vec<u8>>, UnboundedReceiver<Vec<u8>>), String> {
    let bdaddr = parse_mac(address)?;
    let fd = connect_fd(bdaddr, BDADDR_LE_PUBLIC, Duration::from_secs(10))
        .or_else(|_| {
            std::thread::sleep(Duration::from_millis(1500));
            connect_fd(bdaddr, BDADDR_LE_PUBLIC, Duration::from_secs(10))
        })
        .or_else(|_| connect_fd(bdaddr, BDADDR_LE_RANDOM, Duration::from_secs(6)))?;

    // Exchange MTU.
    let mut mtu: u16 = 23;
    if let Ok(rsp) = att_exchange(
        &fd,
        &[ATT_OP_MTU_REQ, WANT_MTU as u8, (WANT_MTU >> 8) as u8],
        ATT_OP_MTU_RSP,
        WANT_MTU,
    ) {
        if rsp.len() >= 3 && rsp[0] == ATT_OP_MTU_RSP {
            let server = u16::from_le_bytes([rsp[1], rsp[2]]);
            mtu = server.min(WANT_MTU).max(23);
        }
    }

    let chars = discover_chars(&fd, mtu)?;
    let find = |u: Uuid| chars.iter().position(|c| c.uuid == u);
    let sma_w = find(sma::WRITE).map(|i| chars[i].val_handle);
    let rcsp_w = find(rcsp::WRITE).map(|i| chars[i].val_handle);
    let sma_ni = find(sma::NOTIFY);
    let rcsp_ni = find(rcsp::NOTIFY);
    if sma_ni.is_none() && rcsp_ni.is_none() {
        return Err("ni el servicio del reloj (6E400001) ni el de JieLi (AE00)".into());
    }

    let mut subscribe = |idx: usize| -> Result<u16, String> {
        let vh = chars[idx].val_handle;
        let end = chars
            .get(idx + 1)
            .map(|n| n.decl_handle.saturating_sub(1))
            .unwrap_or_else(|| vh.saturating_add(4));
        let cccd = find_cccd(&fd, vh + 1, end, mtu)?.unwrap_or(vh + 1);
        let rsp = att_exchange(&fd, &[ATT_OP_WRITE_REQ, cccd as u8, (cccd >> 8) as u8, 0x01, 0x00], ATT_OP_WRITE_RSP, mtu)?;
        if rsp[0] == ATT_OP_ERROR {
            return Err(format!("no se pudo suscribir al handle {cccd:#x}"));
        }
        Ok(vh)
    };

    let sma_nh = sma_ni.map(&mut subscribe).transpose()?;
    let rcsp_nh = rcsp_ni.map(&mut subscribe).transpose()?;

    let fd = Arc::new(fd);
    let rfd = Arc::clone(&fd);
    let (ts, sma_rx) = unbounded_channel();
    let (tr, rcsp_rx) = unbounded_channel();

    std::thread::spawn(move || {
        loop {
            let pkt = match recv_pkt(&rfd, Duration::from_secs(60)) {
                Ok(p) => p,
                Err(e) if e == "sin respuesta ATT" => continue,
                Err(_) => break,
            };
            if pkt.is_empty() {
                continue;
            }
            match pkt[0] {
                ATT_OP_NOTIFY | ATT_OP_INDICATE if pkt.len() >= 3 => {
                    if pkt[0] == ATT_OP_INDICATE {
                        let _ = send_pkt(&rfd, &[ATT_OP_CONFIRM]);
                    }
                    let h = u16::from_le_bytes([pkt[1], pkt[2]]);
                    let data = pkt[3..].to_vec();
                    if Some(h) == sma_nh {
                        if ts.send(data).is_err() {
                            break;
                        }
                    } else if Some(h) == rcsp_nh {
                        if tr.send(data).is_err() {
                            break;
                        }
                    }
                }
                ATT_OP_MTU_REQ if pkt.len() >= 3 => {
                    let _ = send_pkt(&rfd, &[ATT_OP_MTU_RSP, mtu as u8, (mtu >> 8) as u8]);
                }
                _ => {}
            }
        }
    });

    let chunk = (mtu as usize).saturating_sub(3).max(20);
    Ok((L2capLink { fd, sma_w, rcsp_w, chunk }, sma_rx, rcsp_rx))
}
