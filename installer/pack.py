# Our own programs and scripts in one compressed file, which the installer carries:   python pack.py XNUWIN_FOLDER BIN_FOLDER OUT
# BIN_FOLDER: the newest programs (missing there: XNUWIN_FOLDER\out). Nothing of Apple's. payload.bin: u32 length unpacked, then Windows' own LZMS
import ctypes, os, struct, sys
src, new, out = sys.argv[1:4]
BINS = '''xnuwin.exe xnuwin-server.exe xnuwin-display.exe xnuwin-setup.exe xnuwin-prep.exe xnuwin-decmpd rawpatch svcping xnuwin-winlist xnuwin-dnssd
 xnuwin-mds xnuwin-session XnuwinHID.plugin/Contents/Info.plist XnuwinHID.plugin/Contents/MacOS/XnuwinHID XnuwinSound.driver/Contents/Info.plist
 XnuwinSound.driver/Contents/MacOS/XnuwinSound XnuwinGL.dylib MacApps.exe'''.split()
FILES = ['LICENSE', 'helper/com.xnuwin.dnssd.plist'] + ['session/' + s for s in ('lean.sh', 'configd-nonet.sh', 'login-permit.sh', 'desktop.sh', 'desktop-agents.sh', 'modes.rb', 'wallpaper.plist')]
raw, names = b'', []
for name, places in [('out/' + b, (new, src + '/out')) for b in BINS] + [(f, (src,)) for f in FILES]:
    f = next((p + '/' + name.removeprefix('out/') for p in places if os.path.exists(p + '/' + name.removeprefix('out/'))), None)
    if not f: sys.exit('missing: ' + name)
    b = open(f, 'rb').read(); n = name.encode(); raw += struct.pack('<HI', len(n), len(b)) + n + b; names.append((name, len(b), f))
cab = ctypes.WinDLL('cabinet', use_last_error=True); h = ctypes.c_void_p(); got = ctypes.c_size_t(); buf = ctypes.create_string_buffer(len(raw) + 65536)
if not cab.CreateCompressor(5, None, ctypes.byref(h)) or not cab.Compress(h, raw, ctypes.c_size_t(len(raw)), buf, ctypes.c_size_t(len(buf)), ctypes.byref(got)): sys.exit(f'not compressed: {ctypes.get_last_error()}')
open(out, 'wb').write(struct.pack('<I', len(raw)) + buf.raw[:got.value])
for n in names: print(f'{n[1]:>9,}  {n[0]:<55} {n[2]}')
print(f'{len(names)} files, {len(raw):,} bytes, packed {got.value:,}')
