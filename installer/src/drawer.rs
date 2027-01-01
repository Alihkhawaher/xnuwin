// Mac Apps.exe: the app drawer. All the Mac's apps as icons, with a search box; one click opens an app in a Windows window of its own.
// It starts nothing of macOS itself: Mac.exe beside it does (Mac.exe app PATH), and shows how far it is.
//   "Mac Apps.exe" [FILE...]     A Mac app as it was downloaded (.dmg, .zip, .xip, an .app folder), dropped on the window or on this program, is installed. A second start brings the open drawer to the front. A right click on an app: its own shortcut on the desktop or in the Start menu
#![windows_subsystem = "windows"]
#![allow(dead_code)]
mod agree;
mod alert;
mod links;
mod look;
mod mac;
mod unpack;
mod win;
use links::Place;
use mac::{App, Mac};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use win::*;

const TITLE: PCWSTR = w!("Mac Apps"); const CLASS: PCWSTR = w!("MacAppDrawer");
const FIND: i32 = 1; const LIST: i32 = 2; const LINE: i32 = 3; const ADD: i32 = 4; const WHOLE: i32 = 5; const PINS: i32 = 6; const CLIP: i32 = 7; const BAR: i32 = 8;
const FRESH: u32 = WM_APP + 1;                                          // the list changed (wparam 1: only then; 0: and ADDED has something to say)
struct Drawer { dir: PathBuf, all: Vec<App>, shown: Vec<usize>, dpi: u32, font: HFONT, small: HFONT, bold: HFONT, images: HIMAGELIST, room: HIMAGELIST, step: (i32, i32), hot: Option<usize>, drag: Option<(i32, i32)>, quit: bool }        // step: from one icon to the next; drag: the scroll bar, held
static ADDED: Mutex<Vec<Result<App, String>>> = Mutex::new(Vec::new());
static NOW: Mutex<Option<(f64, String)>> = Mutex::new(None);              // an installation that runs: how far it is
static AFTER: Mutex<Option<String>> = Mutex::new(None);                  // the user agreed: this app opens
#[repr(C)] struct Copied { what: usize, bytes: u32, at: *const u16 }          // COPYDATASTRUCT
static GIVEN: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new()); const GIVE: u32 = WM_APP + 2; const MORE: usize = 0x4d414341;      // files on the command line, also from a second start
fn works() -> bool { NOW.lock().unwrap().is_some() }

fn my(h: HWND) -> Option<&'static mut Drawer> { unsafe { (GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Drawer).as_mut() } }
fn item(h: HWND, n: i32) -> HWND { unsafe { GetDlgItem(Some(h), n).unwrap_or_default() } }
/// The icons lie in a window that cuts off their scroll bar: a thin one of our own stands beside it
fn list(h: HWND) -> HWND { unsafe { GetDlgItem(Some(item(h, CLIP)), LIST).unwrap_or_default() } }
fn typed(h: HWND) -> String { unsafe { let mut b = [0u16; 256]; let l = GetWindowTextW(item(h, FIND), &mut b); String::from_utf16_lossy(&b[..l as usize]) } }
fn line(h: HWND, s: &str) { unsafe { let _ = SetWindowTextW(item(h, LINE), &HSTRING::from(s)); } }

/// The apps' icons once for this screen's sharpness: 72 points each
fn icons(d: &mut Drawer) { unsafe {
    let s = 72 * d.dpi as i32 / 96; let old = d.images;
    d.images = ImageList_Create(s, s, ILC_COLOR32, d.all.len() as i32, 8);
    for a in &d.all {
        let i = look::icon(Some(&a.icon), 0, s); ImageList_ReplaceIcon(d.images, -1, if i.is_invalid() { LoadIconW(None, IDI_APPLICATION).unwrap_or_default() } else { i }); if !i.is_invalid() { let _ = DestroyIcon(i); }
    }
    if !old.is_invalid() { let _ = ImageList_Destroy(Some(old)); }
} }
/// Sizes and fonts, after a change of the window or of the screen
fn arrange(h: HWND) { unsafe {
    let Some(d) = my(h) else { return }; let s = |n: i32| n * d.dpi as i32 / 96; let mut r = RECT::default(); let _ = GetClientRect(h, &mut r); let (w, t) = (r.right, r.bottom);
    let put = |n: i32, x: i32, y: i32, w: i32, t: i32| { let _ = SetWindowPos(item(h, n), None, x, y, w, t, SWP_NOZORDER | SWP_NOACTIVATE); };
    let wide = s(300).min(w - s(210)); put(FIND, (w - wide) / 2 + s(28), s(18), wide - s(38), s(20));
    let (lw, lt) = (w - s(32), t - s(58) - s(58)); put(CLIP, s(16), s(58), lw, lt); let bar = GetSystemMetricsForDpi(SM_CXVSCROLL, d.dpi);
    // the columns share the whole width
    let x = (lw - s(2)) / ((lw - s(2)) / s(132)).max(1); d.step = (x, s(136)); let _ = SetWindowPos(list(h), None, 0, 0, lw + bar, lt, SWP_NOZORDER | SWP_NOACTIVATE);
    SendMessageW(list(h), LVM_SETICONSPACING, None, Some(LPARAM((d.step.1 << 16 | x) as isize)));
    let busy = works(); for n in [PINS, WHOLE] { let _ = ShowWindow(item(h, n), if busy { SW_HIDE } else { SW_SHOWNA }); } let _ = ShowWindow(item(h, BAR), if busy { SW_SHOWNA } else { SW_HIDE }); let _ = SetWindowTextW(item(h, ADD), if busy { w!("Stop") } else { w!("Add an App...") });
    if busy { put(BAR, s(24), t - s(40), w - s(24) - s(170), s(6)); put(LINE, s(24), t - s(28), w - s(24) - s(170), s(20)); put(ADD, w - s(148), t - s(46), s(130), s(36)); } else { put(LINE, s(24), t - s(35), w - s(24) - s(430), s(20)); put(ADD, w - s(306), t - s(46), s(130), s(36)); }
    put(PINS, w - s(418), t - s(46), s(110), s(36)); put(WHOLE, w - s(174), t - s(46), s(156), s(36));
    SendMessageW(list(h), LVM_ARRANGE, Some(WPARAM(0)), None); let _ = InvalidateRect(Some(h), None, false);
} }
/// The place of an icon with its name, in the list
fn cell(h: HWND, k: usize) -> RECT { unsafe {
    let Some(d) = my(h) else { return RECT::default() }; let mut r = RECT { left: LVIR_ICON as i32, ..Default::default() }; SendMessageW(list(h), LVM_GETITEMRECT, Some(WPARAM(k)), Some(LPARAM(&mut r as *mut _ as isize)));
    let s = |n: i32| n * d.dpi as i32 / 96; let (c, w) = ((r.left + r.right) / 2, d.step.0 - s(10)); RECT { left: c - w / 2, top: r.top, right: c + w / 2, bottom: r.top + s(130) }
} }
fn hit(h: HWND, p: POINT) -> Option<usize> { let d = my(h)?; (0..d.shown.len()).find(|k| { let r = cell(h, *k); p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom }) }
fn hot(h: HWND, k: Option<usize>) { unsafe { if let Some(d) = my(h) { let old = std::mem::replace(&mut d.hot, k); if old != k { for k in [old, k].into_iter().flatten() { let _ = InvalidateRect(Some(list(h)), Some(&cell(h, k)), false); } if k.is_some() { SetTimer(Some(h), 1, 120, None); } } } } }
/// An app in the list: its icon, its name in at most two lines, a round field behind it under the mouse and when chosen
fn draw(h: HWND, c: &NMLVCUSTOMDRAW) -> LRESULT { unsafe {
    let Some(d) = my(h) else { return LRESULT(0) }; if c.nmcd.dwDrawStage == CDDS_PREPAINT { return LRESULT(CDRF_NOTIFYITEMDRAW as isize); } if c.nmcd.dwDrawStage != CDDS_ITEMPREPAINT { return LRESULT(0); }
    let k = c.nmcd.dwItemSpec; let Some(i) = d.shown.get(k).copied() else { return LRESULT(CDRF_SKIPDEFAULT as isize) }; let (r, s) = (cell(h, k), |n: i32| n * d.dpi as i32 / 96);
    let at = r; let r = RECT { left: 0, top: 0, right: at.right - at.left, bottom: at.bottom - at.top };
    let on = SendMessageW(list(h), LVM_GETITEMSTATE, Some(WPARAM(k)), Some(LPARAM(LVIS_SELECTED.0 as isize))).0 != 0;
    look::buffered(c.nmcd.hdc, at, |dc, g| {
        look::fill(g, r, look::PAGE); let f = if on { 0x24007aff } else if d.hot == Some(k) { 0x0f000000 } else { 0 };
        if f != 0 { g.round(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32, 14.0 * d.dpi as f32 / 96.0, f, 0); }
        let _ = ImageList_Draw(d.images, i as i32, dc, (r.left + r.right) / 2 - s(36), r.top + s(10), ILD_TRANSPARENT);
        look::label(dc, d.small, look::INK, RECT { left: r.left + s(6), top: r.top + s(88), right: r.right - s(6), bottom: r.bottom - s(4) }, &d.all[i].name, DT_CENTER | DT_WORDBREAK | DT_END_ELLIPSIS | DT_EDITCONTROL);
    });
    LRESULT(CDRF_SKIPDEFAULT as isize)
} }
/// Our scroll bar: its place, and how far the list moves for one step of it; None: all apps are in sight
fn thumb(h: HWND) -> Option<(RECT, f32)> { unsafe {
    let d = my(h)?; let mut i = SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_ALL, ..Default::default() }; GetScrollInfo(list(h), SB_VERT, &mut i).ok()?; let all = (i.nMax - i.nMin + 1) as f32; if i.nPage == 0 || i.nPage as f32 >= all { return None; }
    let mut c = RECT::default(); let _ = GetClientRect(h, &mut c); let s = |n: i32| n * d.dpi as i32 / 96; let (top, t) = (s(62), (c.bottom - s(58) - s(66)) as f32); let long = (t * i.nPage as f32 / all).max(s(36) as f32); let y = top + ((t - long) * i.nPos as f32 / (all - i.nPage as f32)) as i32;
    Some((RECT { left: c.right - s(12), top: y, right: c.right - s(5), bottom: y + long as i32 }, (all - i.nPage as f32) / (t - long).max(1.0)))
} }
fn bar_again(h: HWND) { unsafe { let Some(d) = my(h) else { return }; let mut c = RECT::default(); let _ = GetClientRect(h, &mut c); c.left = c.right - 16 * d.dpi as i32 / 96; let _ = InvalidateRect(Some(h), Some(&c), false); } }
fn paint(h: HWND) { look::page(h, |dc, g, r| {
    let Some(d) = my(h) else { return }; let s = d.dpi as f32 / 96.0; let e = item(h, FIND);
    look::field(h, g, e, 30, 9.0); let mut b = RECT::default(); let mut p = [POINT::default()]; unsafe { let _ = GetWindowRect(e, &mut b); p[0] = POINT { x: b.left, y: b.top }; MapWindowPoints(None, Some(h), &mut p); }
    let (x, y) = (p[0].x as f32 - 20.0 * s, p[0].y as f32 + 4.0 * s); g.ring(x, y, 9.0 * s, 1.6 * s, look::GREY); g.line((x + 8.0 * s, y + 8.0 * s), (x + 11.5 * s, y + 11.5 * s), 1.6 * s, look::GREY);
    look::label(dc, d.bold, look::INK, RECT { left: (88.0 * s) as i32, top: 0, right: (200.0 * s) as i32, bottom: (56.0 * s) as i32 }, "Mac Apps", DT_SINGLELINE | DT_VCENTER);
    if let Some((t, _)) = thumb(h) { let w = (t.right - t.left) as f32; g.round(t.left as f32, t.top as f32, w, (t.bottom - t.top) as f32, w / 2.0, if d.drag.is_some() { 0x80000000 } else { 0x40000000 }, 0); }
    g.line((0.0, r.bottom as f32 - 57.5 * s), (r.right as f32, r.bottom as f32 - 57.5 * s), 1.0, 0x14000000);
}) }
extern "system" fn under(l2: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, h: usize) -> LRESULT { unsafe {
    if m == WM_MOUSEMOVE { let h = HWND(h as _); hot(h, hit(h, POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 })); } DefSubclassProc(l2, m, w, l)
} }
extern "system" fn clip(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { unsafe { match m { WM_NOTIFY | WM_CONTEXTMENU => SendMessageW(GetParent(h).unwrap_or_default(), m, Some(w), Some(l)), WM_ERASEBKGND => LRESULT(1), _ => DefWindowProcW(h, m, w, l) } } }
fn dress(h: HWND) { unsafe {
    let Some(d) = my(h) else { return }; for f in [d.font, d.small] { if !f.is_invalid() { let _ = DeleteObject(f.into()); } }
    if !d.bold.is_invalid() { let _ = DeleteObject(d.bold.into()); }
    (d.font, d.small, d.bold) = (look::font(d.dpi, 14, 400), look::font(d.dpi, 13, 400), look::font(d.dpi, 14, 600));
    for n in [FIND, LINE, PINS, ADD, WHOLE] { SendMessageW(item(h, n), WM_SETFONT, Some(WPARAM(if n == FIND { d.font } else { d.small }.0 as usize)), Some(LPARAM(1))); }
    let l = list(h); SendMessageW(l, WM_SETFONT, Some(WPARAM(d.small.0 as usize)), Some(LPARAM(0))); icons(d);
    let old = std::mem::replace(&mut d.room, ImageList_Create(92 * d.dpi as i32 / 96, 92 * d.dpi as i32 / 96, ILC_COLOR32, 1, 1)); SendMessageW(l, LVM_SETIMAGELIST, Some(WPARAM(LVSIL_NORMAL as usize)), Some(LPARAM(d.room.0))); if !old.is_invalid() { let _ = ImageList_Destroy(Some(old)); }      // (the list only leaves room for them: draw draws them)
    fill(h);
} }
/// The apps whose name has what was typed; those that begin with it first
fn fill(h: HWND) { unsafe {
    let Some(d) = my(h) else { return }; let (l, q) = (list(h), typed(h).trim().to_lowercase());
    let mut v: Vec<(bool, usize)> = d.all.iter().enumerate().filter_map(|(i, a)| a.name.to_lowercase().find(&q).map(|p| (p > 0 && !q.is_empty(), i))).collect(); v.sort();
    d.shown = v.into_iter().map(|x| x.1).collect();
    SendMessageW(l, WM_SETREDRAW, Some(WPARAM(0)), None); SendMessageW(l, LVM_DELETEALLITEMS, None, None);
    for (k, i) in d.shown.iter().enumerate() {
        let mut n = wide(&d.all[*i].name); let it = LVITEMW { mask: LVIF_TEXT | LVIF_IMAGE, iItem: k as i32, iImage: 0, pszText: PWSTR(n.as_mut_ptr()), ..Default::default() };
        SendMessageW(l, LVM_INSERTITEMW, None, Some(LPARAM(&it as *const _ as isize)));
    }
    if !q.is_empty() && !d.shown.is_empty() { pick(l, 0); }
    SendMessageW(l, WM_SETREDRAW, Some(WPARAM(1)), None); let _ = InvalidateRect(Some(l), None, true);
    d.hot = None; bar_again(h);
    line(h, &match (d.shown.len(), q.is_empty()) { (0, _) => "No app of this name".into(), (n, true) => format!("{n} apps. Drop a downloaded Mac app here to install it."), (1, _) => "Enter opens it".into(), (n, _) => format!("{n} apps") });
} }
fn pick(l: HWND, i: i32) { unsafe { let st = LVITEMW { stateMask: LIST_VIEW_ITEM_STATE_FLAGS(LVIS_SELECTED.0 | LVIS_FOCUSED.0), state: LIST_VIEW_ITEM_STATE_FLAGS(LVIS_SELECTED.0 | LVIS_FOCUSED.0), ..Default::default() }; SendMessageW(l, LVM_SETITEMSTATE, Some(WPARAM(i as usize)), Some(LPARAM(&st as *const _ as isize))); SendMessageW(l, LVM_ENSUREVISIBLE, Some(WPARAM(i as usize)), Some(LPARAM(0))); } }
fn chosen(h: HWND) -> i32 { unsafe { SendMessageW(list(h), LVM_GETNEXTITEM, Some(WPARAM(usize::MAX)), Some(LPARAM(LVNI_SELECTED as isize))).0 as i32 } }
/// Mac.exe with these words; the drawer closes, as one on a phone does
fn run(h: HWND, a: &[&str]) {
    let Some(d) = my(h) else { return };
    match std::process::Command::new(d.dir.join("Mac.exe")).args(a).current_dir(&d.dir).spawn() { Ok(_) => if !works() { unsafe { let _ = DestroyWindow(h); } }, Err(e) => alert::tell(Some(h), "Mac.exe could not start", &e.to_string()) }
}
fn open(h: HWND, k: i32) { let Some(d) = my(h) else { return }; if let Some(i) = d.shown.get(k as usize) { let a = d.all[*i].clone(); let m = Mac::at(&d.dir);
    if let Some(text) = m.agreement(&a) { let (w, name) = (h.0 as isize, a.name.clone()); agree::ask(h, &name, &text, move |yes| if yes { *AFTER.lock().unwrap() = Some(a.path); unsafe { let _ = PostMessageW(Some(HWND(w as _)), FRESH, WPARAM(0), LPARAM(0)); } }); } else { run(h, &["app", &a.path]); } } }
fn menu(h: HWND, k: i32, p: POINT) { unsafe {
    let Some(d) = my(h) else { return }; let Some(a) = d.shown.get(k as usize).map(|i| d.all[*i].clone()) else { return };
    let Ok(m) = CreatePopupMenu() else { return }; let tick = |p| if links::pinned(&d.dir, &a.path, p) { MF_CHECKED } else { MF_UNCHECKED };
    let _ = AppendMenuW(m, MF_STRING, 1, w!("Open")); let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
    let _ = AppendMenuW(m, MF_STRING | tick(Place::Desktop), 2, w!("Shortcut on the desktop")); let _ = AppendMenuW(m, MF_STRING | tick(Place::Start), 3, w!("Shortcut in the Start menu"));
    let _ = SetForegroundWindow(h);
    let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, None, h, None).0; let _ = DestroyMenu(m);
    match r { 1 => open(h, k), 2 | 3 => shortcut(h, &a, if r == 2 { Place::Desktop } else { Place::Start }), _ => {} }
} }
/// The drawer's own icons
fn pins(h: HWND) { unsafe {
    let Some(d) = my(h) else { return }; let Ok(m) = CreatePopupMenu() else { return }; let tick = |p| if links::drawer(p) { MF_CHECKED } else { MF_UNCHECKED };
    let _ = AppendMenuW(m, MF_STRING | tick(Place::Desktop), 1, w!("Mac Apps on the desktop")); let _ = AppendMenuW(m, MF_STRING | tick(Place::Start), 2, w!("Mac Apps in the Start menu"));
    let mut r = RECT::default(); let _ = GetWindowRect(item(h, PINS), &mut r); let _ = SetForegroundWindow(h);
    let n = TrackPopupMenu(m, TPM_RETURNCMD | TPM_BOTTOMALIGN, r.left, r.top, None, h, None).0; let _ = DestroyMenu(m); if n == 0 { return; }
    let p = if n == 1 { Place::Desktop } else { Place::Start }; let (on, place) = (!links::drawer(p), if n == 1 { "on the desktop" } else { "in the Start menu" });
    line(h, &if !links::drawer_pin(&d.dir, p, on) { "The shortcut could not be changed".into() } else if on { format!("Mac Apps is {place} now") } else { format!("Mac Apps is no longer {place}") });
} }
fn shortcut(h: HWND, a: &App, p: Place) {
    let Some(d) = my(h) else { return }; let on = !links::pinned(&d.dir, &a.path, p); let place = if p == Place::Desktop { "on the desktop" } else { "in the Start menu" };
    line(h, &if !links::pin(&d.dir, a, p, on) { format!("The shortcut for {} could not be made", a.name) } else if on { format!("{} is {place} now", a.name) } else { format!("{} is no longer {place}", a.name) });
}
fn add(h: HWND) { unsafe {
    if works() { return stop(h, false); }
    let v = (|| { let f: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?; f.SetOptions(f.GetOptions().ok()? | FOS_ALLOWMULTISELECT | FOS_FORCEFILESYSTEM).ok()?;
        f.SetFileTypes(&[Common::COMDLG_FILTERSPEC { pszName: w!("Downloaded Mac apps (.dmg, .zip, .xip)"), pszSpec: w!("*.dmg;*.zip;*.xip") }, Common::COMDLG_FILTERSPEC { pszName: w!("All files"), pszSpec: w!("*.*") }]).ok()?; f.Show(Some(h)).ok()?;
        let r = f.GetResults().ok()?; Some((0..r.GetCount().ok()?).filter_map(|i| { let p: PWSTR = r.GetItemAt(i).ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?; let s = p.to_string().ok(); CoTaskMemFree(Some(p.0 as _)); s.map(PathBuf::from) }).collect::<Vec<_>>()) })();
    if let Some(v) = v { install(h, v); }
} }
/// One after the other, beside the window; FRESH tells how it ended
fn install(h: HWND, v: Vec<PathBuf>) { unsafe {
    let Some(d) = my(h) else { return }; if v.is_empty() { return; } if works() { return alert::tell(Some(h), "Another app is being installed", "Please drop this one again when that is done."); }
    *NOW.lock().unwrap() = Some((0.0, "Looking at it".into())); cancel(false); tell(h); arrange(h); SetTimer(Some(h), 2, 150, None);
    let (dir, w) = (d.dir.clone(), h.0 as isize); log_to(dir.join(r"logs\added.log"));
    std::thread::spawn(move || {
        let m = Mac::at(&dir); let n = v.len();
        for (i, f) in v.iter().enumerate() {
            let one = f.file_name().unwrap_or_default().to_string_lossy().to_string(); let r = m.add(f, &|p, t| *NOW.lock().unwrap() = Some((p, format!("{one}{}: {t}", if n > 1 { format!(" ({} of {n})", i + 1) } else { String::new() }))));
            if let Err(e) = &r { log(&format!("{}: {e}", f.display())); } let r = r.map_err(|e| if n > 1 { format!("{one}: {e}") } else { e }); ADDED.lock().unwrap().push(r); if cancelled() { break; }
        }
        *NOW.lock().unwrap() = None; let _ = PostMessageW(Some(HWND(w as _)), FRESH, WPARAM(0), LPARAM(0));
    });
} }
fn tell(h: HWND) { unsafe { if let Some((p, t)) = NOW.lock().unwrap().clone() { SendMessageW(item(h, BAR), PBM_SETPOS, Some(WPARAM((p * 1000.0) as usize)), None); line(h, &if cancelled() { "Stopping, and removing what was unpacked".into() } else { t }); } } }
/// Asked for by the Stop button, or by closing the window while an app is being installed
fn stop(h: HWND, quit: bool) { unsafe {
    if cancelled() { if let Some(d) = my(h) { d.quit |= quit; } return; }
    if alert::ask(Some(h), "Stop the installation?", "What was unpacked so far is removed.", "Stop", Some("Continue"), false) { if works() { cancel(true); if let Some(d) = my(h) { d.quit = quit; } tell(h); } else if quit { let _ = DestroyWindow(h); } }
} }
fn dropped(w: WPARAM) -> Vec<PathBuf> { unsafe {
    let d = HDROP(w.0 as _); let v = (0..DragQueryFileW(d, u32::MAX, None)).map(|i| { let mut b = vec![0u16; DragQueryFileW(d, i, None) as usize + 1]; let n = DragQueryFileW(d, i, Some(&mut b)); PathBuf::from(String::from_utf16_lossy(&b[..n as usize])) }).collect(); DragFinish(d); v
} }
fn one_keyboard(h: HWND, m: &MSG) -> bool { unsafe {        // the search box and the icons work as one: letters always search, arrows always move
    if m.message != WM_KEYDOWN && m.message != WM_CHAR { return false; } let (find, l) = (item(h, FIND), list(h)); let key = VIRTUAL_KEY(m.wParam.0 as u16);
    if m.message == WM_CHAR { if m.hwnd == l && m.wParam.0 > 32 { let _ = SetFocus(Some(find)); SendMessageW(find, EM_SETSEL, Some(WPARAM(i32::MAX as usize)), Some(LPARAM(-1))); SendMessageW(find, WM_CHAR, Some(m.wParam), Some(m.lParam)); return true; } return false; }
    match key {
        VK_ESCAPE => { if typed(h).is_empty() { SendMessageW(h, WM_CLOSE, None, None); } else { let _ = SetWindowTextW(find, w!("")); let _ = SetFocus(Some(find)); } true }
        VK_RETURN if m.hwnd == find || m.hwnd == l => { let k = chosen(h); if k >= 0 { open(h, k); } true }
        VK_DOWN if m.hwnd == find => { let _ = SetFocus(Some(l)); if chosen(h) < 0 { pick(l, 0); } true }
        _ => false,
    }
} }
extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { unsafe {
    if let Some(r) = look::frame(h, m, w, l, 56) { return r; }
    match m {
        WM_PAINT => { paint(h); LRESULT(0) }
        WM_COMMAND => { match ((w.0 & 0xffff) as i32, (w.0 >> 16) as u32) { (FIND, EN_CHANGE) => fill(h), (FIND, EN_SETFOCUS | EN_KILLFOCUS) => { let _ = InvalidateRect(Some(h), None, false); } (ADD, BN_CLICKED) => add(h), (PINS, BN_CLICKED) => pins(h), (WHOLE, BN_CLICKED) => run(h, &["start"]), _ => {} } LRESULT(0) }
        WM_NOTIFY => {
            let n = &*(l.0 as *const NMHDR);
            if n.idFrom == LIST as usize {
                let at = |p: POINT| hit(h, p);
                match n.code {
                    NM_CUSTOMDRAW => return draw(h, &*(l.0 as *const NMLVCUSTOMDRAW)),
                    NM_CLICK => if let Some(k) = at((*(l.0 as *const NMITEMACTIVATE)).ptAction) { open(h, k as i32); }
                    LVN_ENDSCROLL => { hot(h, None); bar_again(h); }
                    _ => {}
                }
            } else if n.code == NM_CUSTOMDRAW { return look::button(l, HFONT::default(), look::PAGE, false, None); }
            LRESULT(0)
        }
        FRESH => {
            if let Some(d) = my(h) { d.all = Mac::at(&d.dir).apps(false); icons(d); fill(h); }
            if w.0 == 1 { return LRESULT(0); }
            let _ = KillTimer(Some(h), 2); arrange(h); let done: Vec<_> = std::mem::take(&mut *ADDED.lock().unwrap());
            if my(h).is_some_and(|d| d.quit) { let _ = DestroyWindow(h); return LRESULT(0); }
            let a = AFTER.lock().unwrap().take(); if let Some(a) = a { run(h, &["app", &a, "agreed"]); return LRESULT(0); }
            if let Some(a) = done.iter().rev().find_map(|r| r.as_ref().ok()) {       // shown and chosen in the list
                if !typed(h).is_empty() { let _ = SetWindowTextW(item(h, FIND), w!("")); }
                if let Some(d) = my(h) { if let Some(k) = d.shown.iter().position(|i| d.all[*i].path == a.path) { pick(list(h), k as i32); } } line(h, &format!("{} is installed. A click opens it.", a.name));
            }
            let bad: Vec<String> = done.into_iter().filter_map(|r| r.err()).filter(|e| e != "cancelled").collect(); if !bad.is_empty() { alert::tell(Some(h), if bad.len() == 1 { "The app was not installed" } else { "Some apps were not installed" }, &bad.join("\n\n")); } LRESULT(0)
        }
        WM_CONTEXTMENU => {         // the right mouse button, or the keyboard's menu key
            let l2 = list(h); let mut p = POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 }; let mut q = [p]; MapWindowPoints(None, Some(l2), &mut q);
            let k = if l.0 == -1 { let k = chosen(h); if k < 0 { return LRESULT(0); } let r = cell(h, k as usize); q[0] = POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 }; p = q[0]; let _ = ClientToScreen(l2, &mut p); Some(k as usize) } else { hit(h, q[0]) };
            match k { Some(k) if w.0 as *mut _ == l2.0 || l.0 == -1 => { pick(l2, k as i32); menu(h, k as i32, p) } _ => {} } LRESULT(0)
        }
        WM_TIMER if w.0 == 2 => { tell(h); LRESULT(0) }
        WM_DROPFILES => { let v = dropped(w); let _ = SetForegroundWindow(h); install(h, v); LRESULT(0) }
        WM_COPYDATA => {      // a second start with files
            let c = &*(l.0 as *const Copied); if c.what == MORE && c.bytes > 0 { let s = String::from_utf16_lossy(std::slice::from_raw_parts(c.at, c.bytes as usize / 2)); GIVEN.lock().unwrap().extend(s.lines().map(PathBuf::from)); let _ = PostMessageW(Some(h), GIVE, WPARAM(0), LPARAM(0)); } LRESULT(1)
        }
        GIVE => { let v = std::mem::take(&mut *GIVEN.lock().unwrap()); install(h, v); LRESULT(0) }
        WM_CLOSE if works() => { stop(h, true); LRESULT(0) }
        WM_TIMER => { let mut p = POINT::default(); let _ = GetCursorPos(&mut p); if WindowFromPoint(p) != list(h) { hot(h, None); let _ = KillTimer(Some(h), 1); } LRESULT(0) }
        WM_LBUTTONDOWN => { if let (Some(d), Some((t, _))) = (my(h), thumb(h)) { let (x, y) = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32); if x >= t.left - 4 && y >= t.top && y < t.bottom { d.drag = Some((y, 0)); SetCapture(h); bar_again(h); } } LRESULT(0) }
        WM_MOUSEMOVE => { if let (Some(d), Some((_, by))) = (my(h), thumb(h)) { if let Some((from, done)) = d.drag { let to = (((l.0 >> 16) as i16 as i32 - from) as f32 * by) as i32; SendMessageW(list(h), LVM_SCROLL, Some(WPARAM(0)), Some(LPARAM((to - done) as isize))); d.drag = Some((from, to)); bar_again(h); } } LRESULT(0) }
        WM_CAPTURECHANGED | WM_LBUTTONUP => { if let Some(d) = my(h) { if d.drag.take().is_some() { if m == WM_LBUTTONUP { let _ = ReleaseCapture(); } bar_again(h); } } LRESULT(0) }
        WM_SIZE => { arrange(h); LRESULT(0) }
        WM_SETFOCUS => { let _ = SetFocus(Some(item(h, FIND))); LRESULT(0) }
        WM_GETMINMAXINFO => { let s = GetDpiForWindow(h) as i32; (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: 640 * s / 96, y: 380 * s / 96 }; LRESULT(0) }
        WM_DPICHANGED => { if let Some(d) = my(h) { d.dpi = (w.0 & 0xffff) as u32; let r = &*(l.0 as *const RECT); let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE); dress(h); arrange(h); } LRESULT(0) }
        WM_CTLCOLORSTATIC => { let dc = HDC(w.0 as _); SetBkColor(dc, look::rgb(look::PAGE)); SetTextColor(dc, look::rgb(look::GREY)); SetDCBrushColor(dc, look::rgb(look::PAGE)); LRESULT(GetStockObject(DC_BRUSH).0 as isize) }
        WM_DESTROY => { PostQuitMessage(0); LRESULT(0) }
        _ => DefWindowProcW(h, m, w, l),
    }
} }
/// Apps that came or went inside macOS (an Applications folder is newer than the list): read again while it runs
fn changed(dir: &Path) -> bool {
    let m = Mac::at(dir); let when = |p: PathBuf| std::fs::metadata(p).and_then(|x| x.modified()).ok(); let r = m.root(); let list = when(r.join(r".xnuwin\apps\apps.txt"));
    [r.join("Applications"), r.join("Users").join(&m.user).join("Applications")].into_iter().any(|p| when(p) > list) && m.runs()
}
fn main() { unsafe {
    let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
    let given: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).map(|p| std::path::absolute(&p).unwrap_or(p)).collect();
    if let Ok(o) = FindWindowW(CLASS, None) {
        let _ = ShowWindow(o, SW_RESTORE); let _ = SetForegroundWindow(o); let s: Vec<u16> = given.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("\n").encode_utf16().collect();
        if !s.is_empty() { let c = Copied { what: MORE, bytes: s.len() as u32 * 2, at: s.as_ptr() }; SendMessageW(o, WM_COPYDATA, None, Some(LPARAM(&c as *const _ as isize))); } return;
    }
    if !mac::installed(&dir) { alert::tell(None, "Mac Apps needs an installed Mac", "It belongs in the Mac's folder, beside Mac.exe. Start Mac.exe first: it installs macOS."); return; }
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); look::start();
    let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_STANDARD_CLASSES | ICC_LISTVIEW_CLASSES });
    let me = HINSTANCE(GetModuleHandleW(None).unwrap_or_default().0); let icon = LoadIconW(Some(me), PCWSTR(1 as _)).unwrap_or_default();
    RegisterClassExW(&WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(proc), hInstance: me, hIcon: icon, hIconSm: icon, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), lpszClassName: CLASS, ..Default::default() });
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(clip), hInstance: me, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), lpszClassName: w!("MacClip"), ..Default::default() });
    let dpi = GetDpiForSystem(); let s = |n: i32| n * dpi as i32 / 96; let (sx, sy) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)); let (ww, wh) = (s(860).min(sx - 40), s(640).min(sy - 80));
    let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, TITLE, WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, (sx - ww) / 2, (sy - wh) / 2, ww, wh, None, None, Some(me), None) else { return };
    for (n, class, t, st) in [(FIND, w!("EDIT"), "", WS_TABSTOP.0 | ES_AUTOHSCROLL as u32), (CLIP, w!("MacClip"), "", WS_CLIPCHILDREN.0), (LINE, w!("STATIC"), "", 0x80), (BAR, w!("msctls_progress32"), "", 0), (PINS, w!("BUTTON"), "Shortcuts", WS_TABSTOP.0), (ADD, w!("BUTTON"), "Add an App...", WS_TABSTOP.0), (WHOLE, w!("BUTTON"), "The Whole Mac", WS_TABSTOP.0)] {
        let _ = CreateWindowExW(WINDOW_EX_STYLE(0), class, &HSTRING::from(t), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(st), 0, 0, 0, 0, Some(h), Some(HMENU(n as usize as _)), Some(me), None);
    }
    look::progress(item(h, BAR)); SendMessageW(item(h, BAR), PBM_SETRANGE32, None, Some(LPARAM(1000))); DragAcceptFiles(h, true);
    SetWindowLongPtrW(item(h, CLIP), GWL_EXSTYLE, WS_EX_CONTROLPARENT.0 as isize);
    let _ = CreateWindowExW(WINDOW_EX_STYLE(0), w!("SysListView32"), w!("Apps"), WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(LVS_ICON | LVS_SINGLESEL | LVS_AUTOARRANGE | LVS_SHAREIMAGELISTS | LVS_SHOWSELALWAYS), 0, 0, 0, 0, Some(item(h, CLIP)), Some(HMENU(LIST as usize as _)), Some(me), None);
    let l = list(h); let _ = SetWindowSubclass(l, Some(under), 1, h.0 as usize); SendMessageW(l, LVM_SETBKCOLOR, None, Some(LPARAM(look::rgb(look::PAGE).0 as isize))); SendMessageW(l, LVM_SETEXTENDEDLISTVIEWSTYLE, None, Some(LPARAM(LVS_EX_DOUBLEBUFFER as isize)));
    let hint = wide("Search the Mac's apps"); SendMessageW(item(h, FIND), EM_SETCUEBANNER, Some(WPARAM(1)), Some(LPARAM(hint.as_ptr() as isize)));
    let all = Mac::at(&dir).apps(false); let fresh = changed(&dir);
    SetWindowLongPtrW(h, GWLP_USERDATA, Box::into_raw(Box::new(Drawer { dir: dir.clone(), all, shown: vec![], dpi: GetDpiForWindow(h), font: HFONT::default(), small: HFONT::default(), bold: HFONT::default(), step: (1, 1), hot: None, drag: None, quit: false, images: HIMAGELIST::default(), room: HIMAGELIST::default() })) as isize);
    dress(h); arrange(h); look::dress(h); let _ = ShowWindow(h, SW_SHOW); let _ = SetForegroundWindow(h); let _ = SetFocus(Some(item(h, FIND)));
    if fresh { let w = h.0 as isize; std::thread::spawn(move || { Mac::at(&dir).apps(true); let _ = PostMessageW(Some(HWND(w as _)), FRESH, WPARAM(1), LPARAM(0)); }); }
    if !given.is_empty() { install(h, given); }
    let mut m = MSG::default();
    while GetMessageW(&mut m, None, 0, 0).as_bool() { if m.message == WM_MOUSEWHEEL { m.hwnd = list(h); } if one_keyboard(h, &m) || IsDialogMessageW(h, &m).as_bool() { continue; } let _ = TranslateMessage(&m); DispatchMessageW(&m); }
} }
