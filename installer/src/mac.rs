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
/// What the user chose at the installation: the whole desktop, or single apps, each in a Windows window of its own
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Desktop, Apps }
impl Kind {
    pub fn of(dir: &Path) -> Kind { if std::fs::read_to_string(note(dir, "kind.txt")).is_ok_and(|s| s.trim() == "apps") { Kind::Apps } else { Kind::Desktop } }
    pub fn keep(self, dir: &Path) { let _ = std::fs::write(note(dir, "kind.txt"), if self == Kind::Apps { "apps\n" } else { "desktop\n" }); }
}
/// The mouse wheel: as on Windows (scroll.txt says windows), or as on a Mac, which is the other way round
pub fn scrolls_like_windows(dir: &Path) -> bool { std::fs::read_to_string(note(dir, "scroll.txt")).is_ok_and(|s| s.trim() == "windows") }
pub fn keep_scroll(dir: &Path, windows: bool) -> std::io::Result<()> { std::fs::write(note(dir, "scroll.txt"), if windows { "windows\n" } else { "mac\n" }) }
/// A Mac app: its bundle's path in macOS, and its name
#[derive(Clone, PartialEq, Debug)]
pub struct App { pub path: String, pub name: String, pub icon: PathBuf }
/// What one app does without: Stage Manager, notifications, Finder's thumbnails, the Services menu, Focus, login items, energy statistics, telemetry, remote control of media, remote services
const DOCK_ONLY: &[&str] = &["/System/Applications/Launchpad.app", "/System/Applications/Mission Control.app"];
const USER_OFF: &[&str] = &["com.apple.WindowManager.agent", "com.apple.notificationcenterui.agent", "com.apple.quicklook.ThumbnailsAgent", "com.apple.pbs", "com.apple.donotdisturbd", "com.apple.backgroundtaskmanagement.agent", "com.apple.mediaremoteagent"];
const SYSTEM_OFF: &[&str] = &["com.apple.backgroundtaskmanagementd", "com.apple.dasd", "com.apple.mediaremoted", "com.apple.remoted", "com.apple.AirPlayXPCHelper"];

impl App {
    pub fn at(path: &str) -> App { let p = path.trim_end_matches('/'); App { path: p.into(), name: p.rsplit('/').next().unwrap_or(p).trim_end_matches(".app").into(), icon: PathBuf::new() } }
}
/// One window of the list that xnuwin-winlist writes: its number, its layer (0: an app's), its program and that one's name
pub struct Win { pub id: i64, pub layer: i64, pub pid: i64, pub owner: String }

pub fn installed(dir: &Path) -> bool { note(dir, "installed.txt").exists() }

/// The user has clicked Agree on the agreement of the app that is opened now
pub static AGREED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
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
    fn list(&self) -> PathBuf { self.root().join(r"private\var\run\xnuwin-windows") }
    /// The windows on the Mac's screen, front to back
    pub fn windows(&self) -> Vec<Win> {
        let s = std::fs::read(self.list()).map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default();
        s.lines().filter_map(|l| { let v: Vec<&str> = l.splitn(8, ' ').collect(); let n = |i: usize| v.get(i)?.parse::<i64>().ok();
            Some(Win { id: n(0)?, layer: n(1)?, pid: n(6)?, owner: v.get(7)?.trim().to_string() }) }).collect()
    }
    /// The windows of apps, dialogs that stand alone too (layer 8: Xcode's agreement): not the menu bar's, nor what lies under or over them
    pub fn app_windows(&self) -> Vec<Win> { self.windows().into_iter().filter(|w| matches!(w.layer, 0 | 8) && w.owner != "Window Server").collect() }
    /// The app in front, if it has no window, only menus
    fn bare(&self) -> Option<i64> { self.windows().iter().find(|w| w.layer == -1).map(|w| w.pid) }
    /// What runs now: with single apps or with the desktop
    pub fn running_kind(&self) -> Kind { if self.root().join(r".xnuwin\single").exists() { Kind::Apps } else { Kind::Desktop } }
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

    /// Opens an app in the Mac that runs, as a click in the Dock would: one that is open already comes to the front
    pub fn open(&self, app: &App) -> R<()> {
        self.agree(app)?;
        let _ = std::fs::write(self.root().join(r".xnuwin\opening"), &app.name);           // the guard waits for its window
        match self.done(true, "open", &["/bin/launchctl", "asuser", "501", "/usr/bin/open", "-a", &app.path], 60) { Some(0) => Ok(()), r => Err(format!("{} could not be opened ({r:?}). What macOS said is in {}.", app.name, self.logs().join("open.log").display())) }
    }
    /// The Mac's apps with their icons (without the two that only tell the Dock to do something), written by a small program of ours in the Mac: the ones that came with macOS, and the user's own
    pub fn apps(&self, again: bool) -> Vec<App> {
        let d = self.root().join(r".xnuwin\apps");
        if again || !d.join("apps.txt").exists() {
            let _ = std::fs::copy(self.out().join("xnuwin-winlist"), self.root().join(r"Library\Xnuwin\xnuwin-winlist"));
            self.done(true, "apps", &["/Library/Xnuwin/xnuwin-winlist", if running(&self.out()).iter().any(|p| p.1.to_lowercase().starts_with("windowserver")) { "--apps" } else { "--apps-only" }, "/.xnuwin/apps", "/System/Applications", "/System/Applications/Utilities", "/Applications", &format!("/Users/{}/Applications", self.user)], 120);
            if !self.root().join(r".xnuwin\single").exists() && running(&self.out()).iter().all(|p| p.1.to_lowercase().starts_with("xnuwin")) { self.stop(); }   // the server it started
        }
        let mut v: Vec<App> = std::fs::read(d.join("apps.txt")).map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default().lines().filter_map(|l| {
            let (path, name) = l.split_once('\t')?; if DOCK_ONLY.contains(&path) { return None; } Some(App { path: path.into(), name: name.into(), icon: d.join(format!("{}.ico", crate::unpack::win_name(name))) }) }).collect();
        v.sort_by_key(|a| a.name.to_lowercase()); v
    }

    /// Puts an app of the user's own (.dmg, .zip, .xip, an .app folder) into the Mac's Applications folder, and into the list
    pub fn add(&self, file: &Path, say: Say) -> R<App> { let a = crate::unpack::add(self, file, say)?; say(0.99, format!("Making the icon of {}", a.name)); let r = if self.xcode(&a).is_some() { say(0.99, "Adding Xcode's own parts, about a minute".into()); self.parts(&a) } else { Ok(()) }; self.apps(true); r.map(|_| a) }
    /// Four packages of Apple's that Xcode has in it and asks for at its first start; put in here, since Apple's installer does not run in this Mac yet (session/xcode-parts.sh)
    fn parts(&self, app: &App) -> R<()> {
        let no = |why: String| { log(&format!("Xcode's parts: {why}")); format!("Xcode is installed, but some of its own parts could not be added, and it will ask for them. ({why})") }; let d = self.xcode(app).ok_or("no Xcode")?.join(r"Resources\Packages");
        if self.root().join(r"private\var\db\receipts\com.apple.pkg.XcodeSystemResources.plist").exists() { return Ok(()); }
        for p in ["CoreTypes", "MobileDevice", "MobileDeviceDevelopment", "XcodeSystemResources"] { crate::unpack::apples(&d.join(format!("{p}.pkg"))).map_err(|e| no(format!("{p}: {e}")))?; }
        let lib = self.root().join(r"Library\Xnuwin"); for s in ["xcode-parts.sh", "admin-user.sh"] { let f = self.dir.join(r"xnuwin\session").join(s); if f.exists() { let _ = std::fs::copy(f, lib.join(s)); } }      // (a Mac installed before there were these)
        if !self.runs() { self.done(true, "admin-user", &["/bin/sh", "/Library/Xnuwin/admin-user.sh"], 60); }
        match self.done(true, "xcode-parts", &["/bin/zsh", "/Library/Xnuwin/xcode-parts.sh", &app.path, "checked"], 900) { Some(0) => Ok(()), _ => Err(no(format!("what was said is in {}", self.logs().join("xcode-parts.log").display()))) }
    }
    /// Xcode's own command for Apple's agreement, if this app has one: its folder in the Mac
    fn xcode(&self, app: &App) -> Option<PathBuf> { let d = self.root().join(app.path.trim_start_matches('/').replace('/', "\\")).join("Contents"); d.join(r"Developer\usr\bin\xcodebuild").exists().then_some(d) }
    /// The agreement (a file of Xcode's) the user still has to accept. What was accepted is in Xcode's settings for the whole Mac, by the agreement's number
    pub fn agreement(&self, app: &App) -> Option<PathBuf> {
        let d = self.xcode(app)?.join("Resources"); let text = d.join(r"en.lproj\License.rtf"); if !text.exists() { return None; }
        let kept = std::fs::read(self.root().join(r"Library\Preferences\com.apple.dt.Xcode.plist")).unwrap_or_default(); let info = String::from_utf8_lossy(&std::fs::read(d.join("LicenseInfo.plist")).unwrap_or_default()).to_string();
        let number = info.split("<key>licenseID</key>").nth(1).and_then(|s| s.split("<string>").nth(1)?.split("</string>").next().map(|s| s.trim().to_string())).filter(|s| !s.is_empty()).unwrap_or("LicenseAgreedTo".into());
        if kept.windows(number.len()).any(|w| w == number.as_bytes()) { None } else { Some(text) }
    }
    /// Only after the user's own click on Agree (the drawer's window; `Mac.exe app PATH agreed`): Apple's command for it. macOS has to be up, or it does not keep the answer
    fn agree(&self, app: &App) -> R<()> {
        if !AGREED.swap(false, std::sync::atomic::Ordering::SeqCst) || self.agreement(app).is_none() { return Ok(()); } let _ = self.parts(app);
        // (one shell that stays until the end: a program that is replaced by another one ends with a number of the loader's own)
        let both = r#"export DEVELOPER_DIR="$1"; "$1/usr/bin/xcodebuild" -license accept; "$1/usr/bin/xcodebuild" -license check; r=$?; exit $r"#;
        let r = self.done(true, "licence", &["/bin/sh", "-c", both, "sh", &format!("{}/Contents/Developer", app.path)], 300);
        if r == Some(0) { Ok(()) } else { Err(format!("Xcode did not keep the agreement. What it said is in {}.", self.logs().join("licence.log").display())) }
    }

    /// Starts it and waits for Finder's window, or for the app's (`app`: only that app, no desktop). Once more from the start if macOS's window server ended on the way.
    pub fn start(&self, app: Option<&App>, say: Say) -> R<()> {
        let t = std::time::Instant::now();
        for _ in 0..3 {
            if !self.once(app, say)? {
                log(&format!("{} is there after {:.1} s", app.map_or("the desktop", |a| &a.name), t.elapsed().as_secs_f64()));
                let _ = std::fs::write(self.root().join(r".xnuwin\started"), "1\n"); return Ok(());
            }
            self.stop(); nap(500); say(0.02, "Starting once more".into());
        }
        Err(format!("macOS did not reach its desktop in three starts. What it said is in {}.", self.logs().display()))
    }
    fn once(&self, app: Option<&App>, say: Say) -> R<bool> {
        let (root, out, logs) = (self.root(), self.out(), self.logs());
        if self.runs() { return Err("The Mac is running already.".into()); }
        let step = |f: f64, s: &str| say(f, s.to_string());
        let first = self.first();
        // the last start's output is kept, for when one goes wrong
        let old = logs.join("before"); let _ = std::fs::remove_dir_all(&old); let _ = std::fs::create_dir_all(&old);
        for f in std::fs::read_dir(&logs).into_iter().flatten().flatten() { let n = f.file_name(); let s = n.to_string_lossy().to_string();
            if f.path().is_file() && s != "install.log" && s != "start.log" { let _ = std::fs::rename(f.path(), old.join(n)); } }
        let list = self.list(); let _ = std::fs::remove_file(&list);
        self.services(app.is_some())?;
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
        let mut server = hidden(&out.join("xnuwin-server.exe"), &root, &logs, "server");
        // single apps: each Mac window a Windows window, on a screen as large as Windows' own
        if app.is_some() { server.env("XNUWIN_SEAMLESS", &list).env_remove("XNUWIN_DISPLAY_MODE"); } else { server.env_remove("XNUWIN_SEAMLESS").env("XNUWIN_DISPLAY_MODE", mode.trim()); }
        server.env("XNUWIN_SCROLL", if scrolls_like_windows(&self.dir) { "windows" } else { "mac" });
        server.arg("--root").arg(&root)
            .env("XNUWIN_ROOT", &root).env("XNUWIN_DISPLAY_BEHIND", "1").env("XNUWIN_DISPLAY_ICON", self.dir.join("Mac.exe")).spawn().map_err(|e| format!("The Mac's server could not start: {e}"))?;
        step(0.05, "Preparing Apple's libraries");
        self.done(false, "first", &["/usr/bin/true"], 300);        // waits while the server prepares the shared cache
        if cancelled() { return Err("cancelled".into()); }
        step(0.2, "Starting macOS");
        self.run(true, "launchd", &["--pid", "1", "/sbin/launchd"]).env("XNUWIN_SPAWN_STDERR", &spawn).spawn().map_err(|e| format!("macOS could not start: {e}"))?;
        let ping = out.join("svcping"); let ping = ping.to_string_lossy();
        let mut up = false;
        for i in 0..400 {
            nap(300); if cancelled() { return Err("cancelled".into()); }
            step(0.2 + 0.3 * (i as f64 / 180.0).min(1.0), "Starting macOS");
            let o = self.run(true, "ping", &[&ping, "com.apple.windowserver", "0", "2000"]).stdout(Stdio::null()).stderr(Stdio::piped()).output();   // it answers on stderr
            if o.is_ok_and(|o| String::from_utf8_lossy(&o.stderr).contains(": reply")) { up = true; break; }
            if !self.runs() { break; }
        }
        if !up { return Err(format!("macOS did not come up. What it said is in {}.", logs.display())); }
        // the first start: the system keychain, as Apple's installer makes it; trustd gave up waiting for it, so that one again
        let chain = root.join(r"Library\Keychains\System.keychain");
        if !chain.exists() {
            step(0.6, "Making the system's keychain");
            self.done(true, "keychain", &["/usr/sbin/systemkeychain", "-vfcC"], 120);
            if chain.exists() { let _ = self.run(true, "trust", &["/bin/launchctl", "kickstart", "-k", "system/com.apple.trustd"]).spawn(); }
            else { log("no system keychain: HTTPS will fail"); }
        }
        for f in ["xnuwin-winlist", "xnuwin-session"] { let _ = std::fs::copy(out.join(f), root.join(r"Library\Xnuwin").join(f)); }      // both always belong to this loader
        let _ = self.run(true, "winlist", &["/Library/Xnuwin/xnuwin-winlist"]).spawn();
        if let Some(a) = app { if AGREED.load(std::sync::atomic::Ordering::SeqCst) { step(0.6, "Telling Xcode that you agree"); self.agree(a)?; } }
        step(0.6, "Logging in");
        self.run(true, "session", &["/Library/Xnuwin/xnuwin-session", &self.user, app.map_or("--", |a| &a.path)]).spawn().map_err(|e| format!("The login could not start: {e}"))?;
        if app.is_none() { let _ = self.run(true, "agents", &["/bin/sh", "/Library/Xnuwin/desktop-agents.sh"]).spawn(); }
        // Finder opens no window by itself: asked for one, as a click in the Dock would (it answers once it has started up)
        let bare = std::cell::Cell::new(None::<std::time::Instant>);        // an app that has only menus, no window: there too, after a while
        let window = || if app.is_some() { !self.app_windows().is_empty() || { if self.bare().is_none() { bare.set(None); false } else { if bare.get().is_none() { bare.set(Some(std::time::Instant::now())); } bare.get().unwrap().elapsed().as_secs() >= 8 } } } else { std::fs::read(&list).is_ok_and(|b| String::from_utf8_lossy(&b).lines().any(|l| l.trim_end().ends_with(" Finder"))) };
        let mut ask: Option<std::process::Child> = None; let mut asked = None::<std::time::Instant>;
        let finder = || std::fs::read(self.logs().join("session.log")).is_ok_and(|t| String::from_utf8_lossy(&t).contains("session: Finder is pid "));       // the login has started it
        let server = || running(&out).into_iter().find(|p| p.1.starts_with("WindowServer")).map(|p| p.0);
        let (ws, t) = (server(), std::time::Instant::now()); let mut there = false; let mut full = None::<std::time::Instant>; let mut ended = false; let mut dead = 0;
        for i in 0.. {
            if window() { there = true; break; }
            let s = t.elapsed().as_secs(); if s > if first { 2400 } else { 600 } { break; }
            nap(200); if cancelled() { return Err("cancelled".into()); }
            if !self.runs() { return Err("The Mac stopped while it started.".into()); }
            full = if low_memory(50) { full.or(Some(std::time::Instant::now())) } else { None };                                  // nothing left for 30 s: it would hang for good
            if i % 5 == 4 { ended = server() != ws; }                  // (Windows takes long to list its programs)
            if full.is_some_and(|t| ended || t.elapsed().as_secs() >= 30) {
                log("Windows ran out of memory during the start"); self.stop();
                return Err("Windows ran out of memory while the Mac started. Close other programs and start it again. If that does not help: let Windows choose the size of its page file, and keep 20 GB free on that drive.".into());
            }
            if ended { log("macOS's window server ended"); return Ok(true); }       // the login went with it
            // the app was started and its program is not there any more, looked at twice: it crashed, no window will come
            if let Some(a) = app { if i % 20 == 19 { if let Some(pid) = self.opened(a) {
                dead = if pid == 0 || self.run(true, "alive", &["/bin/kill", "-0", &pid.to_string()]).status().is_ok_and(|s| !s.success()) { dead + 1 } else { 0 };
                if dead >= if pid == 0 { 6 } else { 2 } { log(&format!("{} ended before it had a window", a.name)); self.stop(); return Err(format!("{} closed by itself while it opened. What it said is in {}.", a.name, spawn.display())); }
            } } }
            if let Some(a) = app { step(0.6 + 0.38 * (1.0 - (-(s as f64) / if first { 60.0 } else { 8.0 }).exp()), &format!("Opening {}", a.name)); }
            else if first { step(0.6 + 0.38 * (1.0 - (-(s as f64) / 200.0).exp()), if s > 40 { "macOS lists all its apps, only this first time" } else { "Opening the desktop" }); }
            else { step(0.6 + 0.3 * (s as f64 / 60.0).min(1.0), "Opening the desktop"); }
            if app.is_none() && asked.is_none_or(|t| t.elapsed().as_secs() >= 5) && finder() && ask.as_mut().is_none_or(|a| !matches!(a.try_wait(), Ok(None))) {
                asked = Some(std::time::Instant::now());
                ask = self.run(false, "reopen", &["/usr/bin/osascript", "-e", "tell application \"Finder\" to reopen", "-e", "tell application \"Finder\" to activate"]).spawn().ok();
            }
        }
        if !there { return Err(format!("{} did not open. What macOS said is in {}.", app.map_or("The desktop", |a| &a.name), logs.display())); }
        say(1.0, "Ready".into());
        Ok(false)
    }

    /// The program the login started for this app (0: none yet), from what the login says
    fn opened(&self, app: &App) -> Option<i64> {
        let s = String::from_utf8_lossy(&std::fs::read(self.logs().join("session.log")).ok()?).to_string();
        s.split(&format!("session: opened {}: ", app.path)).nth(1)?.split("(pid ").nth(1)?.split(')').next()?.parse().ok()
    }

    /// The jobs of launchd for this start: with single apps, what only the desktop needs stays off
    fn services(&self, single: bool) -> R<()> {
        let k = self.root().join(".xnuwin"); let mark = k.join("single");
        if single { std::fs::write(&mark, "1\n").map_err(|e| e.to_string())?; } else { let _ = std::fs::remove_file(&mark); }
        let _ = std::fs::write(k.join("boot-services"), if single { "" } else { "com.apple.WindowManager.agent\ncom.apple.Dock.agent\ncom.apple.wallpaper.agent\n" });
        // launchd's list of jobs that are off. What was put there for the single apps is kept in a file, so that the desktop gets just those back
        let (note, db) = (k.join("single-off"), self.root().join(r"private\var\db\com.apple.xpc.launchd"));
        let ours = std::fs::read_to_string(&note).unwrap_or_default(); let mut added = String::new();
        for (file, jobs) in [("disabled.plist", SYSTEM_OFF), ("disabled.501.plist", USER_OFF)] {
            let f = db.join(file); let Ok(mut s) = std::fs::read_to_string(&f) else { continue }; let was = s.clone();
            for l in ours.lines().filter_map(|l| l.strip_prefix(file)?.strip_prefix(' ')) { s = s.replace(&format!("\t<key>{l}</key>\n\t<true/>\n"), ""); }
            if single { if let Some(end) = s.rfind("</dict>") { let mut more = String::new();
                for l in jobs.iter().filter(|l| !s.contains(&format!("<key>{l}</key>"))) { more += &format!("\t<key>{l}</key>\n\t<true/>\n"); added += &format!("{file} {l}\n"); }
                s.insert_str(end, &more); } }
            if s != was { std::fs::write(&f, s).map_err(|e| format!("{}: {e}", f.display()))?; }
        }
        std::fs::write(&note, added).map_err(|e| e.to_string())
    }
    /// macOS's list of its apps, made at the first start (minutes), is on the disk. That comes only a minute or more after the first window;
    /// stopped before it, the next start makes the list again. Until then each list is only a copy of its first half
    pub fn listed(&self) -> bool {
        let size = |d: &Path, all: bool| std::fs::read_dir(d).into_iter().flatten().flatten().find(|e| { let n = e.file_name().to_string_lossy().into_owned(); n.ends_with(".csstore") && n.starts_with("com.apple") == all }).and_then(|e| std::fs::metadata(e.path()).ok()).map(|m| m.len());
        let v: Vec<bool> = std::fs::read_dir(self.root().join(r"private\var\folders\zz")).into_iter().flatten().flatten().map(|e| e.path().join(r"0\com.apple.LaunchServices.dv")).filter(|d| d.exists()).map(|d| size(&d, true).is_some() && size(&d, true) != size(&d, false)).collect();
        v.len() > 1 && v.iter().all(|x| *x)
    }
    /// With single apps: stays until the last one has no window left, then stops the Mac. An app whose windows are all closed ends too, as Windows programs do.
    pub fn guard_apps(&self) -> Option<String> {
        let (opening, mut had, mut none) = (self.root().join(r".xnuwin\opening"), std::collections::HashMap::<i64, u32>::new(), 0);
        let mut windowed = std::collections::HashSet::<i64>::new(); let mut deaf = std::collections::HashMap::<i64, u32>::new(); let mut icons = false; let mut turn = 0u32;
        loop {
            nap(500);
            turn += 1; if turn % 4 == 1 { let p = running(&self.out()); if !["xnuwin-server", "xnuwin-display"].iter().all(|n| p.iter().any(|p| p.1.to_lowercase().starts_with(n))) { self.stop(); return None; } }      // (every two seconds: Windows takes long to list its programs)
            let v = self.app_windows();
            if !v.is_empty() && !icons { icons = true; if self.apps(false).iter().any(|a| !a.icon.exists()) { nap(5000); self.apps(true); } }     // icons that only a running macOS can draw
            for w in v.iter().filter(|w| w.layer == 0) { had.insert(w.pid, 0); windowed.insert(w.pid); }      // (a program that only asked something is not ended after it)
            let bare = self.bare().filter(|p| !windowed.contains(p)).is_some();       // an app that never had one stays: its menus are its window
            let gone: Vec<i64> = had.iter_mut().filter_map(|(p, n)| { if v.iter().any(|w| w.pid == *p) { return None; } *n += 1; (*n == 10).then_some(*p) }).collect();
            for p in gone {      // hidden, it still has its windows: then they are shown again; one that does not answer is asked three times
                let r = self.done(true, "quit", &["/Library/Xnuwin/xnuwin-winlist", "--quit", &p.to_string()], 20);
                if r == Some(0) { had.remove(&p); log(&format!("program {p} has no window left: ended")); }
                else if r == Some(1) { had.insert(p, 0); }
                else { let n = deaf.entry(p).or_insert(0); *n += 1; if *n < 3 { had.insert(p, 0); } else { had.remove(&p); log(&format!("program {p} does not answer: ended")); let _ = self.run(true, "kill", &["/bin/kill", &p.to_string()]).spawn(); } }
            }
            let soon = std::fs::metadata(&opening).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() < 60));
            if (bare || !v.is_empty()) && soon { let _ = std::fs::remove_file(&opening); }
            none = if v.is_empty() && !bare && !soon && had.is_empty() { none + 1 } else { 0 };
            if none >= 8 && (none >= 360 || self.listed()) { log("the last app was closed"); self.stop(); let _ = std::fs::remove_file(self.root().join(r".xnuwin\single")); return None; }
            if low_memory(20) { log("Windows was running out of memory"); self.stop(); return Some("The Mac apps were stopped because Windows was running out of memory. Close some programs and open them again.".into()); }
        }
    }

    /// Stays while the Mac runs: stops all of it when its window was closed, or before Windows runs out of memory
    pub fn guard(&self) -> Option<String> {
        let (mut without, mut turn) = (0, 0u32);
        loop {
            nap(2000);
            // the drawer's icons that only a running macOS can draw (Books, Calendar): once, when the desktop has settled, so that the drawer has them before it first opens
            turn += 1; if turn == 15 && (!self.root().join(r".xnuwin\apps\apps.txt").exists() || self.apps(false).iter().any(|a| !a.icon.exists())) { self.apps(true); }
            let v = running(&self.out());
            if !v.iter().any(|p| p.1.to_lowercase().starts_with("xnuwin-server")) { self.stop(); return None; }
            without = if v.iter().any(|p| p.1.to_lowercase().starts_with("xnuwin-display")) { 0 } else { without + 1 };
            if without >= 3 { log("its window was closed"); self.stop(); return None; }
            if low_memory(20) {      // (Windows enlarges its page file before that)
                log("Windows was running out of memory"); self.stop();
                return Some("The Mac was stopped because Windows was running out of memory. Close some programs and start it again.".into());
            }
        }
    }
}

// Less than one part in so many of the memory Windows can promise is left (3 GB is always enough)
fn low_memory(part: u64) -> bool {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() && m.ullAvailPageFile < (m.ullTotalPageFile / part).min(3 << 30)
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
