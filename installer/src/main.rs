// Mac.exe: macOS's desktop in one window on a Windows PC. One program: it installs (asks where, does the rest), starts, stops and removes.
//   Mac.exe                        not installed yet: the installer; in its installed folder: starts the Mac
//   Mac.exe start | stop | uninstall
//   Mac.exe --to DIR [--from InstallAssistant.pkg] [--url URL]      installs without a window (tests), its steps on the output
#![windows_subsystem = "windows"]
mod get;
mod mac;
mod steps;
mod ui;
mod win;
use std::path::{Path, PathBuf};
use win::*;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let opt = |n: &str| a.iter().position(|x| x == n).and_then(|i| a.get(i + 1)).cloned();
    if let Some(to) = opt("--to") { std::process::exit(quiet(Path::new(&to), opt("--from").map(PathBuf::from), opt("--url"))); }
    let here = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
    let there = here.join("installed.txt").exists();
    if there { log_to(here.join(r"logs\start.log")); }
    match a.first().map(String::as_str) {
        Some("stop") if there => { ui::stop(&here); }
        Some("uninstall") if there => ui::uninstall(&here),
        Some("start") | None if there => ui::start(&here),
        _ => ui::install(),
    }
}

fn quiet(to: &Path, from: Option<PathBuf>, url: Option<String>) -> i32 {
    let (t, last) = (std::time::Instant::now(), std::sync::Mutex::new(String::new()));
    let (dir, step, over) = (to.to_path_buf(), std::sync::Arc::new(std::sync::Mutex::new(String::new())), std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)));
    let (st, ov) = (step.clone(), over.clone());
    let shows = std::thread::spawn(move || { let (mut w, mut n) = (Watch::new(), 0); while !ov.load(std::sync::atomic::Ordering::Relaxed) {
        let s = st.lock().unwrap().clone(); w.look(&s, &dir.join(r"xnuwin\out")); let l = LINES.lock().unwrap(); for x in &l[n..] { println!("{x}"); } n = l.len(); drop(l); nap(1000); } });
    let r = steps::install(to, from.as_deref(), url.as_deref(), &|n, what, f, s| {
        *step.lock().unwrap() = format!("{what}: {s}");
        let line = format!("{n}/{} {what}: {:.0}% {s}", steps::STEPS, f * 100.0);
        let key = format!("{n}{:.0}{}", f * 10.0, if n == 1 { "" } else { s.split(' ').next().unwrap_or("") });
        let mut l = last.lock().unwrap(); if *l != key { *l = key; println!("{:>5} s  {line}", t.elapsed().as_secs()); }
    });
    over.store(true, std::sync::atomic::Ordering::Relaxed); let _ = shows.join();
    match r { Ok(()) => { println!("{:>5} s  installed in {}", t.elapsed().as_secs(), to.display()); 0 } Err(e) => { log(&e); println!("{:>5} s  FAILED: {e}", t.elapsed().as_secs()); 1 } }
}
