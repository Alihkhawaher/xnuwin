// Shortcuts on the Windows desktop and in the Start menu. In both programs: Mac.exe and the drawer, Mac Apps.exe
use crate::{mac::App, win::log};
use std::path::{Path, PathBuf};
use windows::core::{Interface, HSTRING};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;

pub fn folder(id: &windows::core::GUID) -> Option<PathBuf> { unsafe { let p = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None).ok()?; let s = p.to_string().ok(); CoTaskMemFree(Some(p.0 as _)); s.map(PathBuf::from) } }
/// The Windows desktop (tests: another folder, XNUWIN_SHORTCUTS)
pub fn desktop() -> Option<PathBuf> { std::env::var_os("XNUWIN_SHORTCUTS").map(PathBuf::from).or_else(|| folder(&FOLDERID_Desktop)) }
/// The Start menu's programs (tests: a folder "Start menu" in the other one)
pub fn start() -> Option<PathBuf> { std::env::var_os("XNUWIN_SHORTCUTS").map(|d| PathBuf::from(d).join("Start menu")).or_else(|| folder(&FOLDERID_Programs)) }
pub fn link(at: &Path, exe: &Path, args: &str, what: &str, icon: Option<&Path>) -> bool { unsafe {
    if let Some(d) = at.parent() { let _ = std::fs::create_dir_all(d); }
    (|| -> windows::core::Result<()> {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let s: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_ALL)?;
        s.SetPath(&HSTRING::from(exe))?; s.SetArguments(&HSTRING::from(args))?; s.SetWorkingDirectory(&HSTRING::from(exe.parent().unwrap_or(exe)))?;
        s.SetDescription(&HSTRING::from(what))?; if let Some(i) = icon { s.SetIconLocation(&HSTRING::from(i), 0)?; }
        s.cast::<IPersistFile>()?.Save(&HSTRING::from(at), true)
    })().is_ok()
} }
pub const DRAWER: &str = "Mac Apps.lnk";
/// An app's name as Windows shows it: what a file name cannot have there becomes "-"
fn plain(name: &str) -> String { name.chars().map(|c| if matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\\' | '/') || (c as u32) < 32 { '-' } else { c }).collect() }
/// The drawer's own icon there: is it there, and made or taken away
pub fn drawer(place: Place) -> bool { place.dir().is_some_and(|d| d.join(DRAWER).exists()) }
pub fn drawer_pin(dir: &Path, place: Place, on: bool) -> bool {
    let Some(d) = place.dir() else { return false }; let f = d.join(DRAWER);
    if on { let _ = std::fs::create_dir_all(&d); link(&f, &dir.join("Mac Apps.exe"), "", "Mac apps, each in a window of its own", None) } else { std::fs::remove_file(f).is_ok() }
}
/// An open drawer is closed: its program cannot be replaced or deleted while it runs
pub fn drawer_close() { unsafe {
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE};
    for _ in 0..30 { let Ok(h) = FindWindowW(windows::core::w!("MacAppDrawer"), None) else { return }; let _ = PostMessageW(Some(h), WM_CLOSE, Default::default(), Default::default()); crate::win::nap(100); }
} }
/// The Windows desktop, or the Start menu
#[derive(Clone, Copy, PartialEq)]
pub enum Place { Desktop, Start }
impl Place { fn dir(self) -> Option<PathBuf> { match self { Place::Desktop => desktop(), Place::Start => start() } } }
/// The apps that have a shortcut: root\.xnuwin\shortcuts.txt, one a line: the shortcut's file TAB the app's path in macOS
pub fn made(dir: &Path) -> Vec<(PathBuf, String)> {
    std::fs::read_to_string(crate::mac::note(dir, "shortcuts.txt")).unwrap_or_default().lines().filter_map(|l| l.split_once('\t').map(|(a, b)| (a.into(), b.into()))).collect()
}
fn at(dir: &Path, path: &str, place: Place) -> Option<PathBuf> { let d = place.dir()?; made(dir).into_iter().find(|(f, p)| p == path && f.parent() == Some(&d) && f.exists()).map(|x| x.0) }
pub fn pinned(dir: &Path, path: &str, place: Place) -> bool { at(dir, path, place).is_some() }
/// An app's own shortcut there, with its name and icon, made or taken away. A file of the same name that is not ours stays.
pub fn pin(dir: &Path, a: &App, place: Place, on: bool) -> bool {
    let (mut all, exe, old) = (made(dir), dir.join("Mac.exe"), at(dir, &a.path, place)); let Some(d) = place.dir() else { return false };
    if let Some(f) = &old { if !on { let _ = std::fs::remove_file(f); } }
    all.retain(|(f, _)| f.exists() && Some(f) != old.as_ref());
    let mut done = true;
    if on {
        let f = old.unwrap_or_else(|| { let n = plain(&a.name); let f = d.join(format!("{n}.lnk")); if f.exists() { d.join(format!("{n} (Mac).lnk")) } else { f } });
        let icons = dir.join(r"root\.xnuwin\icons"); let _ = std::fs::create_dir_all(&icons); let _ = std::fs::create_dir_all(&d);
        let i = icons.join(format!("{}.ico", plain(&a.name))); let icon = if std::fs::copy(&a.icon, &i).is_ok() { i } else { exe.clone() };
        done = link(&f, &exe, &format!("app \"{}\"", a.path), &format!("{}, a Mac app", a.name), Some(&icon));
        if done { all.push((f, a.path.clone())); } else { log(&format!("no shortcut: {}", f.display())); }
    }
    let _ = std::fs::write(crate::mac::note(dir, "shortcuts.txt"), all.iter().map(|(f, p)| format!("{}\t{p}\n", f.display())).collect::<String>());
    done
}
/// Shortcuts on the Windows desktop for exactly these apps: new ones are made, those of others taken away
pub fn shortcuts(dir: &Path, apps: &[App]) -> Vec<PathBuf> {
    for (_, p) in made(dir) { if !apps.iter().any(|a| a.path == p) { pin(dir, &App { path: p, name: String::new(), icon: PathBuf::new() }, Place::Desktop, false); } }
    for a in apps { pin(dir, a, Place::Desktop, true); }
    apps.iter().filter_map(|a| at(dir, &a.path, Place::Desktop)).collect()
}
