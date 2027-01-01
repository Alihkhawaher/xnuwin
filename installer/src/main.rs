// Mac.exe: macOS's desktop in one window on a Windows PC. One program: it installs (asks where, does the rest), starts, stops and removes.
//   Mac.exe                        not installed yet: the installer; in its installed folder: starts the Mac
//   Mac.exe start | stop | uninstall
//   Mac.exe app /System/Applications/Calculator.app      opens one Mac app in a window of its own, without the desktop (what the shortcuts do)
//   Mac.exe slim                                         cuts what only Apple's computers use out of the system (4 GB); the Mac must be stopped
//   Mac.exe scroll windows|mac                           which way the mouse wheel moves a page, from the next start on
//   Mac.exe add FILE.zip                                 puts a Mac app of your own into the list
//   Mac.exe shortcuts Calculator,TextEdit                shortcuts on the Windows desktop for these apps, and for no others
// Its companion Mac Apps.exe (drawer.rs) shows all the Mac's apps; one click opens one of them, through Mac.exe app
//   Mac.exe --ask DIR [--from FILE]                      the installer's first page with these filled in (tests)
//   Mac.exe --show PAGE [--ask DIR]                      one page or question of the window with made-up contents, nothing is done (tests; the names: ui::look_at)
//   Mac.exe --to DIR [--from InstallAssistant.pkg] [--url URL] [--apps Calculator,TextEdit] [--scroll windows]      installs without a window (tests), its steps on the output
#![windows_subsystem = "windows"]
mod alert;
mod get;
mod links;
mod look;
mod mac;
mod slim;
mod steps;
mod unpack;
mod ui;
mod win;
use std::path::{Path, PathBuf};
use win::*;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let opt = |n: &str| a.iter().position(|x| x == n).and_then(|i| a.get(i + 1)).cloned();
    if let Some(to) = opt("--to") { std::process::exit(quiet(Path::new(&to), opt("--from").map(PathBuf::from), opt("--url"), opt("--apps"), opt("--scroll").is_some_and(|s| s == "windows"))); }
    if let Some(p) = opt("--show") { return ui::look_at(&p, opt("--ask").map(PathBuf::from).unwrap_or("C:\\Mac".into())); }
    let here = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
    let there = mac::installed(&here);
    if there { log_to(here.join(r"logs\start.log")); }
    match a.first().map(String::as_str) {
        Some("stop") if there => { ui::stop(&here); }
        Some("uninstall") if there => ui::uninstall(&here),
        Some("app") if there && a.len() > 1 => { mac::AGREED.store(a.get(2).is_some_and(|x| x == "agreed"), std::sync::atomic::Ordering::SeqCst); ui::app(&here, &mac::App::at(&a[1])) }
        Some("shortcuts") if there => std::process::exit(quiet_shortcuts(&here, a.get(1).map(String::as_str).unwrap_or(""))),
        Some("add") if there && a.len() > 1 => { let (m, last) = (mac::Mac::at(&here), std::cell::RefCell::new(String::new())); std::process::exit(match m.add(Path::new(&a[1]), &|p, t| { let k = t.split(" of ").next().unwrap_or("").trim_end_matches(|c: char| !c.is_ascii_alphabetic()).to_string(); if last.replace(k.clone()) != k { println!("{:3.0} % {t}", p * 100.0); } }) { Ok(x) => { println!("{} is installed; {} apps", x.name, m.apps(false).len()); 0 } Err(e) => { println!("{e}"); 1 } }) }
        Some("scroll") if there && a.len() > 1 => std::process::exit(if (a[1] == "windows" || a[1] == "mac") && mac::keep_scroll(&here, a[1] == "windows").is_ok() { 0 } else { 1 }),
        Some("slim") if there => std::process::exit(match slim::cut(&here.join(r"root\.system")) { Ok(n) => { println!("{:.2} GB cut out", n as f64 / 1e9); 0 } Err(e) => { println!("{e}"); 1 } }),
        Some("start") | None if there => ui::start(&here),
        _ => ui::install(opt("--ask").map(PathBuf::from), opt("--from").map(PathBuf::from)),
    }
}

/// Shortcuts for these apps (Calculator,TextEdit), and for no others; without a window
fn quiet_shortcuts(dir: &Path, names: &str) -> i32 {
    let all = mac::Mac::at(dir).apps(false); let want: Vec<mac::App> = names.split(',').filter_map(|n| all.iter().find(|a| a.name.eq_ignore_ascii_case(n.trim())).cloned()).collect();
    println!("{} apps, {} shortcuts: {}", all.len(), want.len(), links::shortcuts(dir, &want).iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ")); 0
}
fn quiet(to: &Path, from: Option<PathBuf>, url: Option<String>, apps: Option<String>, scroll: bool) -> i32 {
    let (t, last) = (std::time::Instant::now(), std::sync::Mutex::new(String::new()));
    let (dir, step, over) = (to.to_path_buf(), std::sync::Arc::new(std::sync::Mutex::new(String::new())), std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)));
    let (st, ov) = (step.clone(), over.clone());
    let shows = std::thread::spawn(move || { let (mut w, mut n) = (Watch::new(), 0); while !ov.load(std::sync::atomic::Ordering::Relaxed) {
        let s = st.lock().unwrap().clone(); w.look(&s, &dir.join(r"xnuwin\out")); let l = LINES.lock().unwrap(); for x in &l[n..] { println!("{x}"); } n = l.len(); drop(l); nap(1000); } });
    let kind = if apps.is_some() { mac::Kind::Apps } else { mac::Kind::Desktop };
    let r = steps::install(to, from.as_deref(), url.as_deref(), kind, scroll, &|n, what, f, s| {
        *step.lock().unwrap() = format!("{what}: {s}");
        let line = format!("{n}/{} {what}: {:.0}% {s}", steps::STEPS, f * 100.0);
        let key = format!("{n}{:.0}{}", f * 10.0, if n == 1 { "" } else { s.split(' ').next().unwrap_or("") });
        let mut l = last.lock().unwrap(); if *l != key { *l = key; println!("{:>5} s  {line}", t.elapsed().as_secs()); }
    });
    over.store(true, std::sync::atomic::Ordering::Relaxed); let _ = shows.join();
    match r { Ok(()) => { if let Some(a) = apps { quiet_shortcuts(to, &a); } println!("{:>5} s  installed in {}", t.elapsed().as_secs(), to.display()); 0 } Err(e) => { log(&e); println!("{:>5} s  FAILED: {e}", t.elapsed().as_secs()); 1 } }
}
