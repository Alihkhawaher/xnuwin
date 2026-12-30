// The Mac in its folder:   DIR\Mac.exe   DIR\xnuwin (our programs)   DIR\root (macOS; what this program notes is in its .xnuwin)   DIR\logs
// Starting it: the server (it opens the window), launchd as process 1, the login, the desktop's agents, Finder's window.
use crate::win::*;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

#[derive(Clone)]
pub struct Mac { pub dir: PathBuf, pub user: String }
pub type Say<'a> = &'a dyn Fn(f64, String);

/// The three small files this program keeps: account.txt, installed.txt, window.txt. Nothing lies loose beside Mac.exe;
/// version 0.2.0 had them there, those are moved in.
pub fn note(dir: &Path, name: &str) -> PathBuf {
    let (new, old) = (dir.join(r"root\.xnuwin").join(name), dir.join(name));
    if old.exists() && new.parent().is_some_and(Path::exists) { if new.exists() { let _ = std::fs::remove_file(&old); } else { let _ = std::fs::rename(&old, &new); } }
    new
}
pub fn installed(dir: &Path) -> bool { note(dir, "installed.txt").exists() }

impl Mac {
    pub fn at(dir: &Path) -> Mac {
        let dir = std::fs::canonicalize(dir).map(|p| PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\"))).unwrap_or(dir.into());
        // the account: Windows' user name in the letters macOS allows, kept from the installation
        let kept = std::fs::read_to_string(note(&dir, "account.txt")).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let user = kept.unwrap_or_else(|| {
            let u: String = std::env::var("USERNAME").unwrap_or_default().to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(*c)).collect();
            let u = u.trim_start_matches(|c: char| !c.is_ascii_lowercase()).to_string();
            if u.is_empty() || ["root", "daemon", "nobody", "admin", "shared", "guest"].contains(&u.as_str()) { "mac".into() } else { u }
        });
        Mac { dir, user }
    }
    pub fn root(&self) -> PathBuf { self.dir.join("root") }
    pub fn out(&self) -> PathBuf { self.dir.join(r"xnuwin\out") }
    pub fn logs(&self) -> PathBuf { self.dir.join("logs") }
    pub fn installed(&self) -> bool { installed(&self.dir) }
    pub fn runs(&self) -> bool { running(&self.out()).iter().any(|p| p.1.to_lowercase().starts_with("xnuwin-server")) }

    /// A macOS program (root: as root), its output in the logs
    pub fn run(&self, root: bool, name: &str, args: &[&str]) -> Command {
        let mut c = hidden(&self.out().join("xnuwin.exe"), &self.root(), &self.logs(), name);
        c.arg("--root").arg(self.root()).args(args);
        if root { c.env("XNUWIN_UID", "0"); }
        c
    }
    /// ... waited for: its exit code
    pub fn done(&self, root: bool, name: &str, args: &[&str], seconds: u64) -> Option<i32> {
        let r = self.run(root, name, args).spawn().ok().and_then(|mut c| wait(&mut c, seconds, &|| {}));
        log(&format!("{name}: {r:?}")); r
    }

    pub fn stop(&self) -> bool { let r = end_all(&self.out()); log(if r { "stopped" } else { "some programs did not stop" }); r }

    /// Before its first complete start: macOS still has to list its apps
    pub fn first(&self) -> bool { !self.root().join(r".xnuwin\started").exists() }

    /// Starts it and waits for Finder's window. Once more from the start if macOS's window server ended on the way.
    pub fn start(&self, say: Say) -> R<()> {
        let t = std::time::Instant::now();
        for _ in 0..3 {
            if !self.once(say)? {
                log(&format!("the desktop is there after {} s", t.elapsed().as_secs()));
                let _ = std::fs::write(self.root().join(r".xnuwin\started"), "1\n"); return Ok(());
            }
            self.stop(); nap(500); say(0.02, "Starting once more".into());
        }
        Err(format!("macOS did not reach its desktop in three starts. What it said is in {}.", self.logs().display()))
    }
    fn once(&self, say: Say) -> R<bool> {
        let (root, out, logs) = (self.root(), self.out(), self.logs());
        if self.runs() { return Err("The Mac is running already.".into()); }
        let step = |f: f64, s: &str| say(f, s.to_string());
        let first = self.first();
        // the last start's output is kept, for when one goes wrong
        let old = logs.join("before"); let _ = std::fs::remove_dir_all(&old); let _ = std::fs::create_dir_all(&old);
        for f in std::fs::read_dir(&logs).into_iter().flatten().flatten() { let n = f.file_name(); let s = n.to_string_lossy().to_string();
            if f.path().is_file() && s != "install.log" && s != "start.log" { let _ = std::fs::rename(f.path(), old.join(n)); } }
        let list = root.join(r"private\var\run\xnuwin-windows"); let _ = std::fs::remove_file(&list);
        step(0.02, "Starting");
        let spawn = logs.join("spawn"); if std::fs::rename(&spawn, old.join("spawn")).is_err() { let _ = std::fs::remove_dir_all(&spawn); }
        std::fs::create_dir_all(&spawn).map_err(|e| format!("{}: {e}", spawn.display()))?;
        let dns = name_servers();
        if !dns.is_empty() {
            let f = root.join(r"private\etc\resolv.conf"); let _ = std::fs::remove_file(root.join(r"private\etc\resolv.conf.xnuwin-link"));
            let _ = std::fs::write(f, dns.iter().map(|d| format!("nameserver {d}\n")).collect::<String>());
        }
        // the server, then launchd
        let mode = std::fs::read_to_string(note(&self.dir, "window.txt")).unwrap_or("fit".into());
        hidden(&out.join("xnuwin-server.exe"), &root, &logs, "server").arg("--root").arg(&root)
            .env("XNUWIN_ROOT", &root).env("XNUWIN_DISPLAY_MODE", mode.trim()).env("XNUWIN_DISPLAY_BEHIND", "1").env("XNUWIN_DISPLAY_ICON", self.dir.join("Mac.exe")).spawn().map_err(|e| format!("The Mac's server could not start: {e}"))?;
        nap(2000);
        step(0.05, "Preparing Apple's libraries");
        self.done(false, "first", &["/usr/bin/true"], 300);        // waits while the server prepares the shared cache
        if cancelled() { return Err("cancelled".into()); }
        step(0.2, "Starting macOS");
        self.run(true, "launchd", &["--pid", "1", "/sbin/launchd"]).env("XNUWIN_SPAWN_STDERR", &spawn).spawn().map_err(|e| format!("macOS could not start: {e}"))?;
        let ping = out.join("svcping"); let ping = ping.to_string_lossy();
        let mut up = false;
        for i in 0..120 {
            nap(1000); if cancelled() { return Err("cancelled".into()); }
            step(0.2 + 0.3 * (i as f64 / 60.0).min(1.0), "Starting macOS");
            let o = self.run(true, "ping", &[&ping, "com.apple.windowserver", "0", "2000"]).stdout(Stdio::null()).stderr(Stdio::piped()).output();   // it answers on stderr
            if o.is_ok_and(|o| String::from_utf8_lossy(&o.stderr).contains(": reply")) { up = true; break; }
            if !self.runs() { break; }
        }
        if !up { return Err(format!("macOS did not come up. What it said is in {}.", logs.display())); }
        nap(3000);
        // the first start: the system keychain, as Apple's installer makes it; trustd gave up waiting for it, so that one again
        let chain = root.join(r"Library\Keychains\System.keychain");
        if !chain.exists() {
            step(0.6, "Making the system's keychain");
            self.done(true, "keychain", &["/usr/sbin/systemkeychain", "-vfcC"], 120);
            if chain.exists() { let _ = self.run(true, "trust", &["/bin/launchctl", "kickstart", "-k", "system/com.apple.trustd"]).spawn(); }
            else { log("no system keychain: HTTPS will fail"); }
        }
        let _ = std::fs::copy(out.join("xnuwin-winlist"), root.join(r"Library\Xnuwin\xnuwin-winlist"));
        let _ = self.run(true, "winlist", &["/Library/Xnuwin/xnuwin-winlist"]).spawn();
        step(0.6, "Logging in");
        self.run(true, "session", &["/Library/Xnuwin/xnuwin-session", &self.user, "--"]).spawn().map_err(|e| format!("The login could not start: {e}"))?;
        let _ = self.run(true, "agents", &["/bin/sh", "/Library/Xnuwin/desktop-agents.sh"]).spawn();
        // Finder opens no window by itself: asked for one, as a click in the Dock would (it answers once it has started up)
        let window = || std::fs::read(&list).is_ok_and(|b| String::from_utf8_lossy(&b).lines().any(|l| l.trim_end().ends_with(" Finder")));
        let mut ask: Option<std::process::Child> = None;
        let server = || running(&out).into_iter().find(|p| p.1.starts_with("WindowServer")).map(|p| p.0);
        let (ws, t) = (server(), std::time::Instant::now()); let mut there = false;
        for i in 0.. {
            if window() { there = true; break; }
            let s = t.elapsed().as_secs(); if s > if first { 2400 } else { 600 } { break; }
            nap(1000); if cancelled() { return Err("cancelled".into()); }
            if !self.runs() { return Err("The Mac stopped while it started.".into()); }
            if server() != ws { log("macOS's window server ended"); return Ok(true); }       // the login went with it
            if first { step(0.6 + 0.38 * (1.0 - (-(s as f64) / 200.0).exp()), if s > 40 { "macOS lists all its apps, only this first time" } else { "Opening the desktop" }); }
            else { step(0.6 + 0.3 * (s as f64 / 60.0).min(1.0), "Opening the desktop"); }
            if i % 10 == 9 && ask.as_mut().is_none_or(|a| !matches!(a.try_wait(), Ok(None))) {
                ask = self.run(false, "reopen", &["/usr/bin/osascript", "-e", "tell application \"Finder\" to reopen", "-e", "tell application \"Finder\" to activate"]).spawn().ok();
            }
        }
        if !there { return Err(format!("The desktop did not open. What macOS said is in {}.", logs.display())); }
        say(1.0, "Ready".into());
        Ok(false)
    }

    /// Stays while the Mac runs: stops all of it when its window was closed, or before Windows runs out of memory
    pub fn guard(&self) -> Option<String> {
        let mut without = 0;
        loop {
            nap(2000);
            let v = running(&self.out());
            if !v.iter().any(|p| p.1.to_lowercase().starts_with("xnuwin-server")) { self.stop(); return None; }
            without = if v.iter().any(|p| p.1.to_lowercase().starts_with("xnuwin-display")) { 0 } else { without + 1 };
            if without >= 3 { log("its window was closed"); self.stop(); return None; }
            let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
            if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() && m.ullAvailPageFile < (m.ullTotalPageFile / 20).min(3 << 30) {      // (Windows enlarges its page file before that)
                log("Windows was running out of memory"); self.stop();
                return Some("The Mac was stopped because Windows was running out of memory. Close some programs and start it again.".into());
            }
        }
    }
}

pub fn zone() -> String { windows::Globalization::Calendar::new().and_then(|c| c.GetTimeZone()).map(|z| z.to_string()).unwrap_or_default() }

// The name servers of the connection Windows uses for the internet
fn name_servers() -> Vec<Ipv4Addr> {
    unsafe {
        let mut best = 0u32;
        if GetBestInterface(u32::from_ne_bytes([1, 1, 1, 1]), &mut best) != 0 { return vec![]; }
        let mut n = 64 * 1024u32; let mut b = vec![0u64; n as usize / 8]; let first = b.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
        if GetAdaptersAddresses(AF_INET.0 as u32, GAA_FLAG_SKIP_UNICAST | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST, None, Some(first), &mut n) != 0 { return vec![]; }
        let (mut a, mut v) = (first as *const IP_ADAPTER_ADDRESSES_LH, Vec::new());
        while let Some(x) = a.as_ref() {
            if x.Anonymous1.Anonymous.IfIndex == best {
                let mut d = x.FirstDnsServerAddress as *const IP_ADAPTER_DNS_SERVER_ADDRESS_XP;
                while let Some(y) = d.as_ref() {
                    if let Some(s) = (y.Address.lpSockaddr as *const SOCKADDR_IN).as_ref() { if s.sin_family == AF_INET { v.push(Ipv4Addr::from(s.sin_addr.S_un.S_addr.to_ne_bytes())); } }
                    d = y.Next;
                }
            }
            a = x.Next;
        }
        v
    }
}
