// What a PC can never use, cut out of Apple's system archive where it lies: the file keeps its length and its places and gets
// holes, which take no disk space. In programs for two processors that is the part for Apple's (all but its header and load
// commands, which macOS's loader checks before it takes the other part); and kernels, kernel extensions' code, the drivers of graphics cards that macOS sees none of,
// firmware, and the templates for a new disk. 4.2 GB of the 16.9.  (tools\xnuwin\holes.py is the same, for trying out)
use std::{collections::HashSet, fs::File, os::windows::{fs::FileExt, io::AsRawHandle}, path::Path};

#[link(name = "kernel32")]
extern "system" { fn DeviceIoControl(h: *mut std::ffi::c_void, code: u32, i: *const u8, ni: u32, o: *mut u8, no: u32, got: *mut u32, ov: *mut u8) -> i32; }

const ARM: u32 = 0x0100000C; const INTEL: u32 = 0x01000007;

fn never(p: &str) -> bool {
    if p == "/usr/bin/mpsgraphtool" || p.starts_with("/usr/standalone/") { return true; }
    let Some(r) = p.strip_prefix("/System/Library/") else { return false };
    if ["Templates/", "KernelCollections/", "Kernels/"].iter().any(|d| r.starts_with(d)) { return true; }
    let Some(r) = r.strip_prefix("Extensions/") else { return false };
    if ["AGX", "AMD", "AppleIntel"].iter().any(|d| r.starts_with(d)) { return true; }
    let v: Vec<&str> = r.split('/').collect();                  // Name.kext/Contents/[PlugIns/Name.kext/Contents/]MacOS/...: code for the kernel, not its plug-ins for programs
    v.len() > 3 && v[0].ends_with(".kext") && (v[2] == "MacOS" || (v.len() > 6 && v[2] == "PlugIns" && v[3].ends_with(".kext") && v[5] == "MacOS"))
}

// How much of a program stays at its start: header and load commands, in whole blocks (all of it, if it does not look like one)
fn keep(f: &File, at: u64) -> u64 {
    let mut h = [0u8; 32]; if f.seek_read(&mut h, at).unwrap_or(0) < 32 || h[..4] != [0xcf, 0xfa, 0xed, 0xfe] { return u64::MAX; }
    (32 + u32::from_le_bytes(h[20..24].try_into().unwrap()) as u64).div_ceil(4096) * 4096
}

/// The bytes given back
pub fn cut(system: &Path) -> Result<u64, String> {
    let e = |w: &str| format!("{}: {w}", system.display());
    let b = std::fs::read(system.join("system.idx")).map_err(|x| e(&x.to_string()))?;
    let u4 = |o: usize| b.get(o..o + 4).map_or(0, |x| u32::from_le_bytes(x.try_into().unwrap())); let u8_ = |o: usize| b.get(o..o + 8).map_or(0, |x| u64::from_le_bytes(x.try_into().unwrap()));
    if !b.starts_with(b"XNWSYS01") { return Err(e("not an index")); }
    let (io, dirs, names) = (u8_(16) as usize, u8_(24) as usize, u8_(32) as usize);
    let f = File::options().read(true).write(true).open(system.join("system.aar")).map_err(|x| e(&x.to_string()))?;
    let when = f.metadata().and_then(|m| m.modified()).map_err(|x| e(&x.to_string()))?;
    let (mut todo, mut seen, mut holes) = (vec![(0u32, String::new())], HashSet::new(), Vec::<(u64, u64)>::new());
    while let Some((i, path)) = todo.pop() {
        let at = io + 56 * i as usize; let (first, count) = (u4(at + 44) as usize, u4(at + 48) as usize);
        for k in first..first + count {
            let (n, c) = (names + u4(dirs + 8 * k) as usize, u4(dirs + 8 * k + 4));
            let name = b.get(n..).and_then(|s| s.split(|x| *x == 0).next()).unwrap_or_default(); let p = format!("{path}/{}", String::from_utf8_lossy(name));
            let at = io + 56 * c as usize; let (data, size, mode, links) = (u8_(at), u8_(at + 8), u4(at + 24), u4(at + 36));
            if mode & 0o170000 == 0o040000 { todo.push((c, p)); continue; }
            if size < 65536 || mode & 0o170000 != 0o100000 || !seen.insert(c) { continue; }
            if links < 2 && never(&p) { holes.push((data, data + size)); continue; }
            let mut h = [0u8; 512]; if f.seek_read(&mut h, data).unwrap_or(0) < 512 { continue; }
            let be = |o: usize| u32::from_be_bytes(h[o..o + 4].try_into().unwrap()); let be8 = |o: usize| (be(o) as u64) << 32 | be(o + 4) as u64;
            if h[..3] == [0xca, 0xfe, 0xba] && (h[3] == 0xbe || h[3] == 0xbf) && (1..=8).contains(&be(4)) {
                let v: Vec<(u32, u64, u64)> = (0..be(4) as usize).map(|q| if h[3] == 0xbf { let o = 8 + 32 * q; (be(o), be8(o + 8), be8(o + 16)) } else { let o = 8 + 20 * q; (be(o), be(o + 8) as u64, be(o + 12) as u64) }).collect();
                if v.iter().any(|x| x.0 == INTEL) { for x in v { if x.0 == ARM && x.2 > 65536 && x.1 + x.2 <= size { let k = keep(&f, data + x.1); if k < x.2 { holes.push((data + x.1 + k, data + x.1 + x.2)); } } } }
            } else if h[..4] == [0xcf, 0xfa, 0xed, 0xfe] && u32::from_le_bytes(h[4..8].try_into().unwrap()) == ARM { let k = keep(&f, data); if k < size { holes.push((data + k, data + size)); } }
        }
    }
    let mut got = 0; let mut io = |code: u32, i: &[u8]| unsafe { DeviceIoControl(f.as_raw_handle(), code, i.as_ptr(), i.len() as u32, std::ptr::null_mut(), 0, &mut got, std::ptr::null_mut()) } != 0;
    if !io(0x900C4, &[]) { return Err(e("this drive has no files with holes")); }                 // FSCTL_SET_SPARSE
    let mut sum = 0;
    for (a, z) in holes { let mut r = [0u8; 16]; r[..8].copy_from_slice(&a.to_le_bytes()); r[8..].copy_from_slice(&z.to_le_bytes()); if !io(0x980C8, &r) { return Err(e("a part could not be cut out")); } sum += z - a; }      // FSCTL_SET_ZERO_DATA
    let _ = f.set_modified(when);
    Ok(sum)
}
