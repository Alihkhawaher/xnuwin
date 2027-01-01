// How both programs look: like a Mac's window. A window without Windows' title bar, with round corners, a soft shadow and the three
// round buttons; push buttons, switches, a field and a progress bar drawn over Windows' own controls, so keyboard and screen readers work as ever.
use crate::win::wide;
use std::{cell::Cell, result::Result::Ok};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Dwm::*, Gdi::*, GdiPlus::*};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

// the colours, 0xAARRGGBB
pub const PAGE: u32 = 0xfff5f5f7; pub const CARD: u32 = 0xffffffff; pub const INK: u32 = 0xff1d1d1f; pub const GREY: u32 = 0xff6e6e73; pub const BLUE: u32 = 0xff007aff;
const EDGE: u32 = 0x1f000000; const OFF: u32 = 0xffe3e3e8;
pub fn rgb(c: u32) -> COLORREF { COLORREF((c >> 16 & 0xff) | (c & 0xff00) | (c & 0xff) << 16) }
pub fn start() { unsafe { let mut t = 0; let _ = GdiplusStartup(&mut t, &GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() }, std::ptr::null_mut()); } }
pub fn font(dpi: u32, size: i32, weight: i32) -> HFONT { unsafe { CreateFontW(-(size * dpi as i32 / 96), 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI")) } }

/// Smooth shapes on a device context
pub struct Pen2(*mut GpGraphics);
impl Pen2 {
    pub fn on(dc: HDC) -> Pen2 { unsafe { let mut g = std::ptr::null_mut(); GdipCreateFromHDC(dc, &mut g); GdipSetSmoothingMode(g, SmoothingModeAntiAlias); GdipSetPixelOffsetMode(g, PixelOffsetModeHalf); Pen2(g) } }
    pub fn round(&self, x: f32, y: f32, w: f32, h: f32, r: f32, fill: u32, edge: u32) { unsafe {
        let (mut p, d) = (std::ptr::null_mut(), (r * 2.0).min(w).min(h).max(0.1)); GdipCreatePath(FillModeAlternate, &mut p);
        for (ax, ay, a) in [(x, y, 180.0), (x + w - d, y, 270.0), (x + w - d, y + h - d, 0.0), (x, y + h - d, 90.0)] { GdipAddPathArc(p, ax, ay, d, d, a, 90.0); }
        GdipClosePathFigure(p);
        if fill >> 24 != 0 { let mut b = std::ptr::null_mut(); GdipCreateSolidFill(fill, &mut b); GdipFillPath(self.0, b as _, p); GdipDeleteBrush(b as _); }
        if edge >> 24 != 0 { let mut b = std::ptr::null_mut(); GdipCreatePen1(edge, 1.0, UnitPixel, &mut b); GdipDrawPath(self.0, b, p); GdipDeletePen(b); }
        GdipDeletePath(p);
    } }
    pub fn oval(&self, x: f32, y: f32, d: f32, fill: u32, edge: u32) { self.round(x, y, d, d, d / 2.0, fill, edge) }
    pub fn ring(&self, x: f32, y: f32, d: f32, wide: f32, c: u32) { unsafe { let mut b = std::ptr::null_mut(); GdipCreatePen1(c, wide, UnitPixel, &mut b); GdipDrawEllipse(self.0, b, x, y, d, d); GdipDeletePen(b); } }
    pub fn line(&self, a: (f32, f32), z: (f32, f32), wide: f32, c: u32) { unsafe { let mut b = std::ptr::null_mut(); GdipCreatePen1(c, wide, UnitPixel, &mut b); GdipSetPenLineCap197819(b, LineCapRound, LineCapRound, DashCapFlat); GdipDrawLine(self.0, b, a.0, a.1, z.0, z.1); GdipDeletePen(b); } }
}
impl Drop for Pen2 { fn drop(&mut self) { unsafe { GdipDeleteGraphics(self.0); } } }
pub fn label(dc: HDC, f: HFONT, c: u32, mut r: RECT, s: &str, how: DRAW_TEXT_FORMAT) { unsafe {
    let o = SelectObject(dc, f.into()); SetBkMode(dc, TRANSPARENT); SetTextColor(dc, rgb(c)); let mut t = wide(s); t.pop(); DrawTextW(dc, &mut t, &mut r, how | DT_NOPREFIX); SelectObject(dc, o);
} }
/// Draws through a picture in memory, so nothing flickers; f's own corner is 0, 0
pub fn buffered(dc: HDC, r: RECT, f: impl FnOnce(HDC, &Pen2)) { unsafe {
    let (w, t) = (r.right - r.left, r.bottom - r.top); if w <= 0 || t <= 0 { return; }
    let m = CreateCompatibleDC(Some(dc)); let b = CreateCompatibleBitmap(dc, w, t); let o = SelectObject(m, b.into());
    { let g = Pen2::on(m); f(m, &g); }
    let _ = BitBlt(dc, r.left, r.top, w, t, Some(m), 0, 0, SRCCOPY); SelectObject(m, o); let _ = DeleteObject(b.into()); let _ = DeleteDC(m);
} }
pub fn fill(g: &Pen2, r: RECT, c: u32) { g.round(r.left as f32 - 2.0, r.top as f32 - 2.0, (r.right - r.left) as f32 + 4.0, (r.bottom - r.top) as f32 + 4.0, 0.0, c, 0) }
/// The page of a window; f draws on it
pub fn page(h: HWND, f: impl FnOnce(HDC, &Pen2, RECT)) { unsafe {
    let mut ps = PAINTSTRUCT::default(); let dc = BeginPaint(h, &mut ps); let mut r = RECT::default(); let _ = GetClientRect(h, &mut r);
    buffered(dc, r, |m, g| { fill(g, r, PAGE); f(m, g, r); lights(h, g); }); let _ = EndPaint(h, &ps);
} }

// ---- the window's frame ----
thread_local! { static OVER: Cell<bool> = const { Cell::new(false) }; static BACK: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) }; }
const LIGHTS: [(i32, u32); 3] = [(20, 0xffff5f57), (40, 0xfffebc2e), (60, 0xff28c840)];      // where they are, at 96 dpi: 12 wide, 22 down
fn can_zoom(h: HWND) -> bool { unsafe { GetWindowLongW(h, GWL_STYLE) as u32 & WS_MAXIMIZEBOX.0 != 0 } }
/// For pictures of a window that cannot be in front: its buttons have their colours all the same
pub static AS_FRONT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn lights(h: HWND, g: &Pen2) { unsafe {
    let s = GetDpiForWindow2(h) / 96.0; let (over, front) = (OVER.get(), GetForegroundWindow() == h || AS_FRONT.load(std::sync::atomic::Ordering::Relaxed));
    for (i, (x, c)) in LIGHTS.into_iter().enumerate() {
        let (x, y, d) = (x as f32 * s, 22.0 * s, 12.0 * s); let on = (front || over) && (i < 2 || can_zoom(h)); g.oval(x, y, d, if on { c } else { 0xffd9d9dd }, EDGE);
        if !over || !on { continue; } let (a, z, m, p) = (3.6 * s, 8.4 * s, 6.0 * s, 0x99000000);
        match i { 0 => { g.line((x + a, y + a), (x + z, y + z), 1.3 * s, p); g.line((x + z, y + a), (x + a, y + z), 1.3 * s, p); } 1 => g.line((x + a - 0.6 * s, y + m), (x + z + 0.6 * s, y + m), 1.4 * s, p),
            _ => { g.line((x + a - 0.6 * s, y + m), (x + z + 0.6 * s, y + m), 1.4 * s, p); g.line((x + m, y + a - 0.6 * s), (x + m, y + z + 0.6 * s), 1.4 * s, p); } }
    }
} }
#[allow(non_snake_case)] fn GetDpiForWindow2(h: HWND) -> f32 { unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(h) as f32 } }
fn light(h: HWND, l: LPARAM) -> Option<usize> { let s = GetDpiForWindow2(h) / 96.0; let (x, y) = ((l.0 as i16) as f32 / s, ((l.0 >> 16) as i16) as f32 / s); if !(16.0..40.0).contains(&y) { return None; } LIGHTS.iter().position(|(a, _)| (*a as f32 - 4.0..*a as f32 + 16.0).contains(&x)) }
fn over(h: HWND, on: bool) { unsafe { if OVER.replace(on) != on { let s = GetDpiForWindow2(h) as i32; let _ = InvalidateRect(Some(h), Some(&RECT { left: 0, top: 0, right: 90 * s / 96, bottom: 48 * s / 96 }), false); } } }
/// Is this Windows 11 or later? It rounds the corners itself
fn eleven() -> bool { unsafe { let mut v = windows::Win32::System::SystemInformation::OSVERSIONINFOW { dwOSVersionInfoSize: 276, ..Default::default() }; windows::Win32::System::LibraryLoader::GetModuleHandleW(w!("ntdll.dll")).ok().and_then(|m| windows::Win32::System::LibraryLoader::GetProcAddress(m, windows::core::s!("RtlGetVersion"))).is_some_and(|f| { std::mem::transmute::<_, extern "system" fn(*mut windows::Win32::System::SystemInformation::OSVERSIONINFOW) -> i32>(f)(&mut v) == 0 }) && v.dwBuildNumber >= 22000 } }
const ROUND: i32 = 11; const SOFT: i32 = 36;            // the corners' radius and the shadow's width, at 96 dpi
/// Once for a new window
pub fn dress(h: HWND) { unsafe {
    if eleven() { let c = DWMWCP_ROUND; let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &c as *const _ as _, 4); let _ = DwmExtendFrameIntoClientArea(h, &MARGINS { cyBottomHeight: 1, ..Default::default() }); }
    else {      // Windows 10: a second window behind it, with the shadow and the corners' smooth edge
        let _ = RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(back), lpszClassName: w!("MacShadow"), ..Default::default() });
        if let Ok(b) = CreateWindowExW(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, w!("MacShadow"), PCWSTR::null(), WS_POPUP | WS_DISABLED, 0, 0, 1, 1, None, None, None, None) { BACK.set(b); }
    }
    let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
} }
extern "system" fn back(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { unsafe { DefWindowProcW(h, m, w, l) } }
/// The shadow follows its window
fn shade(h: HWND) { unsafe {
    let b = BACK.get(); if b.is_invalid() { return; }
    if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || IsZoomed(h).as_bool() { let _ = ShowWindow(b, SW_HIDE); if IsZoomed(h).as_bool() { SetWindowRgn(h, None, true); SIZE_OF.set((0, 0)); } return; }
    let mut r = RECT::default(); let _ = GetWindowRect(h, &mut r); let s = GetDpiForWindow2(h) / 96.0; let (w, t, q) = (r.right - r.left, r.bottom - r.top, (SOFT as f32 * s) as i32); let rad = ROUND as f32 * s;
    if SIZE_OF.get() != (w, t) {
        SIZE_OF.set((w, t)); let d = (rad * 2.0) as i32; SetWindowRgn(h, Some(CreateRoundRectRgn(1, 1, w, t, d, d)), true);
        let (bw, bt) = (w + 2 * q, t + 2 * q); let screen = GetDC(None); let m = CreateCompatibleDC(Some(screen));
        let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: bw, biHeight: -bt, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() }; let mut bits = std::ptr::null_mut();
        if let Ok(bm) = CreateDIBSection(Some(screen), &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
            let px = std::slice::from_raw_parts_mut(bits as *mut u32, (bw * bt) as usize);
            let far = |x: f32, y: f32, up: f32| { let (hw, hh) = (w as f32 / 2.0, t as f32 / 2.0); let (dx, dy) = ((x - q as f32 - hw).abs() - hw + rad, (y - q as f32 - hh - up).abs() - hh + rad); (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - rad };
            for y in 0..bt { for x in 0..bw {
                if x > q + d && x < q + w - d && y > q + d && y < q + t - d { continue; }          // (the window itself lies there)
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5); let soft = (1.0 - (far(fx, fy, 8.0 * s) / (q as f32 - 8.0 * s)).clamp(0.0, 1.0)).powi(3) * 0.30;
                let e = far(fx, fy, 0.0); let body = (0.5 - e).clamp(0.0, 1.0); let edge = (1.0 - (e + 0.0).abs()).clamp(0.0, 1.0) * 0.16 * (1.0 - body);
                let a = body + (1.0 - body) * (soft + edge).min(1.0); let c = |n: u32| (((PAGE >> n & 0xff) as f32) * body) as u32;
                px[(y * bw + x) as usize] = ((a * 255.0) as u32) << 24 | c(16) << 16 | c(8) << 8 | c(0);
            } }
            let o = SelectObject(m, bm.into()); let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
            let _ = UpdateLayeredWindow(b, Some(screen), Some(&POINT { x: r.left - q, y: r.top - q }), Some(&SIZE { cx: bw, cy: bt }), Some(m), Some(&POINT::default()), COLORREF(0), Some(&bf), ULW_ALPHA); SelectObject(m, o); let _ = DeleteObject(bm.into());
        }
        let _ = DeleteDC(m); ReleaseDC(None, screen);
    }
    let _ = SetWindowPos(b, Some(h), r.left - q, r.top - q, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
} }
thread_local! { static SIZE_OF: Cell<(i32, i32)> = const { Cell::new((0, 0)) }; }
/// What the frame does with a message. bar: how high the part is that moves the window (96 dpi)
pub fn frame(h: HWND, m: u32, w: WPARAM, l: LPARAM, bar: i32) -> Option<LRESULT> { unsafe {
    let s = GetDpiForWindow2(h) as i32;
    match m {
        WM_NCCALCSIZE if w.0 != 0 => {
            if IsZoomed(h).as_bool() { let r = &mut (*(l.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0]; let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() }; let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi); *r = mi.rcWork; }
            Some(LRESULT(0))
        }
        WM_NCACTIVATE => { let _ = InvalidateRect(Some(h), None, false); shade(h); Some(LRESULT(1)) }
        WM_NCPAINT if !eleven() => Some(LRESULT(0)),
        WM_NCHITTEST => {
            let mut p = POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 }; let _ = ScreenToClient(h, &mut p); let mut r = RECT::default(); let _ = GetClientRect(h, &mut r); let e = 6 * s / 96;
            if can_zoom(h) && !IsZoomed(h).as_bool() {
                let (a, b, c, d) = (p.x < e, p.x >= r.right - e, p.y < e, p.y >= r.bottom - e);
                let n = match (a, b, c, d) { (true, _, true, _) => HTTOPLEFT, (_, true, true, _) => HTTOPRIGHT, (true, _, _, true) => HTBOTTOMLEFT, (_, true, _, true) => HTBOTTOMRIGHT, (true, ..) => HTLEFT, (_, true, ..) => HTRIGHT, (_, _, true, _) => HTTOP, (_, _, _, true) => HTBOTTOM, _ => 0 };
                if n != 0 { return Some(LRESULT(n as isize)); }
            }
            Some(LRESULT(if light(h, LPARAM((p.y << 16 | p.x & 0xffff) as isize)).is_some() || p.y >= bar * s / 96 { HTCLIENT } else { HTCAPTION } as isize))
        }
        WM_MOUSEMOVE => { let on = light(h, l).is_some(); over(h, on); if on { let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }); } None }
        WM_MOUSELEAVE => { over(h, false); None }
        WM_LBUTTONUP => { let c = match light(h, l)? { 0 => SC_CLOSE, 1 => SC_MINIMIZE, _ if !can_zoom(h) => return None, _ if IsZoomed(h).as_bool() => SC_RESTORE, _ => SC_MAXIMIZE }; let _ = PostMessageW(Some(h), WM_SYSCOMMAND, WPARAM(c as usize), LPARAM(0)); Some(LRESULT(0)) }
        WM_WINDOWPOSCHANGED => { let r = DefWindowProcW(h, m, w, l); shade(h); Some(r) }
        WM_ERASEBKGND => Some(LRESULT(1)),
        WM_DESTROY => { let _ = DestroyWindow(BACK.replace(HWND::default())); None }
        _ => None,
    }
} }

// ---- controls ----
/// A picture for this size, made smaller well; name: a file or a number in this program
pub fn icon(file: Option<&std::path::Path>, id: u16, size: i32) -> HICON { unsafe {
    let me = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
    match file { Some(f) => LoadIconWithScaleDown(None, &windows::core::HSTRING::from(f), size, size), None => LoadIconWithScaleDown(Some(HINSTANCE(me.0)), PCWSTR(id as usize as _), size, size) }.unwrap_or_default()
} }
/// A field's round box, around an EDIT without a border
pub fn field(h: HWND, g: &Pen2, edit: HWND, left: i32, r: f32) { unsafe {
    if !IsWindowVisible(edit).as_bool() { return; } let s = GetDpiForWindow2(h) / 96.0; let mut b = RECT::default(); let _ = GetWindowRect(edit, &mut b); let mut p = [POINT { x: b.left, y: b.top }, POINT { x: b.right, y: b.bottom }]; MapWindowPoints(None, Some(h), &mut p);
    let (x, y, w, t) = (p[0].x as f32 - left as f32 * s, p[0].y as f32 - 6.0 * s, (p[1].x - p[0].x) as f32 + (left as f32 + 10.0) * s, (p[1].y - p[0].y) as f32 + 12.0 * s);
    if windows::Win32::UI::Input::KeyboardAndMouse::GetFocus() == edit { g.round(x - 3.0 * s, y - 3.0 * s, w + 6.0 * s, t + 6.0 * s, (r + 3.0) * s, 0x59007aff, 0); }
    g.round(x, y, w, t, r * s, CARD, 0x2b000000);
} }
/// A button with this property has red letters: it destroys something
pub const RED: PCWSTR = w!("red");
/// Buttons and switches, from their NM_CUSTOMDRAW. row: a switch's picture, name and line below it; None: a push button
pub fn button(l: LPARAM, small: HFONT, back: u32, main: bool, row: Option<(HICON, &str, &str)>) -> LRESULT { unsafe {
    let c = &*(l.0 as *const NMCUSTOMDRAW); if c.dwDrawStage != CDDS_PREPAINT { return LRESULT(CDRF_DODEFAULT as isize); }
    let at = c.rc; let (h, r, s) = (c.hdr.hwndFrom, RECT { left: 0, top: 0, right: at.right - at.left, bottom: at.bottom - at.top }, GetDpiForWindow2(c.hdr.hwndFrom) / 96.0); let has = |f: NMCUSTOMDRAW_DRAW_STATE_FLAGS| c.uItemState.0 & f.0 != 0;
    let f = HFONT(SendMessageW(h, WM_GETFONT, None, None).0 as _); let mut b = [0u16; 128]; let n = GetWindowTextW(h, &mut b); let t = String::from_utf16_lossy(&b[..n as usize]);
    let keys = has(CDIS_FOCUS) && SendMessageW(h, WM_QUERYUISTATE, None, None).0 as u32 & UISF_HIDEFOCUS == 0;
    buffered(c.hdc, at, |dc, g| {
        fill(g, r, back); let (w, t2) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
        if let Some((icon, name, below)) = row {
            let on = SendMessageW(h, BM_GETCHECK, None, None).0 == 1; let p = |n: i32| (n as f32 * s) as i32; let (ix, iy) = (r.left as f32 + 14.0 * s, r.top as f32 + (t2 - 36.0 * s) / 2.0);
            if !icon.is_invalid() { let _ = DrawIconEx(dc, r.left + p(14), r.top + ((t2 as i32) - p(36)) / 2, icon, p(36), p(36), 0, None, DI_NORMAL); }
            else { g.round(ix + 2.0 * s, iy + 2.0 * s, 32.0 * s, 32.0 * s, 8.0 * s, 0xff8e8e93, 0); g.round(ix + 11.0 * s, iy + 7.0 * s, 14.0 * s, 22.0 * s, 7.0 * s, 0xffffffff, 0); g.round(ix + 16.8 * s, iy + 10.5 * s, 2.4 * s, 6.0 * s, 1.2 * s, 0xff8e8e93, 0); }      // (no picture given: a mouse)
            let text = |y: i32, z: i32| RECT { left: r.left + p(62), top: r.top + p(y), right: r.right - p(70), bottom: r.top + p(z) };
            label(dc, f, INK, text(9, 30), name, DT_SINGLELINE | DT_VCENTER); label(dc, small, GREY, text(29, 48), below, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
            let (x, y) = (r.left as f32 + w - 54.0 * s, r.top as f32 + (t2 - 22.0 * s) / 2.0); if keys { g.round(x - 3.0 * s, y - 3.0 * s, 44.0 * s, 28.0 * s, 14.0 * s, 0x59007aff, 0); }
            g.round(x, y, 38.0 * s, 22.0 * s, 11.0 * s, if on { BLUE } else { 0xffd4d4d9 }, 0); let k = x + if on { 18.0 } else { 2.0 } * s; g.oval(k, y + 2.6 * s, 18.0 * s, 0x26000000, 0); g.oval(k, y + 2.0 * s, 18.0 * s, 0xffffffff, 0);
        } else {
            let off = has(CDIS_DISABLED); let (x, y, e) = (r.left as f32 + 3.0 * s, r.top as f32 + 3.0 * s, 6.0 * s);
            if keys { g.round(x - 3.0 * s, y - 3.0 * s, w, t2, 10.0 * s, 0x59007aff, 0); }
            let c = match (main, off, has(CDIS_SELECTED), has(CDIS_HOT)) { (true, true, ..) => 0xffa9d0ff, (true, _, true, _) => 0xff0062cc, (true, _, _, true) => 0xff1a88ff, (true, ..) => BLUE, (_, _, true, _) => 0xffdcdce1, (_, false, _, true) => 0xfffafafc, _ => CARD };
            g.round(x, y + 1.0 * s, w - e, t2 - e, 7.0 * s, 0x14000000, 0); g.round(x, y, w - e, t2 - e, 7.0 * s, c, if main { 0 } else { EDGE }); label(dc, f, if main { 0xffffffff } else if off { 0xffb0b0b5 } else if !GetPropW(h, RED).is_invalid() { 0xffd70015 } else { INK }, r, &t, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
    });
    LRESULT(CDRF_SKIPDEFAULT as isize)
} }
/// Draws a progress bar as a Mac's
pub fn progress(h: HWND) { unsafe { let _ = SetWindowSubclass(h, Some(bar), 1, 0); } }
extern "system" fn bar(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT { unsafe {
    match m {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default(); let dc = BeginPaint(h, &mut ps); let mut r = RECT::default(); let _ = GetClientRect(h, &mut r); let (x, t) = (r.right as f32, r.bottom as f32);
            let part = SendMessageW(h, PBM_GETPOS, None, None).0 as f32 / 1000.0; buffered(dc, r, |_, g| { fill(g, r, PAGE); g.round(0.0, 0.0, x, t, t / 2.0, OFF, 0); if part > 0.0 { g.round(0.0, 0.0, (x * part).max(t), t, t / 2.0, BLUE, 0); } }); let _ = EndPaint(h, &ps); LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        PBM_SETPOS => { let r = DefSubclassProc(h, m, w, l); let _ = InvalidateRect(Some(h), None, false); r }
        _ => DefSubclassProc(h, m, w, l),
    }
} }
