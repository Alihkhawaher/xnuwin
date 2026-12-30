// macOS from Apple: the pieces of its system zip we need (plan.bin), over several connections, each checked against its SHA-256.
// The zip is a sparse file: what we leave out takes no room. A run that stopped goes on: pieces already there and right are kept.
use crate::win::*;
use std::fs::File;
use std::os::windows::fs::FileExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::System::Ioctl::{FSCTL_SET_SPARSE};
use windows::Win32::System::IO::DeviceIoControl;

static PLAN: &[u8] = include_bytes!("../plan.bin");
struct Piece { zip: u64, pkg: u64, len: usize, sha: [u8; 32] }
pub struct Plan { url: String, pkg_size: u64, image_at: u64, zip_size: u64, image_size: u64, pieces: Vec<Piece> }
fn u32at(b: &[u8], o: usize) -> u32 { u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) }
fn u64at(b: &[u8], o: usize) -> u64 { u64::from_le_bytes(b[o..o + 8].try_into().unwrap()) }
pub fn plan() -> Plan {
    let (n, ul) = (u32at(PLAN, 0) as usize, u32at(PLAN, 4) as usize);
    let pieces = (0..n).map(|i| { let o = 40 + ul + 52 * i; Piece { zip: u64at(PLAN, o), pkg: u64at(PLAN, o + 8), len: u32at(PLAN, o + 16) as usize, sha: PLAN[o + 20..o + 52].try_into().unwrap() } }).collect();
    Plan { url: String::from_utf8_lossy(&PLAN[40..40 + ul]).into(), pkg_size: u64at(PLAN, 8), image_at: u64at(PLAN, 16), zip_size: u64at(PLAN, 24), image_size: u64at(PLAN, 32), pieces }
}
impl Plan {
    pub fn bytes(&self) -> u64 { self.pieces.iter().map(|p| p.len as u64).sum() }
    /// Is this file Apple's package of the version we need (or the image in it)?
    pub fn fits(&self, f: &Path) -> bool { let n = std::fs::metadata(f).map(|m| m.len()).unwrap_or(0); n == self.pkg_size || n == self.image_size }
}

struct Net { session: usize, host: usize, path: Vec<u16>, secure: bool }
impl Net {
    fn open(url: &str) -> R<Net> {
        let secure = url.starts_with("https://");
        let rest = url.split_once("://").ok_or("bad address")?.1;
        let (host, path) = rest.split_at(rest.find('/').ok_or("bad address")?);
        let (host, port) = match host.split_once(':') { Some((h, p)) => (h, p.parse().map_err(|_| "bad port")?), None => (host, if secure { 443u16 } else { 80 }) };
        unsafe {
            let s = WinHttpOpen(w!("curl/8"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
            if s.is_null() { return Err(last("The internet connection could not be opened")); }
            let _ = WinHttpSetTimeouts(s, 15000, 15000, 30000, 30000);
            let host = wide(host);
            let c = WinHttpConnect(s, PCWSTR(host.as_ptr()), port, 0);
            if c.is_null() { return Err(last("Apple's server could not be reached")); }
            Ok(Net { session: s as usize, host: c as usize, path: wide(path), secure })
        }
    }
    fn range(&self, at: u64, buf: &mut [u8], got: &AtomicU64) -> R<()> {
        unsafe {
            let q = WinHttpOpenRequest(self.host as _, w!("GET"), PCWSTR(self.path.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), if self.secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) });
            if q.is_null() { return Err(last("request")); }
            let r = (|| {
                let h = wide(&format!("Range: bytes={}-{}", at, at + buf.len() as u64 - 1));
                WinHttpSendRequest(q, Some(&h[..h.len() - 1]), None, 0, 0, 0).map_err(|e| e.to_string())?;
                WinHttpReceiveResponse(q, std::ptr::null_mut()).map_err(|e| e.to_string())?;
                let (mut code, mut n) = (0u32, 4u32);
                WinHttpQueryHeaders(q, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut code as *mut u32 as _), &mut n, std::ptr::null_mut()).map_err(|e| e.to_string())?;
                if code == 404 || code == 403 || code == 410 { return Err(format!("GONE {code}")); }
                if code != 206 { return Err(format!("Apple's server answered {code}")); }
                let mut o = 0;
                while o < buf.len() {
                    if cancelled() { return Err("cancelled".into()); }
                    let mut n = 0u32;
                    WinHttpReadData(q, buf[o..].as_mut_ptr() as _, (buf.len() - o).min(1 << 17) as u32, &mut n).map_err(|e| e.to_string())?;
                    if n == 0 { return Err("the connection ended early".into()); }
                    o += n as usize; got.fetch_add(n as u64, Relaxed);
                }
                Ok(())
            })();
            let _ = WinHttpCloseHandle(q);
            r
        }
    }
}
impl Drop for Net { fn drop(&mut self) { unsafe { let _ = WinHttpCloseHandle(self.host as _); let _ = WinHttpCloseHandle(self.session as _); } } }

fn sparse(f: &File) -> bool { let mut n = 0; unsafe { DeviceIoControl(HANDLE(f.as_raw_handle()), FSCTL_SET_SPARSE, None, 0, None, 0, Some(&mut n), None).is_ok() } }
fn read_at(f: &File, at: u64, b: &mut [u8]) -> std::io::Result<()> {
    let mut o = 0;
    while o < b.len() { let n = f.seek_read(&mut b[o..], at + o as u64)?; if n == 0 { return Err(std::io::ErrorKind::UnexpectedEof.into()); } o += n; }
    Ok(())
}
fn write_at(f: &File, at: u64, b: &[u8]) -> std::io::Result<()> { let mut o = 0; while o < b.len() { o += f.seek_write(&b[o..], at + o as u64)?; } Ok(()) }

/// The zip at `to`; from a package that is here already (`from`), else from Apple (or `url`, for tests)
pub fn zip(to: &Path, from: Option<&Path>, url: Option<&str>, say: &dyn Fn(f64, String)) -> R<()> {
    let p = plan();
    let f = File::options().read(true).write(true).create(true).truncate(false).open(to).map_err(|e| format!("{} could not be made: {e}", to.display()))?;
    sparse(&f);
    let old = f.metadata().map(|m| m.len()).unwrap_or(0);
    if old != p.zip_size { f.set_len(p.zip_size).map_err(|e| format!("No room for {}: {e}", to.display()))?; }
    let (next, bad): (AtomicUsize, Mutex<Option<String>>) = (AtomicUsize::new(0), Mutex::new(None));
    let total = p.bytes();
    // what an earlier run left
    let todo = Mutex::new(Vec::new());
    if old == p.zip_size {
        let seen = AtomicU64::new(0);
        std::thread::scope(|s| {
            let ws: Vec<_> = (0..4).map(|_| s.spawn(|| {
                let mut b = vec![0u8; 8 << 20];
                loop {
                    let i = next.fetch_add(1, Relaxed); if i >= p.pieces.len() || cancelled() { break; }
                    let q = &p.pieces[i]; let b = &mut b[..q.len];
                    if read_at(&f, q.zip, b).is_err() || sha256(b) != q.sha { todo.lock().unwrap().push(i); }
                    seen.fetch_add(q.len as u64, Relaxed);
                }
            })).collect();
            while ws.iter().any(|w| !w.is_finished()) { say(seen.load(Relaxed) as f64 / total as f64, "Checking what is here already".into()); nap(200); }
        });
        if cancelled() { return Err("cancelled".into()); }
        todo.lock().unwrap().sort_unstable();
    } else { *todo.lock().unwrap() = (0..p.pieces.len()).collect(); }
    let todo = todo.into_inner().unwrap();
    let need: u64 = todo.iter().map(|&i| p.pieces[i].len as u64).sum();
    if need == 0 { return Ok(()); }
    let local = match from { Some(x) => Some((File::open(x).map_err(|e| format!("{} could not be opened: {e}", x.display()))?, if std::fs::metadata(x).map(|m| m.len()).unwrap_or(0) == p.pkg_size { 0 } else { p.image_at })), None => None };
    let net = if local.is_none() { Some(Net::open(url.unwrap_or(&p.url))?) } else { None };
    let (got, good) = (AtomicU64::new(0), AtomicU64::new(0));
    next.store(0, Relaxed);
    let work = || {
        let mut b = vec![0u8; 8 << 20];
        loop {
            let i = next.fetch_add(1, Relaxed); if i >= todo.len() { break; }
            let q = &p.pieces[todo[i]]; let b = &mut b[..q.len];
            let (mut tries, mut why) = (0, String::new());
            loop {
                if cancelled() || bad.lock().unwrap().is_some() { return; }
                let before = AtomicU64::new(0);
                let r = match (&local, &net) {
                    (Some((l, off)), _) => read_at(l, q.pkg - off, b).map_err(|e| e.to_string()).map(|_| { got.fetch_add(q.len as u64, Relaxed); }),
                    (_, Some(n)) => { let r = n.range(q.pkg, b, &before); got.fetch_add(before.load(Relaxed), Relaxed); r }
                    _ => unreachable!(),
                };
                match r {
                    Ok(()) if sha256(b) == q.sha => { if let Err(e) = write_at(&f, q.zip, b) { *bad.lock().unwrap() = Some(format!("Writing failed: {e}. Is the disk full?")); return; } good.fetch_add(q.len as u64, Relaxed); break; }
                    Ok(()) => { why = "a piece came damaged".into(); if local.is_some() { tries = 99; why = "this file is damaged, or not Apple's macOS 15.8.3".into(); } }
                    Err(e) if e.starts_with("GONE") => { *bad.lock().unwrap() = Some(e); return; }
                    Err(e) => why = e,
                }
                tries += 1; log(&format!("piece {} (try {tries}): {why}", todo[i]));
                if tries > 12 { *bad.lock().unwrap() = Some(if local.is_some() { format!("macOS could not be read: {why}.") } else { format!("The download from Apple stopped: {why}. Check the internet connection and try again: it goes on where it stopped.") }); return; }
                for _ in 0..10 * tries.min(10) { if cancelled() { return; } nap(100); }
            }
        }
    };
    std::thread::scope(|s| {
        let ws: Vec<_> = (0..if local.is_some() { 3 } else { 8 }).map(|_| s.spawn(&work)).collect();
        let (mut hist, start) = (std::collections::VecDeque::new(), Instant::now());
        while ws.iter().any(|w| !w.is_finished()) {
            let (g, now) = (got.load(Relaxed), Instant::now());
            hist.push_back((now, g)); while hist.len() > 2 && now - hist[0].0 > Duration::from_secs(15) { hist.pop_front(); }
            let speed = (g - hist[0].1) as f64 / (now - hist[0].0).as_secs_f64().max(0.5);
            let done = total - need + good.load(Relaxed);
            let left = if speed > 1e4 && start.elapsed().as_secs() > 5 { format!(", {}", about((total - done) as f64 / speed)) } else { String::new() };
            say(done as f64 / total as f64, format!("{:.1} of {:.1} GB, {:.0} MB/s{left}", done as f64 / 1e9, total as f64 / 1e9, speed / 1e6));
            nap(250);
        }
    });
    if cancelled() { return Err("cancelled".into()); }
    if let Some(e) = bad.into_inner().unwrap() { return Err(e); }
    f.sync_all().map_err(|e| e.to_string())
}
fn about(s: f64) -> String { if s < 90.0 { "about a minute left".into() } else if s < 5400.0 { format!("about {:.0} minutes left", s / 60.0) } else { format!("about {:.1} hours left", s / 3600.0) } }
