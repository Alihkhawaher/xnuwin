// The installation, step by step. Each step is skipped when its result is there already, so one that stopped goes on.
use crate::{get, mac::{note, App, Kind, Mac}, win::*};
use std::fs;
use std::path::{Path, PathBuf};
use windows::Win32::Storage::Compression::*;

static PAYLOAD: &[u8] = include_bytes!("../payload.bin");
/// Free space needed: while it installs, and what it keeps
pub const ROOM: u64 = 32_000_000_000;
pub const KEEPS: u64 = 26_000_000_000;
pub const STEPS: usize = 5;

fn io(p: &Path) -> impl Fn(std::io::Error) -> String + '_ { move |e| format!("{} could not be written: {e}", p.display()) }

/// Our programs and scripts, out of this one
fn unpack(to: &Path) -> R<()> {
    let n = u32::from_le_bytes(PAYLOAD[..4].try_into().unwrap()) as usize;
    let mut raw = vec![0u8; n];
    unsafe {
        let mut h = Default::default();
        CreateDecompressor(COMPRESS_ALGORITHM_LZMS, None, &mut h).map_err(|e| e.to_string())?;
        let r = Decompress(h, Some(PAYLOAD[4..].as_ptr() as _), PAYLOAD.len() - 4, Some(raw.as_mut_ptr() as _), n, None);
        let _ = CloseDecompressor(h); r.map_err(|e| format!("The installer is damaged: {e}"))?;
    }
    let mut o = 0;
    while o < n {
        let (l, size) = (u16::from_le_bytes([raw[o], raw[o + 1]]) as usize, u32::from_le_bytes(raw[o + 2..o + 6].try_into().unwrap()) as usize);
        let f = to.join(String::from_utf8_lossy(&raw[o + 6..o + 6 + l]).replace('/', "\\")); o += 6 + l;
        fs::create_dir_all(f.parent().unwrap()).map_err(io(&f))?; fs::write(&f, &raw[o..o + size]).map_err(io(&f))?; o += size;
    }
    Ok(())
}
fn copy(a: PathBuf, b: PathBuf) -> R<()> { fs::create_dir_all(b.parent().unwrap()).map_err(io(&b))?; fs::copy(&a, &b).map(|_| ()).map_err(|e| format!("{} could not be copied to {}: {e}", a.display(), b.display())) }

/// The room it still needs there, less for one that was stopped: 4 GB once macOS is unpacked (Apple's file is deleted then), before that all but what is written
pub fn needs(dir: &Path) -> u64 {
    if dir.join(r"root\.system\system.idx").exists() { return 4_000_000_000; }
    let size = |f: &str| fs::metadata(dir.join(f)).map(|m| m.len()).unwrap_or(0);
    ROOM - size(r"root\.setup\update.zip").min(9_000_000_000) - size(r"root\.system\system.aar").min(17_000_000_000)      // (update.zip has holes: only the needed 9 GB are in it)
}
pub fn install(dir: &Path, from: Option<&Path>, url: Option<&str>, kind: Kind, scroll: bool, say: &dyn Fn(usize, &str, f64, String)) -> R<()> {
    fs::create_dir_all(dir).map_err(io(dir))?;
    let m = Mac::at(dir);
    let (root, out, logs) = (m.root(), m.out(), m.logs());
    fs::create_dir_all(&logs).map_err(io(&logs))?; log_to(logs.join("install.log")); log(&format!("installing in {}, version {}", dir.display(), env!("CARGO_PKG_VERSION")));
    let work = root.join(".setup"); fs::create_dir_all(&work).map_err(io(&work))?;
    if m.runs() { say(1, "Preparing", 0.0, "Stopping the Mac".into()); }
    m.stop();
    unpack(&dir.join("xnuwin"))?;
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    if me != dir.join("Mac.exe") { copy(me, dir.join("Mac.exe"))?; }
    crate::links::drawer_close(); let drawer = dir.join(r"xnuwin\out\MacApps.exe"); copy(drawer.clone(), dir.join("Mac Apps.exe"))?; let _ = fs::remove_file(drawer);
    let kept = root.join(".xnuwin"); fs::create_dir_all(&kept).map_err(io(&kept))?; fs::write(note(dir, "account.txt"), &m.user).map_err(io(&kept))?; crate::mac::keep_scroll(dir, scroll).map_err(io(&kept))?;

    let setup = out.join("xnuwin-setup.exe");
    let zip = work.join("update.zip");
    let (ramdisk, sys, app) = (work.join("x86_64SURamDisk.dmg"), work.join("cryptex-system-x86_64"), work.join("cryptex-app"));
    let (boot, vol, os, ap) = (root.join(r".bootstrap\usr\lib\dyld"), root.join(r".system\system.idx"), root.join(r".cryptex\os.dmg"), root.join(r".cryptex\app.dmg"));
    let have = |p: &Path| p.exists();
    // a program of a step: its last words on failure
    let run = |what: &str, name: &str, exe: &Path, cwd: &Path, args: &[&Path], env: Option<(&str, &str)>, each: &dyn Fn()| -> R<()> {
        log(&format!("{what}: {} {:?}", exe.display(), args));
        let mut c = hidden(exe, cwd, &logs, name); c.args(args); if let Some((k, v)) = env { c.env(k, v); }
        let r = wait(&mut c.spawn().map_err(|e| format!("{what}: {} could not start: {e}", exe.display()))?, 7200, each);
        if cancelled() { return Err("cancelled".into()); }
        log(&format!("{what}: {r:?}"));
        if r == Some(0) { return Ok(()); }
        let said = fs::read(logs.join(format!("{name}.log"))).map(|b| String::from_utf8_lossy(&b).lines().rev().filter(|l| !l.trim().is_empty()).take(3).map(str::to_string).collect::<Vec<_>>()).unwrap_or_default();
        Err(format!("{what} failed. {}", said.into_iter().rev().collect::<Vec<_>>().join(" ")))
    };
    let p = Path::new;

    // 1. from Apple
    let t = "Getting macOS from Apple";
    let parts = have(&sys) && have(&app) && have(&ramdisk) && have(&work.join("parts-done"));
    let need_parts = !(have(&boot) && have(&os) && have(&ap));          // (.bootstrap stays: xnuwin-decmpd unpacks Apple's compressed files with its libraries)
    if !have(&vol) || (need_parts && !parts) { get::zip(&zip, from, url, &|f, s| say(1, t, f, s))?; }

    // 2. unpacked: the pieces for step 3, then the system volume, one archive of 17 GB; the zip is not needed after that
    let t = "Unpacking macOS";
    if need_parts && !parts {
        say(2, t, 0.0, "The installer's own small system".into());
        run("Unpacking", "parts", &setup, &work, &[p("unzip"), &zip, &work, p("AssetData/usr/standalone/update/ramdisk/x86_64SURamDisk.dmg"), p("AssetData/payloadv2/image_patches/cryptex-system-x86_64"), p("AssetData/payloadv2/image_patches/cryptex-app")], None, &|| {})?;
        let _ = fs::write(work.join("parts-done"), "1");
    }
    if !have(&vol) {
        let part = root.join(r".system\system.aar.part");
        run("Unpacking macOS", "system", &setup, &work, &[p("system"), &zip, &root, &work], None, &|| {
            let n = fs::File::open(&part).and_then(|f| f.metadata()).map(|x| x.len()).unwrap_or(0) as f64;
            if n < 16.94e9 { say(2, t, 0.03 + 0.9 * n / 16.944e9, format!("{:.1} of 16.9 GB", n / 1e9)); } else { say(2, t, 0.95, "Its settings and small files, a minute or two".into()); }
        })?;
    }
    let _ = fs::remove_file(&zip);
    // what no PC can use goes (a drive without such files keeps it)
    { say(2, t, 0.98, "Without what only Apple's computers use".into()); match crate::slim::cut(&root.join(".system")) { Ok(n) => log(&format!("cut out of the system: {:.2} GB", n as f64 / 1e9)), Err(e) => log(&format!("nothing cut out of the system: {e}")) } }

    // 3. Apple's libraries, built by Apple's own tool on the small system
    let t = "Building Apple's libraries";
    if !have(&boot) {
        say(3, t, 0.0, "The installer's own small system".into());
        let b = root.join(".bootstrap");
        run("Unpacking the small system", "apfs", &setup, &work, &[p("apfs"), &ramdisk, &b], None, &|| {})?;
        run("Preparing the small system", "prep", &out.join("xnuwin-prep.exe"), &work, &[p("--root"), &b], None, &|| {})?;
    }
    fs::create_dir_all(os.parent().unwrap()).map_err(io(&os))?;
    for (k, (patch, dmg, size)) in [(&sys, &os, 2.173e9), (&app, &ap, 2.73e7)].into_iter().enumerate() {
        if have(dmg) { continue; }
        let part = PathBuf::from(format!("{}.part", dmg.display()));
        run("Building Apple's libraries", ["cryptex", "safari"][k], &out.join("xnuwin.exe"), &root, &[p("--root"), &root.join(".bootstrap"), &out.join("rawpatch"), patch, &part, p("-"), p("8")], Some(("XNUWIN_AUTOMOUNT", "0")), &|| {
            let n = fs::File::open(&part).and_then(|f| f.metadata()).map(|x| x.len()).unwrap_or(0) as f64;
            say(3, t, 0.1 + if k == 0 { 0.8 * (n / size).min(1.0) } else { 0.85 }, if k == 0 { "System libraries" } else { "Safari" }.into());
        })?;
        fs::rename(&part, dmg).map_err(io(dmg))?;
    }
    m.stop();                                                  // the server these ran on serves the small system

    // 4. the desktop
    let t = "Setting up the desktop"; say(4, t, 0.1, "The account".into());
    let u = &m.user;
    for (f, line) in [("master.passwd", format!("{u}:*:501:20::0:0:{u}:/Users/{u}:/bin/zsh\n")), ("passwd", format!("{u}:*:501:20:{u}:/Users/{u}:/bin/zsh\n"))] {
        let f = root.join(r"private\etc").join(f);
        if let Ok(mut s) = fs::read(&f) { if !String::from_utf8_lossy(&s).lines().any(|l| l.starts_with(&format!("{u}:"))) { if !s.ends_with(b"\n") { s.push(b'\n'); } s.extend(line.bytes()); fs::write(&f, s).map_err(io(&f))?; } }
    }
    let home = root.join("Users").join(u); fs::create_dir_all(&home).map_err(io(&home))?;
    let (x, lib) = (dir.join("xnuwin"), root.join(r"Library\Xnuwin"));
    for f in [r"XnuwinHID.plugin\Contents\Info.plist", r"XnuwinHID.plugin\Contents\MacOS\XnuwinHID", "xnuwin-dnssd", "xnuwin-session", "xnuwin-mds", "XnuwinGL.dylib"] { copy(out.join(f), lib.join(f))?; }
    for f in ["lean.sh", "configd-nonet.sh", "login-permit.sh", "admin-user.sh", "xcode-parts.sh", "desktop.sh", "desktop-agents.sh", "modes.rb", "wallpaper.plist"] { copy(x.join("session").join(f), lib.join(f))?; }
    copy(x.join(r"helper\com.xnuwin.dnssd.plist"), root.join(r"System\Library\LaunchDaemons\com.xnuwin.dnssd.plist"))?;
    let hal = root.join(r"Library\Audio\Plug-Ins\HAL");
    for f in [r"XnuwinSound.driver\Contents\Info.plist", r"XnuwinSound.driver\Contents\MacOS\XnuwinSound"] { copy(out.join(f), hal.join(f))?; }
    let put = |f: PathBuf, s: &str| -> R<()> { fs::create_dir_all(f.parent().unwrap()).map_err(io(&f))?; fs::write(&f, s).map_err(io(&f)) };
    put(root.join(r"System\Library\Audio\Plug-Ins\HAL\BTAudioHALPlugin.driver\Contents\Info.plist"), "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>com.apple.audio.BTAudioHALPlugin</string><key>CFBundlePackageType</key><string>BNDL</string></dict></plist>\n")?;
    let csr = lib.join("csr-active-config"); if !csr.exists() { put(csr, "0x2\n")?; }        // SIP: a file system without its limits (launchd forgets the service list otherwise)
    put(root.join(r".xnuwin\boot-services"), "com.apple.WindowManager.agent\ncom.apple.Dock.agent\ncom.apple.wallpaper.agent\n")?;
    let _ = fs::remove_file(root.join(r".xnuwin\started"));
    let mds = "/System/Library/Frameworks/CoreServices.framework/Frameworks/Metadata.framework/Support/mds";
    say(4, t, 0.3, "Preparing Apple's libraries, about a minute".into());
    if m.done(true, "mds", &["/bin/sh", "-c", &format!("cat /Library/Xnuwin/xnuwin-mds > {mds} && chmod 755 {mds}")], 300) != Some(0) { if cancelled() { return Err("cancelled".into()); } return Err(format!("macOS does not run on this PC. What it said is in {}.", logs.display())); }
    // what the desktop needs, and Windows' time zone: all before the first start, so that it has to start only once
    let zone = crate::mac::zone();
    for (i, (s, a)) in [("lean.sh", &["--desktop"][..]), ("configd-nonet.sh", &[]), ("login-permit.sh", &[]), ("admin-user.sh", &[]), ("desktop.sh", &["501", &zone, "offline"])].iter().enumerate() {
        say(4, t, 0.5 + 0.1 * i as f64, "Services".into());
        m.done(true, s.trim_end_matches(".sh"), &[&["/bin/sh", &format!("/Library/Xnuwin/{s}")[..]], *a].concat(), 300);
        if cancelled() { return Err("cancelled".into()); }
    }
    m.stop();

    // 5. the first start, which sets up the rest
    let one = App::at("/System/Applications/Calculator.app");
    m.start((kind == Kind::Apps).then_some(&one), &|f, s| say(5, "Starting your Mac for the first time", f, s))?;
    if kind == Kind::Apps { say(5, "Starting your Mac for the first time", 0.99, "Its apps and their icons".into()); m.apps(true); for _ in 0..180 { if m.listed() || cancelled() { break; } nap(1000); } nap(3000); m.stop(); }
    kind.keep(dir);
    fs::write(note(dir, "installed.txt"), env!("CARGO_PKG_VERSION")).map_err(io(dir))?;
    let _ = fs::remove_dir_all(&work);
    log("installed"); Ok(())
}

/// Removes the Mac: its processes, macOS with the files in it, our programs. The folder too, if nothing else is in it.
pub fn remove(dir: &Path, say: &dyn Fn(f64, String)) -> R<()> {
    let m = Mac::at(dir); say(0.1, "Stopping it".into());
    if !m.stop() { return Err("Some of its programs are still running.".into()); }
    say(0.3, "Deleting its files".into());
    for d in ["root", "xnuwin", "logs"] {
        let p = m.dir.join(d);
        for i in 0..4 { if !p.exists() { break; } let r = fs::remove_dir_all(&p); if let Err(e) = r { if i == 3 { return Err(format!("{} could not be deleted: {e}", p.display())); } nap(1500); } }
        say(0.8, "Deleting its files".into());
    }
    Ok(())
}
