// The window: one page asks where, one shows the progress, one says how it ended. Plain Windows controls, sharp on every screen.
use crate::{get, mac::Mac, steps, win::*};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::core::{w, Interface, HSTRING, PCWSTR, PWSTR};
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

struct Ui { page: Page, dpi: u32, big: HFONT, text: HFONT, small: HFONT, job: Job, dir: PathBuf, open: bool, shown: usize }
#[derive(Clone, Copy, PartialEq)]
enum Job { Install, Start, Remove }
// the controls' numbers
const HEAD: i32 = 1; const BODY: i32 = 2; const PATHBOX: i32 = 3; const BROWSE: i32 = 4; const ROOMLINE: i32 = 5; const NOTE: i32 = 6; const GO: i32 = 7;
const SS_NOPREFIX: u32 = 0x80;
const BAR: i32 = 8; const DETAIL: i32 = 9; const LEAVE: i32 = 10; const HAVE: i32 = 11; const LINESBOX: i32 = 12; const MORE: i32 = 13;

fn ui(h: HWND) -> &'static mut Ui { unsafe { &mut *(GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Ui) } }
fn item(h: HWND, n: i32) -> HWND { unsafe { GetDlgItem(Some(h), n).unwrap_or_default() } }
fn text(h: HWND, n: i32, s: &str) { unsafe { if get_text(h, n) != s { let _ = SetWindowTextW(item(h, n), &HSTRING::from(s)); let _ = InvalidateRect(Some(item(h, n)), None, true); } } }
fn get_text(h: HWND, n: i32) -> String { unsafe { let mut b = [0u16; 2048]; let l = GetWindowTextW(item(h, n), &mut b); String::from_utf16_lossy(&b[..l as usize]) } }
fn msg(h: Option<HWND>, s: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT { unsafe { MessageBoxW(h, &HSTRING::from(s), TITLE, style) } }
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
    if p.join("installed.txt").exists() { return (format!("There is a Mac in {} already. Installing updates it; your files in it stay.", p.display()), true); }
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
fn folder(id: &windows::core::GUID) -> Option<PathBuf> { unsafe { let p = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None).ok()?; let s = p.to_string().ok(); CoTaskMemFree(Some(p.0 as _)); s.map(PathBuf::from) } }
fn links() -> Vec<(PathBuf, &'static str)> {
    let mut v = Vec::new();
    if let Some(d) = folder(&FOLDERID_Desktop) { v.push((d.join("Mac.lnk"), "start")); }
    if let Some(d) = folder(&FOLDERID_Programs) { v.push((d.join("Mac.lnk"), "start")); v.push((d.join("Stop the Mac.lnk"), "stop")); }
    v
}
const UNINSTALL: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\XnuwinMac");
pub fn register(dir: &Path) { unsafe {
    let exe = dir.join("Mac.exe");
    for (l, what) in links() {
        let _ = (|| -> windows::core::Result<()> {
            let s: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_ALL)?;
            s.SetPath(&HSTRING::from(exe.as_path()))?; s.SetArguments(&HSTRING::from(what))?; s.SetWorkingDirectory(&HSTRING::from(dir))?;
            s.SetDescription(if what == "start" { w!("macOS in a window") } else { w!("Stops the Mac") })?;
            s.cast::<IPersistFile>()?.Save(&HSTRING::from(l.as_path()), true)
        })();
    }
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
fn unregister() { for (l, _) in links() { let _ = std::fs::remove_file(l); } unsafe { let _ = RegDeleteKeyW(HKEY_CURRENT_USER, UNINSTALL); } }

// ---- the window ----
fn font(dpi: u32, size: i32, weight: i32) -> HFONT { unsafe { CreateFontW(-(size * dpi as i32 / 96), 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI")) } }
fn arrange(h: HWND) { unsafe {
    let u = ui(h); let s = |n: i32| n * u.dpi as i32 / 96;
    for f in [u.big, u.text, u.small] { if !f.is_invalid() { let _ = DeleteObject(f.into()); } }
    (u.big, u.text, u.small) = (font(u.dpi, 26, 600), font(u.dpi, 15, 400), font(u.dpi, 13, 400));
    let ask = u.page == Page::Ask; let work = u.page == Page::Work; let more = work && u.open;
    let note = work && match u.job { Job::Install => true, Job::Start => Mac::at(&u.dir).first(), Job::Remove => false };
    let high = if !work { 356 } else if note { 276 } else { 226 }; let low = high - 56;       // the buttons' line
    let (w, t) = frame(u.dpi, high + if more { 236 } else { 0 });
    let (mut r, mut mi) = (RECT::default(), MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() });      // up a little if it would leave the screen
    let _ = GetWindowRect(h, &mut r); let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi);
    let _ = SetWindowPos(h, None, r.left, r.top.min(mi.rcWork.bottom - t).max(mi.rcWork.top), w, t, SWP_NOZORDER | SWP_NOACTIVATE);
    let place = |n: i32, x: i32, y: i32, w: i32, t: i32, f: HFONT, on: bool| {
        let c = item(h, n); let _ = SetWindowPos(c, None, s(x), s(y), s(w), s(t), SWP_NOZORDER | SWP_NOACTIVATE);
        SendMessageW(c, WM_SETFONT, Some(WPARAM(f.0 as usize)), Some(LPARAM(1))); let _ = ShowWindow(c, if on { SW_SHOW } else { SW_HIDE });
    };
    place(HEAD, 32, 28, 536, 38, u.big, true);
    place(BODY, 32, 78, 536, if ask { 48 } else { 110 }, u.text, !work);
    place(PATHBOX, 32, 136, 424, 28, u.text, ask);
    place(BROWSE, 464, 135, 104, 30, u.text, ask);
    place(ROOMLINE, 32, 174, 536, 42, u.small, ask);
    place(NOTE, 32, if ask { 226 } else { 166 }, 536, 42, u.small, ask || note);
    place(HAVE, 32, 304, 300, 30, u.small, ask);
    place(BAR, 32, 96, 536, 10, u.text, work);
    place(DETAIL, 32, 116, 536, 40, u.text, work);
    place(MORE, 32, low, 130, 34, u.text, work);
    place(LINESBOX, 32, high - 4, 536, 220, u.small, more);
    place(LEAVE, 338, low, 110, 34, u.text, u.page == Page::Failed);
    place(GO, 458, low, 110, 34, u.text, true);
    let _ = InvalidateRect(Some(h), None, true);
} }
/// The window's size for a page this high (at 96 dpi)
fn frame(dpi: u32, high: i32) -> (i32, i32) { unsafe {
    let mut r = RECT { left: 0, top: 0, right: 600 * dpi as i32 / 96, bottom: high * dpi as i32 / 96 }; let _ = AdjustWindowRectExForDpi(&mut r, STYLE, false, WINDOW_EX_STYLE(0), dpi); (r.right - r.left, r.bottom - r.top)
} }
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0);
fn show(h: HWND, p: Page) { let u = ui(h); u.page = p; arrange(h); }
fn update_room(h: HWND) { let (s, ok) = judge(&get_text(h, PATHBOX)); text(h, ROOMLINE, &s); unsafe { let _ = EnableWindow(item(h, GO), ok); } }

fn begin(h: HWND) {
    let u = ui(h); cancel(false);
    let first = match u.job { Job::Install => "Preparing", Job::Start => "Starting your Mac", Job::Remove => "Removing the Mac" };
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
    let (job, dir, from) = (u.job, u.dir.clone(), FROM.lock().unwrap().clone());
    std::thread::spawn(move || {
        let put = |head: String, part: f64, detail: String| { if let Some(n) = &mut *NOW.lock().unwrap() { n.head = head; n.part = part; n.detail = detail; } };
        let r = match job {
            Job::Install => steps::install(&dir, from.as_deref(), None, &|n, what, f, s| put(what.into(), f, format!("Step {n} of {}. {s}", steps::STEPS))),
            Job::Start => Mac::at(&dir).start(&|f, s| put("Starting your Mac".into(), f, s)),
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
        SendMessageW(b, EM_SETSEL, Some(WPARAM(i32::MAX as usize)), Some(LPARAM(i32::MAX as isize))); SendMessageW(b, EM_REPLACESEL, Some(WPARAM(0)), Some(LPARAM(s.as_ptr() as isize)));
    } }
    drop(l);
    unsafe { SendMessageW(item(h, BAR), PBM_SETPOS, Some(WPARAM((n.part.clamp(0.0, 1.0) * 1000.0) as usize)), None); }
    let Some(end) = n.end else { return };
    unsafe { let _ = KillTimer(Some(h), 1); let _ = EnableWindow(item(h, GO), true); }
    match end {
        Ok(()) if u.job == Job::Start => unsafe { front(&Mac::at(&u.dir)); let _ = DestroyWindow(h); },
        Ok(()) => {
            if u.job == Job::Install { register(&u.dir); } else { unregister(); }
            let (a, b) = if u.job == Job::Install { ("Your Mac is ready", "It is open now, behind this window. Next time, use the Mac icon on your desktop.\n\nClosing the Mac's window stops it. To remove it, use Windows' list of installed apps.") } else { ("The Mac is removed", "Its files are deleted.") };
            text(h, HEAD, a); text(h, BODY, b); text(h, GO, "Close"); show(h, Page::Done);
        }
        Err(e) if e == "cancelled" => unsafe { if u.job == Job::Install { text(h, HEAD, HEADLINE); text(h, BODY, ASK); text(h, NOTE, LICENCE); text(h, GO, "Install"); show(h, Page::Ask); update_room(h); } else { let _ = DestroyWindow(h); } },
        Err(e) if e.starts_with("GONE") => { text(h, HEAD, "Apple moved this version"); text(h, BODY, "Apple's server no longer has macOS 15.8.3 at its address. Look for a newer version of this installer, or choose an InstallAssistant.pkg of 15.8.3 that you have."); text(h, GO, "Choose file"); text(h, LEAVE, "Close"); show(h, Page::Failed); }
        Err(e) => { text(h, HEAD, "It stopped"); text(h, BODY, &format!("{e}\n\nTry again goes on where it stopped.")); text(h, GO, "Try again"); text(h, LEAVE, "Show the log"); show(h, Page::Failed); }
    }
}
const HEADLINE: &str = "Install macOS on this PC";
const ASK: &str = "The whole Mac desktop in one window, without a virtual machine. Where should it go? The rest happens by itself.";
const LONG: &str = "After the download this takes about a quarter of an hour. At its first start macOS lists all its apps: the Mac's own window stays dark behind this one for some minutes.";
const FIRST: &str = "The first start takes several minutes: macOS lists all its apps, once. The Mac's own window waits behind this one until its desktop is there.";
const LICENCE: &str = "It downloads 9 GB of macOS Sequoia from Apple. Apple's licence allows macOS only on Apple computers.";

fn press(h: HWND, n: i32) { unsafe {
    let u = ui(h);
    match (n, u.page) {
        (BROWSE, _) => if let Some(p) = pick_folder(h) { let _ = SetWindowTextW(item(h, PATHBOX), &HSTRING::from(target(&p).as_path())); },
        (MORE, _) => { u.open = !u.open; text(h, MORE, if u.open { "Hide details" } else { "Show details" }); arrange(h);
            SendMessageW(item(h, LINESBOX), WM_VSCROLL, Some(WPARAM(SB_BOTTOM.0 as usize)), None); }
        (HAVE, _) => if let Some(p) = pick_package(h) { if get::plan().fits(&p) { text(h, HAVE, "Apple's package chosen: no download"); *FROM.lock().unwrap() = Some(p); } else { msg(Some(h), "This is not the InstallAssistant.pkg of macOS 15.8.3.", MB_ICONINFORMATION); } },
        (GO, Page::Ask) => { let p = target(&get_text(h, PATHBOX)); if judge(&get_text(h, PATHBOX)).1 { u.dir = p; begin(h); } }
        (GO, Page::Work) => { cancel(true); text(h, DETAIL, "Stopping"); let _ = EnableWindow(item(h, GO), false); }
        (GO, Page::Failed) => { if get_text(h, GO) == "Choose file" { match pick_package(h) { Some(p) if get::plan().fits(&p) => *FROM.lock().unwrap() = Some(p), Some(_) => { msg(Some(h), "This is not the InstallAssistant.pkg of macOS 15.8.3.", MB_ICONINFORMATION); return; } None => return } } begin(h) }
        (LEAVE, _) => if get_text(h, LEAVE) == "Close" { let _ = DestroyWindow(h); } else if let Some(l) = log_file() { ShellExecuteW(Some(h), w!("open"), &HSTRING::from(l.as_path()), None, None, SW_SHOWNORMAL); },
        (GO, Page::Done) => { if u.job == Job::Install { front(&Mac::at(&u.dir)); } let _ = DestroyWindow(h); }
        _ => {}
    }
} }
extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { unsafe {
    match m {
        WM_COMMAND if GetWindowLongPtrW(h, GWLP_USERDATA) != 0 => {
            let (n, code) = ((w.0 & 0xffff) as i32, (w.0 >> 16) as u32);
            if n == PATHBOX { if code == EN_CHANGE { update_room(h); } } else if code == BN_CLICKED { press(h, if n == 1 && l.0 == 0 { GO } else { n }); }
            LRESULT(0)
        }
        WM_TIMER => { tick(h); LRESULT(0) }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let dc = HDC(w.0 as _); let n = GetDlgCtrlID(HWND(l.0 as _)); SetBkColor(dc, COLORREF(0xffffff));
            SetTextColor(dc, COLORREF(if n == NOTE || n == ROOMLINE { 0x606060 } else { 0x202020 })); LRESULT(GetStockObject(WHITE_BRUSH).0 as isize)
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
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_PROGRESS_CLASS | ICC_STANDARD_CLASSES });
    let me = HINSTANCE(GetModuleHandleW(None).unwrap_or_default().0);
    let icon = LoadIconW(Some(me), PCWSTR(1 as _)).unwrap_or_default();
    RegisterClassExW(&WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(proc), hInstance: me, hIcon: icon, hIconSm: icon, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), hbrBackground: HBRUSH(GetStockObject(WHITE_BRUSH).0), lpszClassName: w!("MacInstaller"), ..Default::default() });
    let (ww, wh) = frame(GetDpiForSystem(), 356); let (sx, sy) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
    let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("MacInstaller"), TITLE, STYLE, (sx - ww) / 2, (sy - wh) / 2, ww, wh, None, None, Some(me), None) else { return None };
    for (n, class, t, st) in [(HEAD, w!("STATIC"), HEADLINE, SS_NOPREFIX), (BODY, w!("STATIC"), ASK, SS_NOPREFIX), (PATHBOX, w!("EDIT"), "", WS_TABSTOP.0 | WS_BORDER.0 | ES_AUTOHSCROLL as u32), (BROWSE, w!("BUTTON"), "Browse...", WS_TABSTOP.0),
        (ROOMLINE, w!("STATIC"), "", SS_NOPREFIX), (NOTE, w!("STATIC"), LICENCE, SS_NOPREFIX), (HAVE, w!("BUTTON"), "I have Apple's InstallAssistant.pkg already", WS_TABSTOP.0), (BAR, w!("msctls_progress32"), "", PBS_SMOOTH), (DETAIL, w!("STATIC"), "", SS_NOPREFIX),
        (LEAVE, w!("BUTTON"), "Show the log", WS_TABSTOP.0), (MORE, w!("BUTTON"), "Show details", WS_TABSTOP.0),
        (LINESBOX, w!("EDIT"), "", WS_TABSTOP.0 | WS_BORDER.0 | WS_VSCROLL.0 | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32), (GO, w!("BUTTON"), "Install", WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32)] {
        let _ = CreateWindowExW(WINDOW_EX_STYLE(0), class, &HSTRING::from(t), WS_CHILD | WINDOW_STYLE(st), 0, 0, 0, 0, Some(h), Some(HMENU(n as usize as _)), Some(me), None);
    }
    SendMessageW(item(h, BAR), PBM_SETRANGE32, None, Some(LPARAM(1000)));
    let u = Box::into_raw(Box::new(Ui { page: Page::Ask, dpi: GetDpiForWindow(h), big: HFONT::default(), text: HFONT::default(), small: HFONT::default(), job, dir: dir.clone(), open: false, shown: 0 }));
    SetWindowLongPtrW(h, GWLP_USERDATA, u as isize);
    if job == Job::Install { show(h, Page::Ask); let _ = SetWindowTextW(item(h, PATHBOX), &HSTRING::from(dir.as_path())); update_room(h); let _ = SetFocus(Some(item(h, GO))); } else { begin(h); }
    let _ = ShowWindow(h, SW_SHOW); let _ = SetForegroundWindow(h);
    let mut m = MSG::default();
    while GetMessageW(&mut m, None, 0, 0).as_bool() { if !IsDialogMessageW(h, &m).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); } }
    NOW.lock().unwrap().take().and_then(|n| n.end)
} }

// ---- what Mac.exe does ----
pub fn install() {
    let from = folder(&FOLDERID_Downloads).map(|d| d.join("InstallAssistant.pkg")).filter(|p| get::plan().fits(p));      // in Downloads already
    *FROM.lock().unwrap() = from;
    let dir = PathBuf::from(format!("{}\\Mac", best_drive(steps::ROOM)));
    window(Job::Install, dir);
    // installed and running: this program stays as its guard, as after a start
    let d = installed_dir(); if let Some(d) = d { let m = Mac::at(&d); if m.runs() { guard(&m); } }
}
fn installed_dir() -> Option<PathBuf> { unsafe {
    let (mut b, mut n) = ([0u16; 1024], 2048u32);
    RegGetValueW(HKEY_CURRENT_USER, UNINSTALL, w!("InstallLocation"), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)).ok().ok()?;
    Some(PathBuf::from(String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)])))
} }
fn guard(m: &Mac) { if let Some(e) = m.guard() { msg(None, &e, MB_ICONINFORMATION | MB_SETFOREGROUND); } }
pub fn start(dir: &Path) {
    let m = Mac::at(dir);
    if m.runs() {
        // its window to the front; one without a window is stopped and started again
        if running(&m.out()).iter().any(|p| p.1.to_lowercase().starts_with("xnuwin-display")) { front(&m); return; }
        m.stop();
    }
    if let Some(Ok(())) = window(Job::Start, dir.into()) { guard(&m); }
}
fn front(m: &Mac) { unsafe {
    let pids: Vec<u32> = running(&m.out()).into_iter().filter(|p| p.1.to_lowercase().starts_with("xnuwin-display")).map(|p| p.0).collect();
    extern "system" fn each(h: HWND, l: LPARAM) -> windows::core::BOOL { unsafe { let v = &*(l.0 as *const Vec<u32>); let mut p = 0; GetWindowThreadProcessId(h, Some(&mut p));
        if v.contains(&p) && IsWindowVisible(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); let _ = SetForegroundWindow(h); return false.into(); } true.into() } }
    let _ = EnumWindows(Some(each), LPARAM(&pids as *const _ as isize));
} }
pub fn stop(dir: &Path) { Mac::at(dir).stop(); }
pub fn uninstall(dir: &Path) {
    let q = format!("Remove the Mac in {}?\n\nmacOS and all the files you made in it are deleted. This cannot be undone.", dir.display());
    if msg(None, &q, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND) != IDYES { return; }
    if let Some(Ok(())) = window(Job::Remove, dir.into()) {
        // this program itself, and its folder if it is empty now, once it has ended
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("cmd").raw_arg(format!("/c ping -n 3 127.0.0.1 >nul & del \"{0}\\Mac.exe\" & rd \"{0}\"", dir.display())).current_dir(std::env::temp_dir()).creation_flags(0x08000000).spawn();
    }
}
