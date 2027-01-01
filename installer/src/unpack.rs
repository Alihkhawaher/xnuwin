// Mac apps from elsewhere into the Mac's Applications folder: Apple's .xip (Xcode), a .dmg, a .zip, an .app folder. All on Windows' side, macOS does not have to run.
// Everything goes into a waiting folder first (root\.xnuwin\incoming) and is moved in one step at the end: what fails or is cancelled leaves nothing behind.
// How a file has to lie there is the loader's business (loader/bsd.c): permissions in the stream ":xnuwin.flags" when they are not the usual ones,
// links as Windows' own or, where Windows refuses them, as "NAME.xnuwin-link".
use crate::{mac::{App, Mac, Say}, win::*};
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::os::windows::{fs::{FileExt, MetadataExt, OpenOptionsExt}, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, UNIX_EPOCH};
use windows::core::{HSTRING, PCSTR};
use windows::Win32::Security::Cryptography::*;
use windows::Win32::Storage::FileSystem::*;

const NOTHING: &str = "There is no Mac app in it.";
fn gb(n: u64) -> String { if n < 1_000_000_000 { format!("{:.0} MB", (n as f64 / 1e6).max(1.0)) } else { format!("{:.1} GB", n as f64 / 1e9) } }
fn be(b: &[u8]) -> u64 { b.iter().fold(0, |v, x| v << 8 | *x as u64) }
fn le(b: &[u8]) -> u64 { b.iter().rev().fold(0, |v, x| v << 8 | *x as u64) }

/// Installs it; the app, as the drawer knows it
pub fn add(m: &Mac, file: &Path, say: Say) -> R<App> {
    let shown = file.file_name().unwrap_or_default().to_string_lossy().to_string(); let kind = file.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let wait = m.root().join(r".xnuwin\incoming"); if wait.exists() { say(0.0, "Removing what an earlier try left".into()); clear(&wait); }
    let r = (|| {
        if !file.exists() { return Err(format!("{} is not there.", file.display())); }
        fs::create_dir_all(&wait).map_err(|e| format!("{}: {e}", wait.display()))?;
        let s = Sink::new(&wait, m.root().join("Applications"));
        match (kind.as_str(), file.is_dir()) {
            ("xip", false) => xip(m, file, &s, say)?,
            ("zip", false) => zip(file, &s, say)?,
            ("app", true) => folder(file, &s, say)?,
            ("dmg", false) => dmg(m, file, &s, say)?,
            ("pkg" | "mpkg", false) => return Err("A .pkg is an installer that runs programs of its own in the Mac, so it cannot be installed here. Open it in the whole Mac.".into()),
            (_, true) => return Err(format!("{shown} is a folder, but not a Mac app: the name of a Mac app's folder ends in .app.")),
            _ => return Err(format!("{shown} is not a file this can install. It takes .dmg, .zip, .xip and .app.")),
        }
        s.finish(&m.root(), say)?;
        // the app may lie in a folder of the archive
        let app = apps_in(&wait).or_else(|| fs::read_dir(&wait).ok()?.flatten().filter(|d| d.path().is_dir()).find_map(|d| apps_in(&d.path()))).ok_or(NOTHING)?;
        let name = app.file_name().unwrap().to_string_lossy().to_string(); let to = m.root().join("Applications").join(&name);
        if to.exists() { return Err(already(&name)); }
        say(0.98, "Into the Applications folder".into());
        for i in 0.. { match fs::rename(&app, &to) { Ok(()) => break, Err(e) if i == 20 => return Err(format!("{name} could not be moved into the Applications folder: {e}")), Err(_) => nap(500) } }      // (a virus scanner may still look at a file)
        log(&format!("{name} installed from {shown}: {} files, {} folders, {} links, {}", s.count(0), s.count(1), s.count(2), gb(s.count(3) as u64)));
        Ok(App::at(&format!("/Applications/{name}")))
    })();
    if wait.exists() { if r.is_err() { say(0.99, "Removing what was unpacked".into()); } clear(&wait); }
    r
}
fn already(name: &str) -> String { format!("{} is in the Mac's Applications folder already. To install it again, remove it there first.", name.trim_end_matches(".app")) }
fn clear(d: &Path) { for _ in 0..4 { if fs::remove_dir_all(long(d)).is_ok() || !d.exists() { return; } nap(500); } log(&format!("{} could not be removed", d.display())); }
fn apps_in(d: &Path) -> Option<PathBuf> { fs::read_dir(d).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("app")) && p.join("Contents").is_dir()) }
/// Refuses at once what would only fail at the end: too little room, or an app of that name there already
fn room(m: &Path, need: u64) -> R<()> {
    let need = need + need / 20 + 1_000_000_000; let free = drive(m).map_or(0, |d| d.free);
    if free < need { return Err(format!("Not enough room: it needs {} free on the Mac's drive, and there are {}.", gb(need), gb(free))); } Ok(())
}

// ---- files as the loader wants them ----
fn long(p: &Path) -> PathBuf { let s = p.to_string_lossy(); if s.starts_with(r"\\") { p.into() } else { format!(r"\\?\{s}").into() } }
/// One name of a Mac path as it is on NTFS: what Windows has no room for in a name becomes U+F000 + itself (loader/bsd.c, bsd_names_win)
pub fn win_name(part: &str) -> String {
    if part == "." || part == ".." { return part.into(); } let last = part.chars().count().max(1) - 1;
    part.chars().enumerate().map(|(i, c)| if matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\\') || (c as u32) < 32 || (i == last && matches!(c, '.' | ' ')) { char::from_u32(0xF000 + c as u32).unwrap() } else { c }).collect()
}
/// A Mac path under the waiting folder. None: the folder itself
fn place(base: &Path, mac: &str) -> Option<PathBuf> {
    let mut o = base.as_os_str().to_string_lossy().to_string(); let mut any = false;
    for part in mac.split('/').filter(|p| !p.is_empty() && *p != ".") { any = true; o.push('\\'); o += &win_name(part); } any.then(|| o.into())
}
/// Shown as 755 without a note about it: programs and scripts (loader/bsd.c, looks_executable)
fn program(b: &[u8]) -> bool { b.len() >= 4 && (matches!(le(&b[..4]) as u32, 0xFEEDFACF | 0xBEBAFECA | 0xBFBAFECA) || &b[..2] == b"#!") }
fn note_mode(p: &Path, mode: u32) -> std::io::Result<()> {
    let mut b = [0u8; 8]; b[4..].copy_from_slice(&(0x8000_0000u32 | mode & 0o7777).to_le_bytes()); let mut s = p.as_os_str().to_os_string(); s.push(":xnuwin.flags"); fs::write(s, b)
}
fn write_file(p: &Path, b: &[u8], mode: u32, time: u64) -> std::io::Result<()> {
    let odd = mode & 0o7777 != if program(b) { 0o755 } else { 0o644 };
    let make = || File::options().write(true).create_new(true).open(p);
    let mut f = match make() { Err(e) if e.kind() == std::io::ErrorKind::NotFound => { fs::create_dir_all(p.parent().unwrap())?; make()? } r => r? };
    f.write_all(b)?; if odd { note_mode(p, mode)?; unsafe { SetFileAttributesW(&HSTRING::from(p), FILE_ATTRIBUTE_NOT_CONTENT_INDEXED).map_err(std::io::Error::from)?; } }      // the mark that says: there is a note (Windows ignores it when a file is made)
    let t = UNIX_EPOCH + Duration::from_secs(time); f.set_times(fs::FileTimes::new().set_modified(t).set_accessed(t))
}
struct Job { path: PathBuf, data: Vec<u8>, packed: Option<(usize, (u32, bool))>, mode: u32, time: u64 }      // packed: deflated, or as it is; its real size and checksum. mode 0: none was given
/// Takes the entries of an archive in their order; eight threads write the files
struct Sink { base: PathBuf, apps: PathBuf, q: Mutex<(VecDeque<Job>, usize, bool)>, more: Condvar, room: Condvar, bad: Mutex<Option<String>>, links: Mutex<Vec<(PathBuf, String)>>, dirs: Mutex<Vec<(PathBuf, u32)>>, same: Mutex<HashMap<Vec<u8>, Same>>, n: Mutex<[usize; 4]>, seen: Mutex<Option<String>> }
#[derive(Default)] struct Same { have: Option<PathBuf>, names: Vec<PathBuf>, empty: bool }
const HOLD: usize = 512 << 20;                             // so many bytes wait for the disk at most
impl Sink {
    fn new(base: &Path, apps: PathBuf) -> Sink { Sink { base: long(base), apps, q: Default::default(), more: Condvar::new(), room: Condvar::new(), bad: Mutex::new(None), links: Default::default(), dirs: Default::default(), same: Default::default(), n: Mutex::new([0; 4]), seen: Default::default() } }
    fn count(&self, i: usize) -> usize { self.n.lock().unwrap()[i] }
    fn at(&self, mac: &str) -> R<Option<PathBuf>> {
        if mac.split('/').any(|p| p == "..") || mac.contains('\0') { return Err(format!("The archive has a path that leads out of its folder: {mac}")); }
        // an app of this name is there already: said at the first of its files, not after all of them
        let mut parts = mac.split('/').filter(|p| !p.is_empty() && *p != "."); if let Some(a) = parts.by_ref().take(2).find(|p| p.to_lowercase().ends_with(".app")) { if !self.seen.lock().unwrap().replace(a.to_string()).is_some_and(|s| s == a) && self.apps.join(a).exists() { return Err(already(a)); } }
        Ok(place(&self.base, mac))
    }
    fn fail(&self, s: String) { self.bad.lock().unwrap().get_or_insert(s); self.room.notify_all(); }
    fn check(&self) -> R<()> { if let Some(e) = &*self.bad.lock().unwrap() { return Err(e.clone()); } if cancelled() { Err("cancelled".into()) } else { Ok(()) } }
    /// Runs `read` with the writing threads beside it, and waits until all is written
    fn with(&self, read: impl FnOnce() -> R<()>) -> R<()> {
        self.q.lock().unwrap().2 = false;
        let r = std::thread::scope(|t| { for _ in 0..8 { t.spawn(|| self.write()); } let r = read(); self.q.lock().unwrap().2 = true; self.more.notify_all(); r });
        r?; self.check()
    }
    fn write(&self) { loop {
        let j = { let mut q = self.q.lock().unwrap(); loop { if let Some(j) = q.0.pop_front() { break j; } if q.2 { return; } q = self.more.wait(q).unwrap(); } };
        let n = j.data.len(); let mut j = j;
        if let (Some((size, sum)), true) = (j.packed, self.check().is_ok()) { match (if sum.1 { inflate(&j.data, size) } else { Some(std::mem::take(&mut j.data)) }).filter(|d| d.len() == size && crc(d) == sum.0) { Some(d) => j.data = d, None => self.fail(BROKEN.into()) } }
        if j.mode == 0 { j.mode = if program(&j.data) { 0o755 } else { 0o644 }; }
        if self.check().is_ok() { if let Err(e) = write_file(&j.path, &j.data, j.mode, j.time) { self.fail(format!("{} could not be written: {e}", j.path.display())); } }
        self.q.lock().unwrap().1 -= n; self.room.notify_all();
    } }
    fn file(&self, mac: &str, data: Vec<u8>, mode: u32, time: u64) -> R<()> { self.later(mac, data, None, mode, time) }
    fn later(&self, mac: &str, data: Vec<u8>, packed: Option<(usize, (u32, bool))>, mode: u32, time: u64) -> R<()> {
        self.check()?; let Some(path) = self.at(mac)? else { return Ok(()) }; { let mut n = self.n.lock().unwrap(); n[0] += 1; n[3] += packed.map_or(data.len(), |p| p.0); }
        let mut q = self.q.lock().unwrap(); while q.1 > 0 && q.1 + data.len() > HOLD { q = self.room.wait_timeout(q, Duration::from_millis(500)).unwrap().0; if self.bad.lock().unwrap().is_some() || cancelled() { drop(q); return self.check(); } }
        q.1 += data.len(); q.0.push_back(Job { path, data, packed, mode, time }); drop(q); self.more.notify_one(); Ok(())
    }
    /// A file with several names. Apple's .xip gives its content under one of them only; under the others stands filler of the same size: "NULLcanary" and zeros
    fn shared(&self, key: &[u8], mac: &str, data: Vec<u8>, mode: u32, time: u64) -> R<()> {
        let Some(p) = self.at(mac)? else { return Ok(()) }; const F: &[u8] = b"NULLcanary"; let k = data.len().min(F.len());
        let filler = data[..k] == F[..k] && data[k..].iter().all(|b| *b == 0); let mut s = self.same.lock().unwrap(); let e = s.entry(key.to_vec()).or_default();
        if filler || e.have.is_some() { e.names.push(p); e.empty |= data.is_empty(); drop(s); self.n.lock().unwrap()[0] += 1; return self.check(); }
        e.have = Some(p); drop(s); self.file(mac, data, mode, time)
    }
    fn dir(&self, mac: &str, mode: u32) -> R<()> {
        let Some(p) = self.at(mac)? else { return Ok(()) }; let bad = |e: std::io::Error| format!("{} could not be made: {e}", p.display()); fs::create_dir_all(&p).map_err(bad)?; self.n.lock().unwrap()[1] += 1;
        if mode & 0o7777 != 0o755 { self.dirs.lock().unwrap().push((p, mode)); } Ok(())      // (noted at the end: what is made in a folder with the mark gets the mark too)
    }
    fn link(&self, mac: &str, target: &str) -> R<()> { if let Some(p) = self.at(mac)? { self.links.lock().unwrap().push((p, target.into())); self.n.lock().unwrap()[2] += 1; } Ok(()) }
    /// The other names of files, then the links: Windows wants to know whether a link leads to a folder, so each waits until its target is there
    fn finish(&self, root: &Path, say: Say) -> R<()> {
        say(0.95, "Its links".into());
        for (p, mode) in self.dirs.lock().unwrap().iter() { note_mode(p, *mode).map_err(|e| format!("{}: {e}", p.display()))?; unsafe { let _ = SetFileAttributesW(&HSTRING::from(p.as_path()), FILE_ATTRIBUTE_NOT_CONTENT_INDEXED | FILE_ATTRIBUTE_DIRECTORY); } }
        for (_, s) in self.same.lock().unwrap().iter() {
            let first = match &s.have { Some(p) => p.clone(), None if s.empty => { write_file(&s.names[0], &[], 0o644, 0).map_err(|e| e.to_string())?; s.names[0].clone() } None => return Err(format!("The archive has no content for {}.", s.names[0].display())) };
            for n in s.names.iter().filter(|n| **n != first) { if let Some(d) = n.parent() { let _ = fs::create_dir_all(d); } fs::hard_link(&first, n).or_else(|_| fs::copy(&first, n).map(|_| ())).map_err(|e| format!("{}: {e}", n.display()))?; }      // (Windows allows 1,023 more names)
        }
        let mut todo = std::mem::take(&mut *self.links.lock().unwrap()); let mut own = false;
        for last in [false; 16].into_iter().chain([true]) {
            let before = todo.len(); let mut later = Vec::new();
            for (p, t) in todo {
                self.check()?; let win = t.split('/').map(win_name).collect::<Vec<_>>().join("\\"); let whole = if t.starts_with('/') { long(root).join(win.trim_start_matches('\\')) } else { real(&p.parent().unwrap().join(&win)) };
                let dir = fs::metadata(&whole).ok().map(|m| m.is_dir()); if dir.is_none() && !last && !own { later.push((p, t)); continue; }      // (dangling ones at the end: they are so on a Mac too)
                if let Some(d) = p.parent() { let _ = fs::create_dir_all(d); }
                let to = if t.starts_with('/') { root.join(win.trim_start_matches('\\')).to_string_lossy().to_string() } else { win };
                if !own { let ok = unsafe { CreateSymbolicLinkW(&HSTRING::from(p.as_path()), &HSTRING::from(to), SYMBOLIC_LINK_FLAGS(2 | dir.unwrap_or(false) as u32)) }; if ok { continue; }
                    let e = std::io::Error::last_os_error(); if e.raw_os_error() != Some(1314) { return Err(format!("The link {} could not be made: {e}", p.display())); } own = true; }      // Windows without Developer Mode: xnuwin's own links
                let mut s = p.as_os_str().to_os_string(); s.push(".xnuwin-link"); fs::write(&s, &t).map_err(|e| format!("{}: {e}", s.to_string_lossy()))?;
            }
            todo = later; if todo.is_empty() { break; } if todo.len() == before && !last { todo.sort(); }
        }
        if own { let _ = fs::write(root.join(r".xnuwin\shim-links"), ""); } Ok(())
    }
}
/// "a\b\..\c" as "a\c": a path that begins with \\?\ is taken as it stands
fn real(p: &Path) -> PathBuf { let mut o = PathBuf::new(); for c in p.components() { match c { std::path::Component::ParentDir => { o.pop(); } std::path::Component::CurDir => {} c => o.push(c.as_os_str()) } } o }

// ---- .xip: Apple's archive (xar) with a signature, in it "Content": blocks of xz (pbzx), in them an old cpio ----
struct Xar { f: File, heap: u64, toc: String, raw: Vec<u8> }
fn tag<'a>(s: &'a str, t: &str) -> Option<&'a str> { let i = s.find(&format!("<{t}>")).map(|i| i + t.len() + 2).or_else(|| { let i = s.find(&format!("<{t} "))?; Some(i + s[i..].find('>')? + 1) })?; Some(s[i..i + s[i..].find(&format!("</{t}>"))?].trim()) }
fn style<'a>(s: &'a str, t: &str) -> &'a str { s.find(&format!("<{t} ")).and_then(|i| s[i..].split_once("style=\"")?.1.split('"').next()).unwrap_or("") }
impl Xar {
    fn open(p: &Path) -> R<Xar> {
        let bad = || "This file is damaged or not complete. Please download it again.".to_string();
        let f = File::options().read(true).share_mode(1).open(p).map_err(|e| if e.raw_os_error() == Some(32) { "Another program still writes this file. Is the download complete?".into() } else { format!("The file could not be read: {e}") })?;      // (nobody changes it between the check and the unpacking)
        let mut h = [0u8; 28]; f.seek_read(&mut h, 0).map_err(|_| bad())?; if &h[..4] != b"xar!" { return Err(bad()); }
        let (head, packed, size) = (be(&h[4..6]), be(&h[8..16]), be(&h[16..24])); if packed > 64 << 20 || size > 256 << 20 { return Err(bad()); }
        let mut raw = vec![0; packed as usize]; at(&f, &mut raw, head).map_err(|_| bad())?; let toc = String::from_utf8(zlib(&raw, size as usize).ok_or_else(bad)?).map_err(|_| bad())?;
        Ok(Xar { f, heap: head + packed, toc, raw })
    }
    fn part(&self, s: &str) -> R<(u64, u64)> { let n = |t| tag(s, t)?.parse::<u64>().ok(); n("offset").zip(n("length").or_else(|| n("size"))).map(|(o, l)| (self.heap + o, l)).ok_or("The file's list of contents cannot be read.".into()) }
    /// Signed by Apple? The signature over the list of contents, and the certificates up to Apple's own root
    fn signed(&self) -> R<()> {
        let no = |s: &str| format!("Apple's signature on this file is not right, so it is not installed. Please download it again from Apple. ({s})");
        let c = &self.toc[self.toc.find("<checksum ").ok_or_else(|| no("none"))?..]; let kind = style(c, "checksum"); let (o, l) = self.part(tag(c, "checksum").unwrap_or(""))?; if l > 64 { return Err(no("checksum")); }
        let mut kept = vec![0; l as usize]; at(&self.f, &mut kept, o).map_err(|_| no("checksum"))?; let mut h = Hash::new(kind).ok_or_else(|| no("kind"))?; h.add(&self.raw); if h.end() != kept { return Err(no("the list of contents was changed")); }
        let s = self.toc.split("<signature ").skip(1).find(|s| s.split('>').next().is_some_and(|a| a.contains("\"RSA\""))).ok_or_else(|| no("no signature"))?; let s = &s[..s.find("</signature>").unwrap_or(s.len())]; let (o, l) = self.part(s)?; if l > 4096 { return Err(no("signature")); }
        let mut sig = vec![0; l as usize]; at(&self.f, &mut sig, o).map_err(|_| no("signature"))?;
        let certs: Vec<Vec<u8>> = s.split("<X509Certificate>").skip(1).filter_map(|c| base64(c.split('<').next()?)).collect();
        chain(&certs, &kept, &sig, kind).map_err(no)
    }
}
fn at(f: &File, b: &mut [u8], mut o: u64) -> std::io::Result<()> { let mut n = 0; while n < b.len() { let k = f.seek_read(&mut b[n..], o)?; if k == 0 { return Err(std::io::ErrorKind::UnexpectedEof.into()); } n += k; o += k as u64; } Ok(()) }
fn base64(s: &str) -> Option<Vec<u8>> {
    let (mut o, mut v, mut n) = (Vec::new(), 0u32, 0); for c in s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        v = v << 6 | match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' => 62, b'/' => 63, _ => return None } as u32; n += 6; if n >= 8 { n -= 8; o.push((v >> n) as u8); } } Some(o)
}
struct Hash(BCRYPT_HASH_HANDLE, usize);
impl Hash {
    fn new(kind: &str) -> Option<Hash> { let (a, n) = match kind.replace('-', "").to_lowercase().as_str() { "sha1" => (BCRYPT_SHA1_ALG_HANDLE, 20), "sha256" => (BCRYPT_SHA256_ALG_HANDLE, 32), "sha512" => (BCRYPT_SHA512_ALG_HANDLE, 64), _ => return None }; let mut h = BCRYPT_HASH_HANDLE::default(); unsafe { BCryptCreateHash(a, &mut h, None, None, 0) }.is_ok().then_some(Hash(h, n)) }
    fn add(&mut self, b: &[u8]) { unsafe { let _ = BCryptHashData(self.0, b, 0); } }
    fn end(self) -> Vec<u8> { let mut o = vec![0; self.1]; unsafe { let _ = BCryptFinishHash(self.0, &mut o, 0); let _ = BCryptDestroyHash(self.0); } o }
}
/// Apple Root CA and Apple Root CA - G2, by the SHA-256 that Apple publishes (apple.com/certificateauthority)
const ROOTS: [&str; 2] = ["b0b1730ecbc7ff4505142c49f1295e6eda6bcaed7e2c68c5be91b5a11001f024", "c2b9b042dd57830e7d117dac55ac8ae19407d38e41d88f3215bc3a890444a050"];
fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }
fn chain(der: &[Vec<u8>], hash: &[u8], sig: &[u8], kind: &str) -> Result<(), &'static str> { unsafe {
    if der.len() < 2 || der.len() > 6 || !ROOTS.contains(&hex(&sha256(der.last().unwrap())).as_str()) { return Err("not from Apple's root"); }
    let c: Vec<*mut CERT_CONTEXT> = der.iter().map(|d| CertCreateCertificateContext(X509_ASN_ENCODING, d)).collect(); if c.iter().any(|x| x.is_null()) { return Err("a certificate cannot be read"); }
    let r = (|| {
        // each one signed by the next, and the next one allowed to do that: a developer's certificate is signed by Apple too, but may not sign others
        for w in c.windows(2) {
            if CryptVerifyCertificateSignatureEx(None, X509_ASN_ENCODING, CRYPT_VERIFY_CERT_SIGN_SUBJECT_CERT, w[0] as _, CRYPT_VERIFY_CERT_SIGN_ISSUER_CERT, Some(w[1] as _), CRYPT_VERIFY_CERT_FLAGS(0), None).is_err() { return Err("a certificate is not signed by the next one"); }
            let i = &*(*w[1]).pCertInfo; let e = CertFindExtension(windows::core::s!("2.5.29.19"), std::slice::from_raw_parts(i.rgExtension, i.cExtension as usize)); if e.is_null() { return Err("a certificate may not sign others"); }
            let v = &(*e).Value; let (mut b, mut n) = (CERT_BASIC_CONSTRAINTS2_INFO::default(), size_of::<CERT_BASIC_CONSTRAINTS2_INFO>() as u32);
            if CryptDecodeObject(X509_ASN_ENCODING, PCSTR(X509_BASIC_CONSTRAINTS2.0), std::slice::from_raw_parts(v.pbData, v.cbData as usize), 0, Some(&mut b as *mut _ as _), &mut n).is_err() || !b.fCA.as_bool() { return Err("a certificate may not sign others"); }
        }
        let mut o = [0u16; 128]; let n = CertGetNameStringW(c[0], CERT_NAME_ATTR_TYPE, 0, Some(windows::core::s!("2.5.4.10").0 as _), Some(&mut o)); if String::from_utf16_lossy(&o[..(n as usize).saturating_sub(1)]) != "Apple Inc." { return Err("signed by somebody else, not by Apple"); }
        let mut k = BCRYPT_KEY_HANDLE::default(); if CryptImportPublicKeyInfoEx2(X509_ASN_ENCODING, &(*(*c[0]).pCertInfo).SubjectPublicKeyInfo, CRYPT_IMPORT_PUBLIC_KEY_FLAGS(0), None, &mut k).is_err() { return Err("no key"); }
        let p = BCRYPT_PKCS1_PADDING_INFO { pszAlgId: match kind.replace('-', "").to_lowercase().as_str() { "sha1" => BCRYPT_SHA1_ALGORITHM, "sha256" => BCRYPT_SHA256_ALGORITHM, _ => BCRYPT_SHA512_ALGORITHM } };
        let ok = BCryptVerifySignature(k, Some(&p as *const _ as _), hash, sig, BCRYPT_PAD_PKCS1).is_ok(); let _ = BCryptDestroyKey(k); if ok { Ok(()) } else { Err("the signature does not fit") }
    })();
    for x in c { let _ = CertFreeCertificateContext(Some(x)); } r
} }
/// A package (.pkg) signed by Apple, with everything in it as it was signed?
pub fn apples(file: &Path) -> R<()> {
    let mut x = Xar::open(file)?; x.signed()?; let toc = x.toc.clone(); let mut b = vec![0u8; 4 << 20]; let bad = || "This file is damaged.".to_string();
    for d in toc.split("<data>").skip(1).map(|d| d.split("</data>").next().unwrap_or("")) {
        let (o, mut n) = x.part(d)?; let mut sum = Hash::new(style(d, "archived-checksum")).ok_or_else(bad)?; x.f.seek(SeekFrom::Start(o)).map_err(|_| bad())?;
        while n > 0 { let k = n.min(b.len() as u64) as usize; x.f.read_exact(&mut b[..k]).map_err(|_| bad())?; sum.add(&b[..k]); n -= k as u64; }
        if hex(&sum.end()) != tag(d, "archived-checksum").unwrap_or("").to_lowercase() { return Err(bad()); }
    } Ok(())
}
fn xip(m: &Mac, file: &Path, s: &Sink, say: Say) -> R<()> {
    let bad = || "This file is damaged or not complete. Please download it again.".to_string();
    say(0.0, "Checking Apple's signature".into()); let mut x = Xar::open(file)?; x.signed()?;
    let toc = x.toc.clone(); let c = toc.split("<file ").skip(1).find(|f| tag(f, "name") == Some("Content")).ok_or(NOTHING)?; let d = tag(c, "data").ok_or_else(bad)?; let (o, l) = x.part(d)?;
    // how much comes out of it: the sizes that stand before each block
    let mut h = [0u8; 16]; at(&x.f, &mut h[..12], o).map_err(|_| bad())?; if &h[..4] != b"pbzx" { return Err("This kind of .xip cannot be unpacked here.".into()); }
    let (mut p, mut all) = (o + 12, 0u64); while p + 16 <= o + l { at(&x.f, &mut h, p).map_err(|_| bad())?; all += be(&h[..8]); let n = be(&h[8..]); if n > 1 << 30 { return Err(bad()); } p += 16 + n; } if p != o + l { return Err(bad()); }
    room(&m.dir, all)?; log(&format!("{}: {} packed, {} unpacked", file.display(), gb(l), gb(all)));
    // the whole of it is what Apple signed
    let mut sum = Hash::new(style(d, "archived-checksum")).ok_or_else(bad)?; let mut b = vec![0u8; 8 << 20]; let mut n = 0; x.f.seek(SeekFrom::Start(o)).map_err(|_| bad())?;
    while n < l { if cancelled() { return Err("cancelled".into()); } let k = (l - n).min(b.len() as u64) as usize; x.f.read_exact(&mut b[..k]).map_err(|_| bad())?; sum.add(&b[..k]); n += k as u64; say(0.1 * n as f64 / l as f64, format!("Checking the file: {} of {}", gb(n), gb(l))); }
    if hex(&sum.end()) != tag(d, "archived-checksum").unwrap_or("").to_lowercase() { return Err(bad()); }
    // unpacked by xnuwin-setup on all processors, its files taken out of the pipe
    let mut c = helper(m, &["pbzx", &o.to_string(), &l.to_string()], &x.f)?;
    let mut from = BufReader::with_capacity(4 << 20, c.stdout.take().unwrap());
    let r = s.with(|| cpio(&mut from, s, &mut |n| say(0.1 + 0.85 * n as f64 / all.max(1) as f64, format!("Unpacking {} of {}", gb(n), gb(all))))); drop(from);
    if r.is_err() { let _ = c.kill(); } let e = c.wait().is_ok_and(|e| e.success()); r?; if e { Ok(()) } else { Err(bad()) }
}
/// xnuwin-setup.exe with this file as its input; what it says goes to logs\unpack.log
fn helper(m: &Mac, args: &[&str], file: &File) -> R<std::process::Child> {
    let said = File::create(m.logs().join("unpack.log")).map(Stdio::from).unwrap_or_else(|_| Stdio::null()); let file = file.try_clone().map_err(|e| e.to_string())?;
    Command::new(m.out().join("xnuwin-setup.exe")).args(args).stdin(Stdio::from(file)).stdout(Stdio::piped()).stderr(said).creation_flags(0x0800_0000).spawn().map_err(|e| format!("xnuwin-setup.exe could not start: {e}"))
}

// ---- .dmg: a disk image; xnuwin-setup finds the apps in it (setup/dmg.c) and gives them as a cpio ----
fn dmg(m: &Mac, file: &Path, s: &Sink, say: Say) -> R<()> {
    say(0.0, "Reading the disk image".into()); let f = File::options().read(true).share_mode(1).open(file).map_err(|e| format!("The file could not be read: {e}"))?; let len = f.metadata().map_err(|e| e.to_string())?.len();
    let mut k = [0u8; 512]; if len > 1024 && at(&f, &mut k, len - 512).is_ok() && &k[..4] == b"koly" { room(&m.dir, be(&k[0x1ec..0x1f4]).saturating_mul(1024).min(1 << 50))?; }      // (the volume, and the apps out of it)
    let mut c = helper(m, &["dmgapps", &m.root().join(r".xnuwin\incoming.volume").to_string_lossy()], &f)?; let mut from = BufReader::with_capacity(4 << 20, c.stdout.take().unwrap());
    let mut n = [0u8; 8]; let r = if from.read_exact(&mut n).is_ok() { let all = le(&n); s.with(|| cpio(&mut from, s, &mut |n| say(0.3 + 0.65 * n as f64 / all.max(1) as f64, format!("Unpacking {} of {}", gb(n), gb(all))))) } else { Ok(()) }; drop(from);
    if r.is_err() && cancelled() { let _ = c.kill(); }
    match c.wait().ok().and_then(|e| e.code()) {
        Some(0) => r, _ if cancelled() => Err("cancelled".into()), Some(2) => Err(NOTHING.into()), Some(3) => Err("There is an installer (.pkg) in this .dmg, not an app. It runs programs of its own in the Mac, so it cannot be installed here.".into()),
        Some(4) => Err("This .dmg is locked with a password, which this program cannot ask for.".into()), Some(5) => Err("This .dmg wants you to accept its maker's agreement first, and this program cannot show it yet. If the maker offers the app as a .zip too, take that one.".into()),
        _ => Err(match r { Err(e) if !e.starts_with("The archive in") => e, _ => format!("This .dmg is damaged, or of a kind that cannot be read here. What was found is in {}.", m.logs().join("unpack.log").display()) }),
    }
}
/// Old ASCII cpio (070707): a header of octal numbers, the name, the content
fn cpio(f: &mut impl Read, s: &Sink, far: &mut dyn FnMut(u64)) -> R<()> {
    let bad = || "The archive in this file cannot be read.".to_string(); let (mut done, mut told) = (0u64, 0u64);
    loop {
        s.check()?; let mut h = [0u8; 76]; f.read_exact(&mut h).map_err(|_| bad())?; if &h[..6] != b"070707" { return Err(bad()); }
        let oct = |a: usize, b: usize| std::str::from_utf8(&h[a..b]).ok().and_then(|x| u64::from_str_radix(x, 8).ok()).ok_or_else(bad); let (mode, links, time, nl, size) = (oct(18, 24)? as u32, oct(36, 42)?, oct(48, 59)?, oct(59, 65)?, oct(65, 76)?);
        let mut n = vec![0u8; nl as usize]; f.read_exact(&mut n).map_err(|_| bad())?; n.pop(); let name = String::from_utf8(n).map_err(|_| bad())?; if name == "TRAILER!!!" { break; }
        let mut d = Vec::new(); d.try_reserve_exact(size as usize).map_err(|_| "Windows has not enough memory for this file.".to_string())?; if f.take(size).read_to_end(&mut d).map_err(|_| bad())? as u64 != size { return Err(bad()); }
        done += 76 + nl + size; if done > told + (32 << 20) { told = done; far(done); }
        match mode & 0o170000 { 0o040000 => s.dir(&name, mode)?, 0o120000 => s.link(&name, &String::from_utf8(d).map_err(|_| bad())?)?, 0o100000 if links > 1 => s.shared(&h[6..18], &name, d, mode, time)?, 0o100000 => s.file(&name, d, mode & 0o7777 | 0o100000, time)?, _ => {} }
    }
    std::io::copy(f, &mut std::io::sink()).map_err(|_| bad())?; Ok(())
}

// ---- .zip ----
const BROKEN: &str = "This .zip is damaged or not complete. Please download it again.";
fn zip(file: &Path, s: &Sink, say: Say) -> R<()> {
    let bad = || BROKEN.to_string(); let f = File::open(file).map_err(|e| format!("The file could not be read: {e}"))?; let len = f.metadata().map_err(|_| bad())?.len();
    let k = len.min(66_000); let mut t = vec![0; k as usize]; at(&f, &mut t, len - k).map_err(|_| bad())?; let e = t.windows(4).rposition(|w| w == b"PK\x05\x06").filter(|e| e + 22 <= t.len()).ok_or_else(bad)?;
    let (mut n, mut size, mut o) = (le(&t[e + 10..e + 12]), le(&t[e + 12..e + 16]), le(&t[e + 16..e + 20]));
    if e >= 20 && &t[e - 20..e - 16] == b"PK\x06\x07" { let mut z = [0; 56]; at(&f, &mut z, le(&t[e - 12..e - 4])).map_err(|_| bad())?; if &z[..4] == b"PK\x06\x06" { (n, size, o) = (le(&z[32..40]), le(&z[40..48]), le(&z[48..56])); } }
    if size > 1 << 30 || o + size > len { return Err(bad()); } let mut c = vec![0; size as usize]; at(&f, &mut c, o).map_err(|_| bad())?;
    struct E { name: String, how: u64, packed: u64, size: u64, at: u64, mode: u32, time: u64, crc: u32 } let (mut v, mut p) = (Vec::new(), 0);
    for _ in 0..n {
        if c.len() < p + 46 || &c[p..p + 4] != b"PK\x01\x02" { return Err(bad()); } let g = |a: usize, b: usize| le(&c[p + a..p + b]); let (nl, xl, cl) = (g(28, 30) as usize, g(30, 32) as usize, g(32, 34) as usize); if c.len() < p + 46 + nl + xl + cl { return Err(bad()); }
        let (mut packed, mut size, mut from) = (g(20, 24), g(24, 28), g(42, 46)); let name = String::from_utf8_lossy(&c[p + 46..p + 46 + nl]).to_string();
        let x = &c[p + 46 + nl..p + 46 + nl + xl]; let mut q = 0; while q + 4 <= x.len() { let l = le(&x[q + 2..q + 4]) as usize; if le(&x[q..q + 2]) == 1 && q + 4 + l <= x.len() { let mut w = x[q + 4..q + 4 + l].chunks_exact(8); for v in [&mut size, &mut packed, &mut from] { if *v == 0xffff_ffff { *v = le(w.next().ok_or_else(bad)?); } } } q += 4 + l; }
        if g(8, 10) & 1 == 1 { return Err("This .zip is locked with a password. Unpack it in the Mac.".into()); }
        let mode = if g(4, 6) >> 8 == 3 || g(4, 6) >> 8 == 19 { g(40, 42) as u32 } else { 0 }; let (d, t) = (g(14, 16) as i64, g(12, 14)); let (y, mo, day) = (1980 + (d >> 9), (d >> 5 & 15).clamp(1, 12), (d & 31).max(1));
        let a = y - (mo <= 2) as i64; let days = a / 4 - a / 100 + a / 400 + 365 * a + (153 * ((mo + 9) % 12) + 2) / 5 + day - 1 - 719468; let time = (days * 86400) as u64 + (t >> 11) * 3600 + (t >> 5 & 63) * 60 + (t & 31) * 2;
        if !name.starts_with("__MACOSX/") && !name.ends_with(".DS_Store") { v.push(E { name, how: g(10, 12), packed, size, at: from, mode, time, crc: g(16, 20) as u32 }); } p += 46 + nl + xl + cl;
    }
    if !v.iter().any(|e| e.name.split('/').any(|p| p.to_lowercase().ends_with(".app"))) { return Err(NOTHING.into()); }
    let all: u64 = v.iter().map(|e| e.size).sum(); room(&s.base, all)?; let mut done = 0;
    s.with(|| { for e in &v {
        s.check()?; let kind = e.mode & 0o170000; if e.name.ends_with('/') || kind == 0o040000 { s.dir(&e.name, if e.mode & 0o777 == 0 { 0o755 } else { e.mode })?; continue; }
        let mut h = [0; 30]; at(&f, &mut h, e.at).map_err(|_| bad())?; if &h[..4] != b"PK\x03\x04" || e.packed > len { return Err(bad()); } let mut b = vec![0; e.packed as usize]; at(&f, &mut b, e.at + 30 + le(&h[26..28]) + le(&h[28..30])).map_err(|_| bad())?;
        if e.how != 0 && e.how != 8 { return Err("This .zip is packed in a way that cannot be read here. Unpack it in the Mac.".into()); }
        done += e.size; say(0.95 * done as f64 / all.max(1) as f64, format!("Unpacking {} of {}", gb(done), gb(all)));
        if kind == 0o120000 { let d = if e.how == 8 { inflate(&b, e.size as usize).ok_or_else(bad)? } else { b }; s.link(&e.name, &String::from_utf8(d).map_err(|_| bad())?)?; } else { s.later(&e.name, b, Some((e.size as usize, (e.crc, e.how == 8))), if e.mode & 0o777 == 0 { 0 } else { e.mode }, e.time)?; }
    } Ok(()) })
}
fn crc(b: &[u8]) -> u32 { static T: std::sync::OnceLock<Vec<u32>> = std::sync::OnceLock::new(); let t = T.get_or_init(|| (0..256u32).map(|i| (0..8).fold(i, |c, _| if c & 1 == 1 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 })).collect()); !b.iter().fold(!0, |c, x| c >> 8 ^ t[((c ^ *x as u32) & 255) as usize]) }

// ---- an .app folder ----
fn folder(dir: &Path, s: &Sink, say: Say) -> R<()> {
    if !dir.join("Contents").is_dir() { return Err("This folder is not a complete Mac app: it has no Contents folder.".into()); }
    let name = dir.file_name().unwrap().to_string_lossy().to_string(); let (mut v, mut todo, mut all) = (Vec::new(), vec![(dir.to_path_buf(), name)], 0u64);
    while let Some((d, mac)) = todo.pop() {
        if cancelled() { return Err("cancelled".into()); } v.push((d.clone(), mac.clone(), None));
        for e in fs::read_dir(long(&d)).map_err(|e| format!("{}: {e}", d.display()))? { let e = e.map_err(|e| e.to_string())?; let n = format!("{mac}/{}", e.file_name().to_string_lossy()); let t = e.metadata().map_err(|e| e.to_string())?;
            if t.file_type().is_symlink() { let l = fs::read_link(e.path()).map_err(|e| e.to_string())?; if l.is_absolute() { return Err(format!("{n} is a link that leads out of the app.")); } v.push((l, n, Some(None))); }
            else if t.is_dir() { todo.push((e.path(), n)); }
            else { if mac.ends_with(".framework/Versions") && n.ends_with("/Current") { return Err("This app was unpacked by a program that does not know a Mac's links, so it is damaged. Drop the .zip itself here instead.".into()); } all += t.len(); v.push((e.path(), n, Some(Some(t.last_write_time())))); } }
    }
    room(&s.base, all)?; let mut done = 0;
    s.with(|| { for (p, mac, what) in &v { match what { None => s.dir(mac, 0o755)?, Some(None) => s.link(mac, &p.to_string_lossy().replace('\\', "/"))?,
        Some(Some(t)) => { let d = fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?; done += d.len() as u64; say(0.95 * done as f64 / all.max(1) as f64, format!("Copying {} of {}", gb(done), gb(all))); let mode = if program(&d) { 0o755 } else { 0o644 }; s.file(mac, d, mode, (t / 10_000_000).saturating_sub(11_644_473_600))?; } } } Ok(()) })
}

// ---- deflate ----
pub fn zlib(b: &[u8], size: usize) -> Option<Vec<u8>> { inflate(b.get(2..)?, size).filter(|o| o.len() == size) }
struct Codes { count: [u16; 16], sym: Vec<u16> }
fn codes(l: &[u8]) -> Codes { let mut count = [0u16; 16]; for x in l { count[*x as usize] += 1; } count[0] = 0; let mut o = [0usize; 16]; for i in 1..16 { o[i] = o[i - 1] + count[i - 1] as usize; } let mut sym = vec![0; l.len()]; for (i, x) in l.iter().enumerate() { if *x > 0 { sym[o[*x as usize]] = i as u16; o[*x as usize] += 1; } } Codes { count, sym } }
struct Bits<'a> { b: &'a [u8], p: usize, v: u32, n: u32 }
impl Bits<'_> {
    fn take(&mut self, k: u32) -> Option<u32> { while self.n < k { self.v |= (*self.b.get(self.p)? as u32) << self.n; self.p += 1; self.n += 8; } let r = self.v & ((1u32 << k) - 1); self.v >>= k; self.n -= k; Some(r) }
    fn code(&mut self, c: &Codes) -> Option<usize> { let (mut code, mut first, mut i) = (0i32, 0i32, 0i32); for l in 1..16 { code |= self.take(1)? as i32; let n = c.count[l] as i32; if code - n < first { return Some(c.sym[(i + code - first) as usize] as usize); } i += n; first = (first + n) << 1; code <<= 1; } None }
}
/// RFC 1951; at most `most` bytes come out
pub fn inflate(b: &[u8], most: usize) -> Option<Vec<u8>> {
    const L: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258]; const LX: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
    const D: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
    let (mut s, mut o) = (Bits { b, p: 0, v: 0, n: 0 }, Vec::new()); o.try_reserve_exact(most).ok()?;
    loop {
        let last = s.take(1)?; let (lit, dist) = match s.take(2)? {
            0 => { s.v = 0; s.n = 0; let n = le(b.get(s.p..s.p + 2)?) as usize; s.p += 4; if o.len() + n > most { return None; } o.extend_from_slice(b.get(s.p..s.p + n)?); s.p += n; if last == 1 { return Some(o); } continue; }
            1 => { let mut l = [8u8; 288]; l[144..256].fill(9); l[256..280].fill(7); (codes(&l), codes(&[5; 30])) }
            2 => {
                let (n, d, c) = (s.take(5)? as usize + 257, s.take(5)? as usize + 1, s.take(4)? as usize + 4); let mut l = [0u8; 19]; for i in [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15].into_iter().take(c) { l[i] = s.take(3)? as u8; }
                let h = codes(&l); let mut l: Vec<u8> = Vec::new(); while l.len() < n + d { match s.code(&h)? { x @ 0..=15 => l.push(x as u8), 16 => { let x = *l.last()?; let k = s.take(2)? + 3; l.extend((0..k).map(|_| x)); } 17 => { let k = s.take(3)? + 3; l.extend((0..k).map(|_| 0)); } _ => { let k = s.take(7)? + 11; l.extend((0..k).map(|_| 0)); } } }
                if l.len() != n + d { return None; } (codes(&l[..n]), codes(&l[n..]))
            }
            _ => return None };
        loop { match s.code(&lit)? { x @ 0..=255 => { if o.len() == most { return None; } o.push(x as u8); } 256 => break, x => {
            let i = x - 257; let n = *L.get(i)? as usize + s.take(LX[i] as u32)? as usize; let j = s.code(&dist)?; let far = *D.get(j)? as usize + s.take(if j < 4 { 0 } else { j as u32 / 2 - 1 })? as usize;
            if far > o.len() || o.len() + n > most { return None; } let from = o.len() - far; for k in 0..n { o.push(o[from + k]); } } } }
        if last == 1 { return Some(o); }
    }
}
