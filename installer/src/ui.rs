// The window: one page asks where, one shows the progress, one says how it ended. Windows' own controls in the look of a Mac (look.rs), sharp on every screen.
use crate::{alert, get, look, links::{desktop, folder, link, drawer_close, made, start as start_menu, DRAWER}, mac::{App, Kind, Mac}, steps, win::*};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const TITLE: PCWSTR = w!("macOS on this PC");
#[derive(Clone, Copy, PartialEq, Debug)]
enum Page { Ask, Work, Done, Failed }
#[derive(Default, Clone)]
struct Now { head: String, part: f64, detail: String, time: u64, end: Option<Result<(), String>> }
static NOW: Mutex<Option<Now>> = Mutex::new(None);
static FROM: Mutex<Option<PathBuf>> = Mutex::new(None);

struct Ui { page: Page, dpi: u32, big: HFONT, text: HFONT, small: HFONT, pic: HICON, rows: [HICON; 2], job: Job, dir: PathBuf, open: bool, shown: usize, icons: (bool, bool), scroll: bool }        // icons: for Mac.exe, for Mac Apps.exe; scroll: as on Windows
#[derive(Clone, Copy, PartialEq)]
enum Job { Install, Start, Remove, Open }
// the controls' numbers
const HEAD: i32 = 1; const BODY: i32 = 2; const PATHBOX: i32 = 3; const BROWSE: i32 = 4; const ROOMLINE: i32 = 5; const NOTE: i32 = 6; const GO: i32 = 7;
const SS_NOPREFIX: u32 = 0x80;
const BAR: i32 = 8; const DETAIL: i32 = 9; const LEAVE: i32 = 10; const HAVE: i32 = 11; const LINESBOX: i32 = 12; const MORE: i32 = 13;
const ONLYAPPS: i32 = 16; const DESKTOP: i32 = 17; const SCROLL: i32 = 18;
static WHERE: Mutex<PathBuf> = Mutex::new(PathBuf::new());             // the installation's folder
static APP: Mutex<Option<App>> = Mutex::new(None);                    // Job::Open: this app

fn ui(h: HWND) -> &'static mut Ui { unsafe { &mut *(GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Ui) } }
fn item(h: HWND, n: i32) -> HWND { unsafe { GetDlgItem(Some(h), n).unwrap_or_default() } }
fn text(h: HWND, n: i32, s: &str) { unsafe { if get_text(h, n) != s { let _ = SetWindowTextW(item(h, n), &HSTRING::from(s)); let _ = InvalidateRect(Some(item(h, n)), None, true); } } }
fn get_text(h: HWND, n: i32) -> String { unsafe { let mut b = [0u16; 2048]; let l = GetWindowTextW(item(h, n), &mut b); String::from_utf16_lossy(&b[..l as usize]) } }
// the questions and messages
fn not_it(h: HWND) { alert::tell(Some(h), "This is another file", "Please choose the InstallAssistant.pkg of macOS 15.8.3."); }
fn stopped(what: &str, e: &str) { alert::tell(None, what, e); }
fn may_close(apps: &[String]) -> bool { alert::ask(None, "Close the open Mac apps?", &format!("{} open. Single apps close when the whole Mac starts, so save your work in them first.", match apps { [a] => format!("{a} is"), [a @ .., z] => format!("{} and {z} are", a.join(", ")), [] => "Some are".into() }), "Start the Mac", Some("Cancel"), false) }
fn may_remove(dir: &Path) -> bool { alert::ask(None, &format!("Remove the Mac in {}?", dir.display()), "macOS and all the files you made in it are deleted. This cannot be undone.", "Remove", Some("Cancel"), true) }
static SHOWN: Mutex<Option<String>> = Mutex::new(None);               // --show: only looked at
fn only_shown() -> bool { SHOWN.lock().unwrap().is_some() }
fn gb(n: u64) -> String { format!("{:.0} GB", n as f64 / 1e9) }

// ---- where ----
/// The folder typed or chosen: made absolute; one with other things in it gets a folder Mac inside
fn target(s: &str) -> PathBuf {
    let mut p = PathBuf::from(s.trim().trim_matches('"'));
    let ours = p.join("Mac.exe").exists() || p.join(r"root\.setup").exists();
    if !ours && (p.parent().is_none() || std::fs::read_dir(&p).is_ok_and(|mut d| d.next().is_some())) { p.push("Mac"); }
    p
}
/// Does it fit there? What to say, and whether it may start
fn judge(s: &str) -> (String, bool) {
    let p = target(s);
    if !p.is_absolute() { return ("Type a whole folder name, such as C:\\Mac.".into(), false); }
    if !p.to_string_lossy().is_ascii() { return ("Please choose a folder with plain English letters in its name.".into(), false); }
    if p.to_string_lossy().len() > 60 { return ("Please choose a shorter folder name.".into(), false); }
    let Some(d) = drive(&p) else { return ("This drive cannot be used.".into(), false) };
    if !d.ntfs { return ("This drive is not formatted as NTFS. Please choose another one.".into(), false); }
    if crate::mac::installed(&p) { return (format!("There is a Mac in {} already. Installing updates it; your files in it stay.", p.display()), true); }
    let need = steps::needs(&p);        // (an installation that was stopped goes on)
    if d.free < need { return (format!("Not enough room: it needs {} free while it installs, and this drive has {}.", gb(need), gb(d.free)), false); }
    if need < steps::ROOM { return (format!("The installation in {} was not finished. Install goes on where it stopped.", p.display()), true); }
    (format!("It goes into {}. It needs {} while it installs and keeps {}. Free there: {}.", p.display(), gb(steps::ROOM), gb(steps::KEEPS), gb(d.free)), true)
}
fn pick_folder(h: HWND) -> Option<String> { unsafe {
    let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
    d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?; d.Show(Some(h)).ok()?;
    let p: PWSTR = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?; let s = p.to_string().ok(); CoTaskMemFree(Some(p.0 as _)); s
} }
fn pick_package(h: HWND) -> Option<PathBuf> { unsafe {
    let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
    d.SetFileTypes(&[Common::COMDLG_FILTERSPEC { pszName: w!("Apple's installer (InstallAssistant.pkg)"), pszSpec: w!("*.pkg;*.dmg") }]).ok()?; d.Show(Some(h)).ok()?;
    let p: PWSTR = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?; let s = p.to_string().ok(); CoTaskMemFree(Some(p.0 as _)); s.map(PathBuf::from)
} }

// ---- shortcuts, and Windows' list of programs ----
/// The icons for Mac.exe and for the drawer, on the desktop and in the Start menu, as chosen
fn links(icons: (bool, bool)) -> Vec<(PathBuf, &'static str)> {
    let mut v = Vec::new();
    for d in [desktop(), start_menu()].into_iter().flatten() { if icons.0 { v.push((d.join("Mac.lnk"), "start")); } if icons.1 { v.push((d.join(DRAWER), "")); } }
    if let Some(d) = start_menu() { v.push((d.join("Stop the Mac.lnk"), "stop")); }
    v
}
const UNINSTALL: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\XnuwinMac");
pub fn register(dir: &Path, icons: (bool, bool)) { unsafe {
    if only_shown() { return; }
    let exe = dir.join("Mac.exe");
    for (l, what) in links(icons) { link(&l, &if what.is_empty() { dir.join("Mac Apps.exe") } else { exe.clone() }, what, match what { "start" => "macOS in a window", "" => "Mac apps, each in a window of its own", _ => "Stops the Mac" }, None); }
    if std::env::var_os("XNUWIN_SHORTCUTS").is_some() { return; }       // (a test: Windows' list of programs stays as it is)
    let mut k = HKEY::default();
    if RegCreateKeyExW(HKEY_CURRENT_USER, UNINSTALL, None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut k, None).is_ok() {
        let e = exe.display();
        for (n, v) in [("DisplayName", "Mac (xnuwin)".to_string()), ("DisplayVersion", env!("CARGO_PKG_VERSION").into()), ("DisplayIcon", e.to_string()), ("InstallLocation", dir.display().to_string()), ("UninstallString", format!("\"{e}\" uninstall"))] {
            let b: Vec<u8> = wide(&v).iter().flat_map(|c| c.to_le_bytes()).collect(); let _ = RegSetValueExW(k, &HSTRING::from(n), None, REG_SZ, Some(&b));
        }
        for (n, v) in [("NoModify", 1u32), ("NoRepair", 1), ("EstimatedSize", (steps::KEEPS / 1024) as u32)] { let _ = RegSetValueExW(k, &HSTRING::from(n), None, REG_DWORD, Some(&v.to_le_bytes())); }
        let _ = RegCloseKey(k);
    }
} }
fn unregister(dir: &Path) { for (l, _) in made(dir) { let _ = std::fs::remove_file(l); } for (l, _) in links((true, true)) { let _ = std::fs::remove_file(l); } unsafe { let _ = RegDeleteKeyW(HKEY_CURRENT_USER, UNINSTALL); } }

// ---- the window ----
fn arrange(h: HWND) { unsafe {
    let u = ui(h); let s = |n: i32| n * u.dpi as i32 / 96;
    for f in [u.big, u.text, u.small] { if !f.is_invalid() { let _ = DeleteObject(f.into()); } }
    (u.big, u.text, u.small) = (look::font(u.dpi, 24, 600), look::font(u.dpi, 14, 400), look::font(u.dpi, 12, 400));
    for i in [u.pic, u.rows[0], u.rows[1]] { let _ = DestroyIcon(i); }
    let its = APP.lock().unwrap().as_ref().map(|a| a.icon.clone()).filter(|i| u.job == Job::Open && i.exists());      // an app that opens: its own picture
    u.pic = look::icon(its.as_deref(), 1, s(PIC)); u.rows = [look::icon(None, 1, s(36)), look::icon(None, 2, s(36))];
    let ask = u.page == Page::Ask; let work = u.page == Page::Work; let more = work && u.open;
    let note = work && match u.job { Job::Install => true, Job::Start | Job::Open => Mac::at(&u.dir).first(), _ => false };
    let says = if ask || work { 0 } else { let dc = GetDC(Some(h)); let old = SelectObject(dc, u.text.into()); let (mut t, mut r) = (wide(&get_text(h, BODY)), RECT { right: s(480), ..Default::default() }); t.pop(); DrawTextW(dc, &mut t, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL); SelectObject(dc, old); ReleaseDC(Some(h), dc); r.bottom * 96 / u.dpi as i32 + 4 };
    let high = if ask { 612 } else if !work { (150 + says + 30 + 56).max(270) } else if note { 326 } else { 278 }; let low = high - 56;       // the buttons' line
    let (w, t) = (s(600), s(high + if more { 236 } else { 0 }));
    let (mut r, mut mi) = (RECT::default(), MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() });      // up a little if it would leave the screen
    let _ = GetWindowRect(h, &mut r); let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi);
    let _ = SetWindowPos(h, None, r.left, r.top.min(mi.rcWork.bottom - t).max(mi.rcWork.top), w, t, SWP_NOZORDER | SWP_NOACTIVATE);
    let place = |n: i32, x: i32, y: i32, w: i32, t: i32, f: HFONT, on: bool| {
        let c = item(h, n); let _ = SetWindowPos(c, None, s(x), s(y), s(w), s(t), SWP_NOZORDER | SWP_NOACTIVATE);
        SendMessageW(c, WM_SETFONT, Some(WPARAM(f.0 as usize)), Some(LPARAM(1))); let _ = ShowWindow(c, if on { SW_SHOW } else { SW_HIDE });
    };
    place(HEAD, 40, 110, 520, 36, u.big, true);
    place(BODY, 60, 150, 480, if ask { 42 } else { says }, u.text, !work);
    place(DESKTOP, 44, ROWS + 2, 512, 56, u.text, ask);
    place(ONLYAPPS, 44, ROWS + 61, 512, 56, u.text, ask);
    place(SCROLL, 44, ROWS + 131, 512, 56, u.text, ask);
    place(PATHBOX, 52, 417, 388, 20, u.text, ask);
    place(BROWSE, 459, 408, 104, 38, u.text, ask);
    place(ROOMLINE, 44, 454, 512, 36, u.small, ask);
    place(NOTE, 60, if ask { 500 } else { 222 }, 480, 36, u.small, ask || note);
    place(HAVE, 37, low, 280, 38, u.text, ask);
    place(BAR, 90, 160, 420, 6, u.text, work);
    place(DETAIL, 60, 176, 480, 40, u.text, work);
    place(MORE, 37, low, 130, 38, u.text, work);
    place(LINESBOX, 50, high + 4, 500, 206, u.small, more);
    place(LEAVE, 321, low, 116, 38, u.text, u.page == Page::Failed);
    place(GO, 447, low, 116, 38, u.text, true);
    if more { let b = item(h, LINESBOX); let mut r = RECT::default(); let _ = GetWindowRect(b, &mut r); SetWindowRgn(b, Some(CreateRectRgn(0, 0, r.right - r.left - GetSystemMetricsForDpi(SM_CXVSCROLL, u.dpi), r.bottom - r.top)), true); }      // (Windows' scroll bar is cut off; paint draws one)
    let _ = InvalidateRect(Some(h), None, true);
} }
const PIC: i32 = 64; const ROWS: i32 = 200;               // the picture's size, and where the card with the two switches begins; under it a card with the one for the mouse wheel
fn paint(h: HWND) { look::page(h, |dc, g, r| {
    let u = ui(h); let s = u.dpi as f32 / 96.0; let p = (PIC as f32 * s) as i32; unsafe { let _ = DrawIconEx(dc, (r.right - p) / 2, (38.0 * s) as i32, u.pic, p, p, 0, None, DI_NORMAL); }
    if u.page == Page::Ask { let y = ROWS as f32 * s; g.round(40.0 * s, y, 520.0 * s, 119.0 * s, 10.0 * s, look::CARD, 0x1a000000); g.line((102.0 * s, y + 59.5 * s), (559.0 * s, y + 59.5 * s), 1.0, 0x1a000000); g.round(40.0 * s, y + 129.0 * s, 520.0 * s, 60.0 * s, 10.0 * s, look::CARD, 0x1a000000); look::field(h, g, item(h, PATHBOX), 12, 7.0); }
    if u.open && u.page == Page::Work { look::field(h, g, item(h, LINESBOX), 10, 8.0); unsafe {
        let mut i = SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_ALL, ..Default::default() }; let all = if GetScrollInfo(item(h, LINESBOX), SB_VERT, &mut i).is_ok() { (i.nMax - i.nMin + 1) as f32 } else { 0.0 };
        if i.nPage > 0 && all > i.nPage as f32 { let mut b = RECT::default(); let _ = GetWindowRect(item(h, LINESBOX), &mut b); let mut p = [POINT { x: b.right, y: b.top }]; MapWindowPoints(None, Some(h), &mut p);
            let t = (b.bottom - b.top) as f32; let long = (t * i.nPage as f32 / all).max(24.0 * s); g.round(p[0].x as f32 - 3.0 * s, p[0].y as f32 + (t - long) * i.nPos as f32 / (all - i.nPage as f32), 7.0 * s, long, 3.5 * s, 0x40000000, 0); }
    } }
}) }
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_CLIPCHILDREN.0);
fn show(h: HWND, p: Page) { let u = ui(h); u.page = p; arrange(h); }
/// Without the whole desktop: a smaller installation, for single apps
fn kind(u: &Ui) -> Kind { if u.icons.0 { Kind::Desktop } else { Kind::Apps } }
fn update_room(h: HWND) { let (mut s, mut ok) = judge(&get_text(h, PATHBOX)); if ui(h).icons == (false, false) { (s, ok) = ("Tick at least one of the two icons.".into(), false); } text(h, ROOMLINE, &s); unsafe { let _ = EnableWindow(item(h, GO), ok); } }

fn begin(h: HWND) {
    let u = ui(h); cancel(false);
    let first = match u.job { Job::Install => "Preparing", Job::Start => "Starting your Mac", Job::Remove => "Removing the Mac", Job::Open => "Opening a Mac app" };
    let first = if u.job == Job::Open { APP.lock().unwrap().as_ref().map_or(first.into(), |a| format!("Opening {}", a.name)) } else { first.to_string() }; let first = first.as_str();
    *NOW.lock().unwrap() = Some(Now { head: first.into(), ..Default::default() });
    u.shown = 0; let _ = unsafe { SetWindowTextW(item(h, LINESBOX), w!("")) };
    text(h, NOTE, if u.job == Job::Install { LONG } else { FIRST });
    text(h, HEAD, first); text(h, DETAIL, ""); text(h, GO, "Cancel"); show(h, Page::Work);
    unsafe { let _ = EnableWindow(item(h, GO), u.job != Job::Remove); SetTimer(Some(h), 1, 150, None); }
    // what is going on, for "Show details" and the log
    let out = Mac::at(&u.dir).out(); LINES.lock().unwrap().clear();
    std::thread::spawn(move || { let mut w = Watch::new(); loop {
        let n = NOW.lock().unwrap().clone(); let Some(n) = n.filter(|n| n.end.is_none()) else { break };      // (not held while it looks)
        w.look(&if n.detail.is_empty() { n.head } else { format!("{}: {}", n.head, n.detail) }, &out); if let Some(n) = &mut *NOW.lock().unwrap() { n.time = w.seconds(); } nap(1000); } });
    let (job, dir, from, kind) = (u.job, u.dir.clone(), FROM.lock().unwrap().clone(), kind(u)); let scroll = u.scroll;
    std::thread::spawn(move || {
        let put = |head: String, part: f64, detail: String| { if let Some(n) = &mut *NOW.lock().unwrap() { n.head = head; n.part = part; n.detail = detail; } };
        let r = match job {
            Job::Install => { *WHERE.lock().unwrap() = dir.clone(); steps::install(&dir, from.as_deref(), None, kind, scroll, &|n, what, f, s| put(what.into(), f, format!("Step {n} of {}. {s}", steps::STEPS))) }
            Job::Start => Mac::at(&dir).start(None, &|f, s| put("Starting your Mac".into(), f, s)),
            Job::Open => { let a = APP.lock().unwrap().clone().unwrap(); put(format!("Opening {}", a.name), 0.01, "Another Mac app is starting".into());
                match Turn::take(&dir, 600) {        // (held only while it starts: a window that says what went wrong does not stop the next one)
                    None => Err("cancelled".into()),
                    Some(_) if up(&Mac::at(&dir)) => Mac::at(&dir).open(&a),
                    Some(_) => { Mac::at(&dir).stop(); let r = Mac::at(&dir).start(Some(&a), &|f, d| put(format!("Opening {}", a.name), f, d)); STARTED.store(r.is_ok(), std::sync::atomic::Ordering::SeqCst); r }
                } }
            Job::Remove => steps::remove(&dir, &|f, s| put("Removing the Mac".into(), f, s)),
        };
        if let Err(e) = &r { log(e); if job != Job::Remove { Mac::at(&dir).stop(); } }
        if let Some(n) = &mut *NOW.lock().unwrap() { n.end = Some(r); }
    });
}
fn tick(h: HWND) {
    let Some(n) = NOW.lock().unwrap().clone() else { return }; let u = ui(h);
    if u.page != Page::Work { return; }
    text(h, HEAD, &n.head); if n.end.is_none() && !cancelled() { text(h, DETAIL, &format!("{}\n{}", n.detail, clock(n.time))); }
    let l = LINES.lock().unwrap();
    if l.len() > u.shown { unsafe {                             // the new lines, at the end of the box
        let s: String = l[u.shown..].iter().map(|x| format!("{x}\r\n")).collect(); u.shown = l.len(); let s = wide(&s); let b = item(h, LINESBOX);
        SendMessageW(b, EM_SETSEL, Some(WPARAM(i32::MAX as usize)), Some(LPARAM(i32::MAX as isize))); SendMessageW(b, EM_REPLACESEL, Some(WPARAM(0)), Some(LPARAM(s.as_ptr() as isize))); let _ = InvalidateRect(Some(h), None, false);
    } }
    drop(l);
    unsafe { SendMessageW(item(h, BAR), PBM_SETPOS, Some(WPARAM((n.part.clamp(0.0, 1.0) * 1000.0) as usize)), None); }
    let Some(end) = n.end else { return };
    unsafe { let _ = KillTimer(Some(h), 1); let _ = EnableWindow(item(h, GO), true); }
    match end {
        Ok(()) if u.job == Job::Install && kind(u) == Kind::Apps => { register(&u.dir, u.icons);
            text(h, HEAD, "Your Mac apps are ready"); text(h, GO, "Open");
            text(h, BODY, "\"Mac Apps\" on your desktop shows them all: one click opens an app in a window of its own. The first one takes a while, because macOS starts with it; closing the last one stops macOS. A right click there gives an app a shortcut on the desktop.\n\nTo install something in macOS or change its settings, choose \"The whole Mac\" there: the Mac's own desktop, with the same files and apps."); show(h, Page::Done); }
        Ok(()) if matches!(u.job, Job::Start | Job::Open) => unsafe { front(&Mac::at(&u.dir)); let _ = DestroyWindow(h); },
        Ok(()) => {
            if u.job == Job::Install { register(&u.dir, u.icons); }
            let (a, b) = if u.job == Job::Install { ("Your Mac is ready", "It is open now, behind this window. Next time, use the Mac icon on your desktop. \"Mac Apps\" opens single apps, each in a window of its own, when this one is closed.\n\nClosing the Mac's window stops it. To remove it, use Windows' list of installed apps.") } else { ("The Mac is removed", "Its files are deleted.") };
            text(h, HEAD, a); text(h, BODY, b); text(h, GO, "Close"); show(h, Page::Done);
        }
        Err(e) if e == "cancelled" => unsafe { if u.job == Job::Install { text(h, HEAD, HEADLINE); text(h, BODY, ASK); text(h, NOTE, LICENCE); text(h, GO, "Install"); show(h, Page::Ask); update_room(h); } else { let _ = DestroyWindow(h); } },
        Err(e) if e.starts_with("GONE") => { text(h, HEAD, "Apple moved this version"); text(h, BODY, "Apple's server no longer has macOS 15.8.3 at its address. Look for a newer version of this installer, or choose an InstallAssistant.pkg of 15.8.3 that you have."); text(h, GO, "Choose file"); text(h, LEAVE, "Close"); show(h, Page::Failed); }
        Err(e) => { let app = APP.lock().unwrap().as_ref().filter(|_| u.job == Job::Open).map(|a| format!("{} did not open", a.name));
            text(h, HEAD, app.as_deref().unwrap_or(match u.job { Job::Install => "The installation stopped", Job::Remove => "The Mac is not removed", _ => "Your Mac did not start" })); text(h, BODY, &if u.job == Job::Install { format!("{e}\n\nTry again goes on where it stopped.") } else { e }); text(h, GO, "Try again"); text(h, LEAVE, "Show the log"); show(h, Page::Failed); }
    }
}
const HEADLINE: &str = "Install macOS on this PC";
const ASK: &str = "Without a virtual machine. Choose the icons you would like. Both open the same Mac, with the same files.";
const LONG: &str = "After the download this takes about a quarter of an hour. At its first start macOS lists all its apps: the Mac's own window stays dark behind this one for some minutes.";
const FIRST: &str = "The first start takes several minutes: macOS lists all its apps, once. The Mac's own window waits behind this one until its desktop is there.";
const LICENCE: &str = "It downloads 9 GB of macOS Sequoia from Apple. Apple's licence allows macOS only on Apple computers.";

fn press(h: HWND, n: i32) { unsafe {
    let u = ui(h); if only_shown() && !matches!(n, MORE | ONLYAPPS | DESKTOP | SCROLL) { let _ = DestroyWindow(h); return; }
    match (n, u.page) {
        (BROWSE, _) => if let Some(p) = pick_folder(h) { let _ = SetWindowTextW(item(h, PATHBOX), &HSTRING::from(target(&p).as_path())); },
        (MORE, _) => { u.open = !u.open; text(h, MORE, if u.open { "Hide details" } else { "Show details" }); arrange(h);
            SendMessageW(item(h, LINESBOX), WM_VSCROLL, Some(WPARAM(SB_BOTTOM.0 as usize)), None); }
        (HAVE, _) => if let Some(p) = pick_package(h) { if get::plan().fits(&p) { text(h, HAVE, "Apple's package chosen: no download"); *FROM.lock().unwrap() = Some(p); } else { not_it(h); } },
        (ONLYAPPS | DESKTOP, _) => { let on = |n| SendMessageW(item(h, n), BM_GETCHECK, None, None).0 == 1; u.icons = (on(DESKTOP), on(ONLYAPPS)); update_room(h); }
        (SCROLL, _) => u.scroll = SendMessageW(item(h, SCROLL), BM_GETCHECK, None, None).0 == 1,
        (GO, Page::Ask) => { let p = target(&get_text(h, PATHBOX)); if judge(&get_text(h, PATHBOX)).1 { u.dir = p; begin(h); } }
        (GO, Page::Work) => { cancel(true); text(h, DETAIL, "Stopping"); let _ = EnableWindow(item(h, GO), false); }
        (GO, Page::Failed) => { if get_text(h, GO) == "Choose file" { match pick_package(h) { Some(p) if get::plan().fits(&p) => *FROM.lock().unwrap() = Some(p), Some(_) => { not_it(h); return; } None => return } } begin(h) }
        (LEAVE, _) => if get_text(h, LEAVE) == "Close" { let _ = DestroyWindow(h); } else if let Some(l) = log_file() { ShellExecuteW(Some(h), w!("open"), &HSTRING::from(l.as_path()), None, None, SW_SHOWNORMAL); },
        (GO, Page::Done) => { if u.job == Job::Install && kind(u) == Kind::Desktop { front(&Mac::at(&u.dir)); } if u.job == Job::Install && kind(u) == Kind::Apps { let _ = std::process::Command::new(u.dir.join("Mac Apps.exe")).current_dir(&u.dir).spawn(); } let _ = DestroyWindow(h); }
        _ => {}
    }
} }
extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { unsafe {
    if let Some(r) = look::frame(h, m, w, l, 110) { return r; }
    match m {
        WM_PAINT if GetWindowLongPtrW(h, GWLP_USERDATA) != 0 => { paint(h); LRESULT(0) }
        WM_NOTIFY if (*(l.0 as *const NMHDR)).code == NM_CUSTOMDRAW => {
            let (u, n) = (ui(h), (*(l.0 as *const NMHDR)).idFrom as i32);
            match n { DESKTOP => look::button(l, u.small, look::CARD, false, Some((u.rows[0], "Mac", "The whole Mac desktop, in one window"))), ONLYAPPS => look::button(l, u.small, look::CARD, false, Some((u.rows[1], "Mac Apps", "An app drawer; each app opens in a window of its own"))),
                SCROLL => look::button(l, u.small, look::CARD, false, Some((HICON::default(), "Scroll like Windows", "Off: the mouse wheel moves a page the other way, as on a Mac"))),
                BAR => LRESULT(0), _ => look::button(l, u.small, look::PAGE, n == GO && u.page != Page::Work, None) }
        }
        WM_COMMAND if GetWindowLongPtrW(h, GWLP_USERDATA) != 0 => {
            let (n, code) = ((w.0 & 0xffff) as i32, (w.0 >> 16) as u32);
            if n == PATHBOX { if code == EN_CHANGE { update_room(h); } else { let _ = InvalidateRect(Some(h), None, false); } } else if n == LINESBOX { if code == EN_VSCROLL { let _ = InvalidateRect(Some(h), None, false); } } else if code == BN_CLICKED { press(h, if n == 1 && l.0 == 0 { GO } else { n }); }
            LRESULT(0)
        }
        WM_TIMER => { tick(h); LRESULT(0) }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let dc = HDC(w.0 as _); let n = GetDlgCtrlID(HWND(l.0 as _)); let back = look::rgb(if n == LINESBOX { look::CARD } else { look::PAGE }); SetBkColor(dc, back); SetDCBrushColor(dc, back);
            SetTextColor(dc, look::rgb(if n == HEAD || n == BODY { look::INK } else { look::GREY })); LRESULT(GetStockObject(DC_BRUSH).0 as isize)
        }
        WM_DPICHANGED => { let u = ui(h); u.dpi = (w.0 & 0xffff) as u32; let r = &*(l.0 as *const RECT); let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE); arrange(h); LRESULT(0) }
        WM_CLOSE => {
            let u = ui(h);
            if u.page == Page::Work { if u.job != Job::Remove { press(h, GO); } return LRESULT(0); }
            let _ = DestroyWindow(h); LRESULT(0)
        }
        WM_DESTROY => { PostQuitMessage(0); LRESULT(0) }
        _ => DefWindowProcW(h, m, w, l),
    }
} }

/// One window from its opening to its end; what became of it
fn window(job: Job, dir: PathBuf) -> Option<Result<(), String>> { unsafe {
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); look::start();
    let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_PROGRESS_CLASS | ICC_STANDARD_CLASSES });
    let me = HINSTANCE(GetModuleHandleW(None).unwrap_or_default().0);
    let icon = LoadIconW(Some(me), PCWSTR(1 as _)).unwrap_or_default();
    RegisterClassExW(&WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(proc), hInstance: me, hIcon: icon, hIconSm: icon, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), lpszClassName: w!("MacInstaller"), ..Default::default() });
    let z = GetDpiForSystem() as i32; let (ww, wh) = (600 * z / 96, 612 * z / 96); let (sx, sy) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
    let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("MacInstaller"), TITLE, STYLE, (sx - ww) / 2, (sy - wh) / 2, ww, wh, None, None, Some(me), None) else { return None };
    for (n, class, t, st) in [(HEAD, w!("STATIC"), HEADLINE, SS_NOPREFIX | 1), (BODY, w!("STATIC"), ASK, SS_NOPREFIX | 1 | 0x2000), (PATHBOX, w!("EDIT"), "", WS_TABSTOP.0 | ES_AUTOHSCROLL as u32), (BROWSE, w!("BUTTON"), "Browse...", WS_TABSTOP.0),
        (ROOMLINE, w!("STATIC"), "", SS_NOPREFIX), (NOTE, w!("STATIC"), LICENCE, SS_NOPREFIX | 1), (HAVE, w!("BUTTON"), "I have Apple's InstallAssistant.pkg already", WS_TABSTOP.0), (BAR, w!("msctls_progress32"), "", PBS_SMOOTH), (DETAIL, w!("STATIC"), "", SS_NOPREFIX | 1),
        (LEAVE, w!("BUTTON"), "Show the log", WS_TABSTOP.0), (MORE, w!("BUTTON"), "Show details", WS_TABSTOP.0),
        (DESKTOP, w!("BUTTON"), "Mac: the whole Mac desktop in one window", WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32), (ONLYAPPS, w!("BUTTON"), "Mac Apps: an app drawer; each app opens in a window of its own", WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32),
        (SCROLL, w!("BUTTON"), "Scroll like Windows: the mouse wheel moves a page the way it does on Windows", WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32),
        (LINESBOX, w!("EDIT"), "", WS_TABSTOP.0 | WS_VSCROLL.0 | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32), (GO, w!("BUTTON"), "Install", WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32)] {
        let _ = CreateWindowExW(WINDOW_EX_STYLE(0), class, &HSTRING::from(t), WS_CHILD | WINDOW_STYLE(st), 0, 0, 0, 0, Some(h), Some(HMENU(n as usize as _)), Some(me), None);
    }
    SendMessageW(item(h, BAR), PBM_SETRANGE32, None, Some(LPARAM(1000))); look::progress(item(h, BAR));
    let u = Box::into_raw(Box::new(Ui { page: Page::Ask, dpi: GetDpiForWindow(h), big: HFONT::default(), text: HFONT::default(), small: HFONT::default(), pic: HICON::default(), rows: Default::default(), job, dir: dir.clone(), open: false, shown: 0, icons: (true, true), scroll: false }));
    SetWindowLongPtrW(h, GWLP_USERDATA, u as isize);
    for n in [DESKTOP, ONLYAPPS] { SendMessageW(item(h, n), BM_SETCHECK, Some(WPARAM(1)), None); }
    if job == Job::Install { show(h, Page::Ask); let _ = SetWindowTextW(item(h, PATHBOX), &HSTRING::from(dir.as_path())); update_room(h); let _ = SetFocus(Some(item(h, GO))); } else if !only_shown() { begin(h); }
    if only_shown() { made_up(h); }
    look::dress(h); let _ = ShowWindow(h, SW_SHOW); let _ = SetForegroundWindow(h);
    let mut m = MSG::default();
    while GetMessageW(&mut m, None, 0, 0).as_bool() { if !IsDialogMessageW(h, &m).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); } }
    NOW.lock().unwrap().take().and_then(|n| n.end)
} }

// ---- what Mac.exe does ----
/// --show: ask, work, details, long, start, open, done, apps, failed, notopen, removed; the questions: remove, close, stopped, notit
pub fn look_at(page: &str, dir: PathBuf) {
    *SHOWN.lock().unwrap() = Some(page.into()); look::start(); look::AS_FRONT.store(true, std::sync::atomic::Ordering::Relaxed);
    match page {
        "remove" => std::process::exit(may_remove(&dir) as i32), "close" => std::process::exit(may_close(&["TextEdit".into(), "Calculator".into()]) as i32),      // 1: yes
        "stopped" => stopped("The Mac was stopped", "Windows was running out of memory. Close some programs and start it again."), "notit" => not_it(HWND::default()),
        "ask" | "work" | "details" | "long" | "done" | "apps" | "failed" => { window(Job::Install, dir); } "start" => { window(Job::Start, dir); } "removed" => { window(Job::Remove, dir); }
        _ => { *APP.lock().unwrap() = Some(App::at("/System/Applications/Calculator.app")); window(Job::Open, dir); }
    }
}
fn made_up(h: HWND) {
    let page = SHOWN.lock().unwrap().clone().unwrap_or_default(); if page == "ask" { return; } let u = ui(h); if page == "apps" { u.icons = (false, true); }
    let (head, part, detail, end) = match page.as_str() {
        "work" | "details" | "long" => ("Downloading macOS from Apple", 0.42, "Step 1 of 6. 3.8 of 9.0 GB, 61 MB a second", None), "start" => ("Starting your Mac", 0.55, "The desktop", None), "open" => ("Opening Calculator", 0.4, "The account", None),
        "failed" | "notopen" => ("", 0.0, "", Some(Err("The internet connection could not be opened".to_string()))), _ => ("", 1.0, "", Some(Ok(()))) };
    *NOW.lock().unwrap() = Some(Now { head: head.into(), part, detail: detail.into(), time: 95, end });
    text(h, NOTE, if u.job == Job::Install { LONG } else { FIRST }); text(h, GO, "Cancel"); if page == "details" || page == "long" { u.open = true; text(h, MORE, "Hide details"); *LINES.lock().unwrap() = ["  0:00  Preparing", "  0:02  Downloading macOS from Apple: Step 1 of 6", "  1:20    started: launchd, notifyd, opendirectoryd"].map(String::from).into(); if page == "long" { LINES.lock().unwrap().extend((1..40).map(|i| format!("  1:{:02}  line {i}", i + 20))); } }
    show(h, Page::Work); tick(h);
}
/// dir, from: filled in already, for tests
pub fn install(dir: Option<PathBuf>, from: Option<PathBuf>) {
    let from = from.or_else(|| folder(&FOLDERID_Downloads).map(|d| d.join("InstallAssistant.pkg"))).filter(|p| get::plan().fits(p));      // in Downloads already
    *FROM.lock().unwrap() = from;
    let dir = dir.unwrap_or_else(|| PathBuf::from(format!("{}\\Mac", best_drive(steps::ROOM))));
    let Some(Ok(())) = window(Job::Install, dir) else { return };
    // installed and running: this program stays as its guard, as after a start
    let m = Mac::at(&WHERE.lock().unwrap().clone()); if m.runs() && m.running_kind() == Kind::Desktop { guard(&m); }
}
fn guard(m: &Mac) { if let Some(e) = m.guard() { stopped("The Mac was stopped", &e); } }
pub fn start(dir: &Path) {
    let m = Mac::at(dir);
    if m.runs() && m.running_kind() == Kind::Apps && up(&m) {
        let mut v: Vec<String> = Vec::new(); for w in m.app_windows() { if !v.contains(&w.owner) { v.push(w.owner); } }
        if !v.is_empty() && !may_close(&v) { return; }
        m.stop();
    }
    if m.runs() {
        // its window to the front; one without a window is stopped and started again
        if running(&m.out()).iter().any(|p| p.1.to_lowercase().starts_with("xnuwin-display")) { front(&m); return; }
        m.stop();
    }
    if let Some(Ok(())) = window(Job::Start, dir.into()) { guard(&m); }
}
/// Only one start at a time: a second shortcut clicked meanwhile waits for it, and then opens its app in the same Mac
struct Turn(HANDLE);
impl Turn {
    fn take(dir: &Path, seconds: u32) -> Option<Turn> { unsafe {
        let n: String = dir.to_string_lossy().to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let h = windows::Win32::System::Threading::CreateMutexW(None, false, &HSTRING::from(format!("Local\\mac-start-{n}"))).unwrap_or_default();
        for _ in 0..seconds.max(1) * 5 { if matches!(windows::Win32::System::Threading::WaitForSingleObject(h, 200).0, 0 | 0x80) { return Some(Turn(h)); } if cancelled() { break; } }
        let _ = CloseHandle(h); None
    } }
}
impl Drop for Turn { fn drop(&mut self) { unsafe { let _ = windows::Win32::System::Threading::ReleaseMutex(self.0); let _ = CloseHandle(self.0); } } }
static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);      // this program started the Mac: it stays, and stops it
fn up(m: &Mac) -> bool { m.runs() && running(&m.out()).iter().any(|p| p.1.to_lowercase().starts_with("xnuwin-display")) }
/// One Mac app, in a window among the Windows windows
pub fn app(dir: &Path, a: &App) {
    let m = Mac::at(dir);
    if let Some(turn) = Turn::take(dir, 0) { if up(&m) {        // macOS is there: it opens at once
        let before: Vec<i64> = m.app_windows().iter().map(|w| w.id).collect();
        if let Err(e) = m.open(a) { drop(turn); stopped(&format!("{} did not open", a.name), &e); return; }
        if m.running_kind() == Kind::Desktop { front(&m); return; }
        drop(turn);
        for _ in 0..150 { let v = m.app_windows(); if v.iter().any(|w| !before.contains(&w.id)) || v.first().is_some_and(|w| w.owner == a.name) { break; } nap(100); }
        nap(100); front(&m); return;
    } }
    *APP.lock().unwrap() = Some(m.apps(false).into_iter().find(|x| x.path == a.path).unwrap_or(a.clone()));
    if let Some(Ok(())) = window(Job::Open, dir.into()) { if STARTED.load(std::sync::atomic::Ordering::SeqCst) { if let Some(e) = m.guard_apps() { stopped("The Mac apps were stopped", &e); } } }
}
fn front(m: &Mac) { unsafe {
    let pids: Vec<u32> = running(&m.out()).into_iter().filter(|p| p.1.to_lowercase().starts_with("xnuwin-display")).map(|p| p.0).collect();
    extern "system" fn each(h: HWND, l: LPARAM) -> windows::core::BOOL { unsafe { let v = &*(l.0 as *const Vec<u32>); let mut p = 0; GetWindowThreadProcessId(h, Some(&mut p));
        if v.contains(&p) && IsWindowVisible(h).as_bool() && GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0 {      // (not a menu, nor the menu bar)
            let _ = ShowWindow(h, SW_RESTORE); let _ = SetForegroundWindow(h); return false.into(); } true.into() } }
    let _ = EnumWindows(Some(each), LPARAM(&pids as *const _ as isize));
} }
pub fn stop(dir: &Path) { Mac::at(dir).stop(); }
pub fn uninstall(dir: &Path) {
    if !may_remove(dir) { return; }
    let links = made(dir); drawer_close();
    if let Some(Ok(())) = window(Job::Remove, dir.into()) {
        for (l, _) in links { let _ = std::fs::remove_file(l); }
        unregister(dir);
        // this program itself, and its folder if it is empty now, once it has ended
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("cmd").raw_arg(format!("/c ping -n 3 127.0.0.1 >nul & del \"{0}\\Mac.exe\" \"{0}\\Mac Apps.exe\" & rd \"{0}\"", dir.display())).current_dir(std::env::temp_dir()).creation_flags(0x08000000).spawn();
    }
}
