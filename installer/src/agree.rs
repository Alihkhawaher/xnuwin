// A maker's agreement (Xcode's: a .rtf inside the app) in a window with two buttons. Only the user's own click on Agree says yes; closing the window, Esc and Not Now say no.
use crate::look;
use std::path::Path;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, LoadLibraryW};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const TEXT: i32 = 1; const YES: i32 = 3; const NO: i32 = 4;
struct Ask { name: String, big: HFONT, small: HFONT, yes: bool }
#[repr(C)] struct SetText { flags: u32, codepage: u32 }
fn my(h: HWND) -> Option<&'static mut Ask> { unsafe { (GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Ask).as_mut() } }

/// In a thread of its own, over `owner`; `end` hears what the user clicked
pub fn ask(owner: HWND, name: &str, file: &Path, end: impl FnOnce(bool) + Send + 'static) {
    let (o, name, rtf) = (owner.0 as isize, name.to_string(), std::fs::read(file).unwrap_or_default());
    unsafe { let _ = EnableWindow(owner, false); }
    std::thread::spawn(move || { let o = HWND(o as _); let yes = window(o, name, rtf); end(yes); });
}
fn window(o: HWND, name: String, mut rtf: Vec<u8>) -> bool { unsafe {
    let back = || { let _ = EnableWindow(o, true); let _ = SetForegroundWindow(o); };
    let _ = LoadLibraryW(w!("Msftedit.dll")); let me = HINSTANCE(GetModuleHandleW(None).unwrap_or_default().0); let icon = LoadIconW(Some(me), PCWSTR(1 as _)).unwrap_or_default();
    RegisterClassExW(&WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(proc), hInstance: me, hIcon: icon, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), lpszClassName: w!("MacAgreement"), ..Default::default() });
    let d = GetDpiForWindow(o).max(96); let s = |n: i32| n * d as i32 / 96; let mut r = RECT::default(); let _ = GetWindowRect(o, &mut r); let (ww, wh) = (s(720), s(600).min(GetSystemMetrics(SM_CYSCREEN) - s(60)));
    let y = ((r.top + r.bottom - wh) / 2).clamp(s(10), (GetSystemMetrics(SM_CYSCREEN) - wh - s(50)).max(s(10)));
    let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("MacAgreement"), &HSTRING::from(format!("Agreement for {name}")), WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN, (r.left + r.right - ww) / 2, y, ww, wh, Some(o), None, Some(me), None) else { back(); return false };
    SetWindowLongPtrW(h, GWLP_USERDATA, Box::into_raw(Box::new(Ask { name, big: look::font(d, 17, 600), small: look::font(d, 13, 400), yes: false })) as isize);
    let small = my(h).unwrap().small;
    for (n, class, t, st) in [(TEXT, w!("RICHEDIT50W"), "", WS_VSCROLL.0 | WS_TABSTOP.0 | (ES_MULTILINE | ES_READONLY) as u32),
        (YES, w!("BUTTON"), "Agree", WS_TABSTOP.0), (NO, w!("BUTTON"), "Not Now", WS_TABSTOP.0)] {
        if let Ok(i) = CreateWindowExW(WINDOW_EX_STYLE(0), class, &HSTRING::from(t), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(st), 0, 0, 0, 0, Some(h), Some(HMENU(n as usize as _)), Some(me), None) { SendMessageW(i, WM_SETFONT, Some(WPARAM(small.0 as usize)), None); }
    }
    let t = GetDlgItem(Some(h), TEXT).unwrap_or_default(); rtf.push(0); SendMessageW(t, WM_USER + 53, None, Some(LPARAM(16 << 20)));      // EM_EXLIMITTEXT
    SendMessageW(t, WM_USER + 97, Some(WPARAM(&SetText { flags: 0, codepage: 0 } as *const _ as usize)), Some(LPARAM(rtf.as_ptr() as isize)));      // EM_SETTEXTEX: it knows an .rtf by its beginning
    if GetWindowTextLengthW(t) < 100 { let _ = DestroyWindow(h); back(); crate::alert::tell(Some(o), "Its agreement cannot be shown here", "This app has an agreement that you have to accept first. Please open the app in The Whole Mac."); return false; }      // nobody can agree to what is not shown
    look::dress(h); let mut c = RECT::default(); let _ = GetClientRect(h, &mut c);
    for (n, x, y, w, k) in [(TEXT, s(36), s(120), c.right - s(62), c.bottom - s(202)), (YES, c.right - s(144), c.bottom - s(54), s(120), s(36)), (NO, c.right - s(272), c.bottom - s(54), s(120), s(36))] { let _ = SetWindowPos(GetDlgItem(Some(h), n).unwrap_or_default(), None, x, y, w, k, SWP_NOZORDER | SWP_NOACTIVATE); }
    let _ = ShowWindow(h, SW_SHOW); let _ = SetForegroundWindow(h); let _ = SetFocus(Some(GetDlgItem(Some(h), NO).unwrap_or_default()));
    let mut m = MSG::default(); let mut yes = false;
    while GetMessageW(&mut m, None, 0, 0).as_bool() {
        if m.message == WM_APP { yes = my(h).is_some_and(|a| a.yes); back(); let _ = DestroyWindow(h); break; }
        if m.message == WM_KEYDOWN && m.wParam.0 as u16 == VK_ESCAPE.0 { let _ = PostMessageW(Some(h), WM_APP, WPARAM(0), LPARAM(0)); continue; }
        if !IsDialogMessageW(h, &m).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
    }
    yes
} }
extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { unsafe {
    if let Some(r) = look::frame(h, m, w, l, 44) { return r; }
    match m {
        WM_PAINT => { look::page(h, |dc, g, r| {
            let Some(a) = my(h) else { return }; let s = |n: i32| n * GetDpiForWindow(h) as i32 / 96;
            look::label(dc, a.big, look::INK, RECT { left: s(24), top: s(48), right: r.right - s(24), bottom: s(74) }, &format!("{} needs your agreement", a.name), DT_SINGLELINE);
            look::label(dc, a.small, look::GREY, RECT { left: s(24), top: s(76), right: r.right - s(24), bottom: s(104) }, "Please read its maker's agreement. Agree accepts it in your name, for this Mac.", DT_SINGLELINE | DT_END_ELLIPSIS);
            g.round(s(23) as f32, s(111) as f32, (r.right - s(46)) as f32, (r.bottom - s(184)) as f32, 6.0 * s(1) as f32, 0xffffffff, 0x20000000);
        }); LRESULT(0) }
        WM_COMMAND => { let n = (w.0 & 0xffff) as i32; if w.0 >> 16 == BN_CLICKED as usize && (n == YES || n == NO) { if let Some(a) = my(h) { a.yes = n == YES; } let _ = PostMessageW(Some(h), WM_APP, WPARAM(0), LPARAM(0)); } LRESULT(0) }
        WM_NOTIFY if (*(l.0 as *const NMHDR)).code == NM_CUSTOMDRAW => { let a = my(h).map_or(HFONT::default(), |a| a.small); look::button(l, a, look::PAGE, (*(l.0 as *const NMHDR)).idFrom == YES as usize, None) }
        WM_CLOSE => { if let Some(a) = my(h) { a.yes = false; } let _ = PostMessageW(Some(h), WM_APP, WPARAM(0), LPARAM(0)); LRESULT(0) }
        _ => DefWindowProcW(h, m, w, l),
    }
} }
