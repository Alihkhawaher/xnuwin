// A question or a message as a Mac shows it: the program's picture, a bold line, the rest below it, round buttons. For both programs, instead of Windows' own boxes.
// Enter presses the button that has the keyboard, Esc says no. A button that destroys something is red, and the keyboard is on Cancel then.
use crate::look;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const HEAD: i32 = 11; const TEXT: i32 = 12; const YES: i32 = 13; const NO: i32 = 14;
const LINES: u32 = 1 | 0x80 | 0x2000;            // SS_CENTER, SS_NOPREFIX, SS_EDITCONTROL (breaks a long path, too)
struct Say { small: HFONT, pic: HICON, dpi: i32 }
fn my(h: HWND) -> Option<&'static mut Say> { unsafe { (GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Say).as_mut() } }

pub fn tell(owner: Option<HWND>, head: &str, text: &str) { ask(owner, head, text, "OK", None, false); }
/// True: the user pressed `yes`. In a thread of its own (each window has its shadow there); this one waits, and still serves its own windows
pub fn ask(owner: Option<HWND>, head: &str, text: &str, yes: &str, no: Option<&str>, red: bool) -> bool { unsafe {
    let o = owner.map_or(0, |h| h.0 as isize); let was = owner.is_some_and(|h| IsWindowEnabled(h).as_bool()); if let (true, Some(h)) = (was, owner) { let _ = EnableWindow(h, false); }
    let a = [head, text, yes, no.unwrap_or("")].map(HSTRING::from);
    let t = std::thread::spawn(move || window(o, &a, red)); let own = HANDLE(std::os::windows::io::AsRawHandle::as_raw_handle(&t)); let (mut m, mut quit) = (MSG::default(), None);
    while MsgWaitForMultipleObjectsEx(Some(&[own]), u32::MAX, QS_ALLINPUT, MWMO_INPUTAVAILABLE) != WAIT_OBJECT_0 {
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { if m.message == WM_QUIT { quit = Some(m.wParam.0 as i32); } else { let _ = TranslateMessage(&m); DispatchMessageW(&m); } }
    }
    if let Some(c) = quit { PostQuitMessage(c); } if let (true, Some(h)) = (was, owner) { let _ = EnableWindow(h, true); let _ = SetForegroundWindow(h); }
    t.join().unwrap_or(false)
} }
fn window(o: isize, a: &[HSTRING; 4], red: bool) -> bool { unsafe {
    look::start(); let owner = (o != 0).then_some(HWND(o as _)); let me = HINSTANCE(GetModuleHandleW(None).unwrap_or_default().0); let icon = LoadIconW(Some(me), PCWSTR(1 as _)).unwrap_or_default();
    RegisterClassExW(&WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(proc), hInstance: me, hIcon: icon, hIconSm: icon, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), lpszClassName: w!("MacAlert"), ..Default::default() });
    let d = owner.map_or(GetDpiForSystem(), |h| GetDpiForWindow(h)).max(96) as i32; let s = |n: i32| n * d / 96;
    let (bold, small) = (look::font(d as u32, 14, 600), look::font(d as u32, 13, 400)); let w = if a[1].len() > 170 { 420 } else { 340 }; let inner = s(w - 48);
    // how high the two texts are
    let dc = GetDC(None); let high = |f: HFONT, t: &HSTRING| { if t.is_empty() { return 0; } let old = SelectObject(dc, f.into()); let mut v = t.to_vec(); let mut r = RECT { right: inner, ..Default::default() }; DrawTextW(dc, &mut v, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL); SelectObject(dc, old); r.bottom + 2 };
    let (h1, h2) = (high(bold, &a[0]), high(small, &a[1])); ReleaseDC(None, dc);
    let below = s(100) + h1 + if h2 > 0 { s(8) + h2 } else { 0 } + s(18); let (ww, wh) = (s(w), below + s(38) + s(17));
    let mut r = RECT { right: GetSystemMetrics(SM_CXSCREEN), bottom: GetSystemMetrics(SM_CYSCREEN), ..Default::default() }; if let Some(h) = owner { if !IsIconic(h).as_bool() { let _ = GetWindowRect(h, &mut r); } }
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() }; let _ = GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), &mut mi); let k = mi.rcWork;
    let (x, y) = (((r.left + r.right - ww) / 2).min(k.right - ww).max(k.left), ((r.top + r.bottom - wh) / 2).min(k.bottom - wh).max(k.top));
    let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("MacAlert"), &a[0], WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN, x, y, ww, wh, owner, None, Some(me), None) else { return false };
    SetWindowLongPtrW(h, GWLP_USERDATA, Box::into_raw(Box::new(Say { small, pic: look::icon(None, 1, s(64)), dpi: d })) as isize);
    let two = !a[3].is_empty(); let half = (s(w) - s(34) - s(4)) / 2; let wide = s(w) - s(34);
    for (n, class, t, st, f, r) in [(HEAD, w!("STATIC"), &a[0], LINES, bold, (s(24), s(100), inner, h1)), (TEXT, w!("STATIC"), &a[1], LINES, small, (s(24), s(108) + h1, inner, h2)),
        (NO, w!("BUTTON"), &a[3], WS_TABSTOP.0, small, (s(17), below, half, s(38))), (YES, w!("BUTTON"), &a[2], WS_TABSTOP.0, small, if two { (s(21) + half, below, half, s(38)) } else { (s(17), below, wide, s(38)) })] {
        if t.is_empty() { continue; }
        if let Ok(i) = CreateWindowExW(WINDOW_EX_STYLE(0), class, t, WS_CHILD | WS_VISIBLE | WINDOW_STYLE(st), r.0, r.1, r.2, r.3, Some(h), Some(HMENU(n as usize as _)), Some(me), None) {
            SendMessageW(i, WM_SETFONT, Some(WPARAM(f.0 as usize)), None); if n == YES && red { let _ = SetPropW(i, look::RED, Some(HANDLE(1 as _))); }
        }
    }
    let first = GetDlgItem(Some(h), if red && two { NO } else { YES }).unwrap_or_default();
    look::dress(h); let _ = ShowWindow(h, SW_SHOW); let _ = SetForegroundWindow(h); let _ = SetFocus(Some(first));
    let (mut m, mut yes) = (MSG::default(), false);
    while GetMessageW(&mut m, None, 0, 0).as_bool() {
        if m.message == WM_APP { yes = m.wParam.0 == 1; let _ = DestroyWindow(h); break; }
        if m.message == WM_KEYDOWN && m.wParam.0 as u16 == VK_ESCAPE.0 { let _ = PostMessageW(Some(h), WM_APP, WPARAM(0), LPARAM(0)); continue; }
        if m.message == WM_KEYDOWN && m.wParam.0 as u16 == VK_RETURN.0 { let f = GetFocus(); SendMessageW(if GetParent(f) == Ok(h) { f } else { first }, BM_CLICK, None, None); continue; }
        if !IsDialogMessageW(h, &m).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
    }
    for f in [bold, small] { let _ = DeleteObject(f.into()); } yes
} }
extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { unsafe {
    if m == WM_NCHITTEST { return LRESULT(HTCAPTION as isize); }            // no round buttons here: any free place moves it
    if let Some(r) = look::frame(h, m, w, l, 0) { return r; }
    match m {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default(); let dc = BeginPaint(h, &mut ps); let mut r = RECT::default(); let _ = GetClientRect(h, &mut r);
            look::buffered(dc, r, |m, g| { look::fill(g, r, look::PAGE); if let Some(a) = my(h) { let p = 64 * a.dpi / 96; let _ = DrawIconEx(m, (r.right - p) / 2, 24 * a.dpi / 96, a.pic, p, p, 0, None, DI_NORMAL); } }); let _ = EndPaint(h, &ps); LRESULT(0)
        }
        WM_COMMAND => { let n = (w.0 & 0xffff) as i32; if (w.0 >> 16) as u32 == BN_CLICKED && l.0 != 0 && (n == YES || n == NO) { let _ = PostMessageW(Some(h), WM_APP, WPARAM((n == YES) as usize), LPARAM(0)); } LRESULT(0) }
        WM_NOTIFY if (*(l.0 as *const NMHDR)).code == NM_CUSTOMDRAW => { let b = (*(l.0 as *const NMHDR)).hwndFrom; look::button(l, my(h).map_or(HFONT::default(), |a| a.small), look::PAGE, GetDlgCtrlID(b) == YES && GetPropW(b, look::RED).is_invalid(), None) }
        WM_CTLCOLORSTATIC => { let dc = HDC(w.0 as _); let c = look::rgb(look::PAGE); SetBkColor(dc, c); SetDCBrushColor(dc, c); SetTextColor(dc, look::rgb(look::INK)); LRESULT(GetStockObject(DC_BRUSH).0 as isize) }
        WM_CLOSE => { let _ = PostMessageW(Some(h), WM_APP, WPARAM(0), LPARAM(0)); LRESULT(0) }
        _ => DefWindowProcW(h, m, w, l),
    }
} }
