// Small things from Windows: text, the log, checksums, drives, running our programs and finding them again
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW, GetVolumePathNameW};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;

pub type R<T> = Result<T, String>;
pub fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
pub fn last(what: &str) -> String { format!("{what} ({})", std::io::Error::last_os_error()) }
pub fn nap(ms: u64) { std::thread::sleep(std::time::Duration::from_millis(ms)) }

static CANCEL: AtomicBool = AtomicBool::new(false);
pub fn cancelled() -> bool { CANCEL.load(Relaxed) }
pub fn cancel(on: bool) { CANCEL.store(on, Relaxed) }

static LOG: Mutex<Option<PathBuf>> = Mutex::new(None);
pub fn log_to(p: PathBuf) { *LOG.lock().unwrap() = Some(p) }
pub fn log_file() -> Option<PathBuf> { LOG.lock().unwrap().clone() }
pub fn log(s: &str) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let line = format!("{:02}:{:02}:{:02} {s}\r\n", t.wHour, t.wMinute, t.wSecond);
    if let Some(p) = &*LOG.lock().unwrap() { if let Ok(mut f) = std::fs::File::options().append(true).create(true).open(p) { let _ = f.write_all(line.as_bytes()); } }
}

pub fn sha256(b: &[u8]) -> [u8; 32] { let mut o = [0; 32]; unsafe { let _ = BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, b, &mut o); } o }

pub struct Drive { pub free: u64, pub total: u64, pub ntfs: bool }
fn volume(p: &Path) -> Option<Vec<u16>> {
    let mut q = p.to_path_buf(); while !q.exists() { if !q.pop() { return None; } }
    let (n, mut b) = (wide(&q.to_string_lossy()), vec![0u16; 512]);
    unsafe { GetVolumePathNameW(PCWSTR(n.as_ptr()), &mut b).ok()? }; Some(b)
}
pub fn drive(p: &Path) -> Option<Drive> {
    let v = volume(p)?; let (mut free, mut total, mut fs) = (0, 0, [0u16; 32]);
    unsafe {
        GetDiskFreeSpaceExW(PCWSTR(v.as_ptr()), Some(&mut free), Some(&mut total), None).ok()?;
        let _ = GetVolumeInformationW(PCWSTR(v.as_ptr()), None, None, None, None, Some(&mut fs));
    }
    Some(Drive { free, total, ntfs: String::from_utf16_lossy(&fs).starts_with("NTFS") })
}
/// The fixed NTFS drive to propose: Windows' own if it has room, else the one with the most
pub fn best_drive(need: u64) -> String {
    let own = std::env::var("SystemDrive").unwrap_or("C:".into());
    let room = |d: &str| drive(Path::new(&format!("{d}\\"))).filter(|x| x.ntfs).map(|x| x.free).unwrap_or(0);
    if room(&own) >= need { return own; }
    let bits = unsafe { GetLogicalDrives() };
    (0..26).filter(|i| bits >> i & 1 == 1).map(|i| format!("{}:", (b'A' + i as u8) as char))
        .filter(|d| { let w = wide(&format!("{d}\\")); unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) == 3 } }).max_by_key(|d| room(d)).unwrap_or(own)
}

// ---- programs ----
fn out(p: &Path) -> Stdio { std::fs::File::create(p).map(Stdio::from).unwrap_or_else(|_| Stdio::null()) }
/// A program without a window, its output into logs\NAME.out and NAME.log
pub fn hidden(exe: &Path, dir: &Path, logs: &Path, name: &str) -> Command {
    let mut c = Command::new(exe);
    c.current_dir(dir).stdin(Stdio::null()).stdout(out(&logs.join(format!("{name}.out")))).stderr(out(&logs.join(format!("{name}.log")))).creation_flags(CREATE_NO_WINDOW.0);
    c
}
/// Waits for it; false: its time was over (it is ended), or it failed, or the user cancelled
pub fn wait(c: &mut Child, seconds: u64, each: &dyn Fn()) -> Option<i32> {
    let t = std::time::Instant::now();
    loop {
        if let Ok(Some(s)) = c.try_wait() { return s.code(); }
        if cancelled() || t.elapsed().as_secs() > seconds { let _ = c.kill(); let _ = c.wait(); return None; }
        each(); nap(100);
    }
}
fn image(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut b, mut n) = ([0u16; 1024], 1024u32);
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n);
        let _ = CloseHandle(h); r.ok()?; Some(String::from_utf16_lossy(&b[..n as usize]))
    }
}
/// The processes whose program lies in this folder: (pid, name)
pub fn running(dir: &Path) -> Vec<(u32, String)> {
    // asked several times a second while the Mac runs: each program's path is looked up once (900 of them took a third of a processor)
    static SEEN: std::sync::Mutex<Option<std::collections::HashMap<(u32, u32, String), String>>> = std::sync::Mutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner()); let old = seen.take().unwrap_or_default(); let mut now = std::collections::HashMap::with_capacity(old.len() + 16);
    let want = format!("{}\\", dir.to_string_lossy().trim_end_matches('\\')).to_lowercase(); let mut v = Vec::new();
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return v };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(s, &mut e).is_ok();
        while ok {
            let n = String::from_utf16_lossy(&e.szExeFile[..e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0)]);
            let key = (e.th32ProcessID, e.th32ParentProcessID, n);
            if let Some(p) = old.get(&key).cloned().or_else(|| image(key.0).map(|p| p.to_lowercase())) {
                if p.starts_with(&want) && (key.2.to_lowercase().starts_with("xnuwin") || p.contains("\\out\\run\\")) { v.push((key.0, key.2.clone())); }
                now.insert(key, p);
            }
            ok = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
    }
    *seen = Some(now); v
}
/// The processor time a process has used, in seconds
pub fn used(pid: u32) -> f64 { unsafe {
    let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return 0.0 };
    let (mut a, mut b, mut k, mut u) = Default::default(); let _ = GetProcessTimes(h, &mut a, &mut b, &mut k, &mut u); let _ = CloseHandle(h);
    [k, u].iter().map(|t: &FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 1e7).sum()
} }
/// 75 -> "1:15"
pub fn clock(s: u64) -> String { format!("{}:{:02}", s / 60, s % 60) }

/// What is going on, line by line, each with its time ("Show details", and the log): the steps, the Mac's programs as they start,
/// and every 15 seconds which of them works most, so that a long wait does not look like a stop
pub static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());
pub struct Watch { t: std::time::Instant, key: String, seen: std::collections::HashSet<String>, time: std::collections::HashMap<u32, f64>, at: u64 }
impl Watch {
    pub fn new() -> Watch { LINES.lock().unwrap().clear(); Watch { t: std::time::Instant::now(), key: String::new(), seen: Default::default(), time: Default::default(), at: 0 } }
    pub fn seconds(&self) -> u64 { self.t.elapsed().as_secs() }
    fn put(&self, s: String) { log(&s); LINES.lock().unwrap().push(format!("{:>6}  {s}", clock(self.t.elapsed().as_secs()))); }
    pub fn look(&mut self, step: &str, out: &Path) {
        let key: String = step.chars().filter(|c| !c.is_ascii_digit()).collect();
        if key != self.key { self.key = key; if !step.is_empty() { self.put(step.into()); } }
        let mac: Vec<_> = running(out).into_iter().filter(|p| !p.1.to_lowercase().starts_with("xnuwin")).collect();
        let new: Vec<String> = mac.iter().map(|p| p.1.trim_end_matches(".exe").to_string()).filter(|n| self.seen.insert(n.clone())).collect();
        if !new.is_empty() { self.put(format!("  started: {}", new.join(", "))); }
        let s = self.t.elapsed().as_secs();
        if s >= self.at + 15 {
            let now: std::collections::HashMap<u32, f64> = mac.iter().map(|p| (p.0, used(p.0))).collect();
            let most = mac.iter().filter_map(|p| Some((now[&p.0] - self.time.get(&p.0)?, &p.1))).max_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((d, n)) = most { if d / (s - self.at) as f64 > 0.3 { self.put(format!("  {} programs run; {} works most", mac.len(), n.trim_end_matches(".exe"))); } }
            self.time = now; self.at = s;
        }
    }
}
pub fn end_all(dir: &Path) -> bool {
    for _ in 0..40 {
        let v = running(dir); if v.is_empty() { return true; }
        for (p, _) in v { unsafe { if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, p) { let _ = TerminateProcess(h, 1); let _ = CloseHandle(h); } } }
        nap(250);
    }
    false
}
