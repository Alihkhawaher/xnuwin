# The list of pieces the installer downloads: which bytes of Apple's InstallAssistant.pkg make up the part of the system zip that
# is needed, each piece with its SHA-256. Without the arm64 Macs' libraries, firmware and recovery it is 9 of 15.6 GB.
#   python plan.py InstallAssistant.pkg|SharedSupport.dmg URL OUT      (from a file whose checksum was checked)
# plan.bin: u32 pieces, u32 length of URL, u64 size of the pkg, u64 where the image is in it, u64 size of the zip, u64 size of the image,
# the URL; then per piece u64 place in the zip, u64 place in the pkg, u32 length, SHA-256
import hashlib, os, plistlib, struct, sys, zlib, xml.etree.ElementTree as ET
from concurrent.futures import ThreadPoolExecutor
src, url, out = sys.argv[1:4]; PKG, HEAP = 15667278673, None
f = open(src, 'rb'); size = os.path.getsize(src); at = 0
if f.read(4) == b'xar!':
    f.seek(0); _, head, _, packed, _, _ = struct.unpack('>4sHHQQI', f.read(28)); f.seek(head); toc = ET.fromstring(zlib.decompress(f.read(packed)))
    e = next(e for e in toc.iter('file') if e.findtext('name') == 'SharedSupport.dmg').find('data')
    at, size, PKG = head + packed + int(e.findtext('offset')), int(e.findtext('length')), size
place = int(sys.argv[4]) if len(sys.argv) > 4 else at             # (from the image alone: where it is in the pkg)
f.seek(at + size - 512); k = f.read(512); assert k[:4] == b'koly'
data, (xat, xlen) = struct.unpack('>Q', k[24:32])[0], struct.unpack('>QQ', k[216:232])
f.seek(at + xat); runs = []
for b in plistlib.loads(f.read(xlen))['resource-fork']['blkx']:
    d = b['Data']; first = struct.unpack('>Q', d[8:16])[0]
    for i in range(struct.unpack('>I', d[200:204])[0]):
        t, _, sec, cnt, off, ln = struct.unpack('>IIQQQQ', d[204 + 40 * i:244 + 40 * i])
        if t == 1: runs.append(((first + sec) * 512, ln, data + off))
runs.sort()
class Disk:                                                      # the image's disk, read through its runs
    def __init__(s, start, length): s.start, s.length, s.pos = start, length, 0
    def seek(s, o, w=0): s.pos = o if w == 0 else s.pos + o if w == 1 else s.length + o; return s.pos
    def tell(s): return s.pos
    def seekable(s): return True
    def readable(s): return True
    def spans(s, a, n):                                          # (place in the zip, place in the image, length)
        for d, ln, o in runs:
            x, y = max(d, s.start + a), min(d + ln, s.start + a + n)
            if x < y: yield x - s.start, o + x - d, y - x
    def read(s, n=-1):
        n = s.length - s.pos if n < 0 else min(n, s.length - s.pos); r = bytearray(n)
        for z, o, ln in s.spans(s.pos, n): f.seek(at + o); r[z - s.pos:z - s.pos + ln] = f.read(ln)
        s.pos += n; return bytes(r)
start = None
for d, ln, o in runs:                                            # its beginning, and its end record
    f.seek(at + o); b = f.read(min(ln, 1 << 27)); i = b.find(b'PK\x03\x04')
    while i >= 0 and i % 512: i = b.find(b'PK\x03\x04', i + 1)
    if i >= 0: start = d + i; break
import zipfile
whole = Disk(0, runs[-1][0] + runs[-1][1]); tail = whole.length; end = None
pos = tail
while end is None and pos > start:                               # the end record: its own fields say where the zip began
    pos = max(start, pos - (1 << 24)); whole.seek(pos); b = whole.read(min(1 << 24, tail - pos) + 22); i = b.rfind(b'PK\x05\x06')
    while i >= 0:
        if b[i + 20:i + 22] == b'\0\0' and (b[i - 20:i - 16] == b'PK\x06\x07' or struct.unpack('<I', b[i + 12:i + 16])[0]):
            try: zipfile.ZipFile(Disk(start, pos + i + 22 - start)); end = pos + i + 22; break
            except zipfile.BadZipFile: pass
        i = b.rfind(b'PK\x05\x06', 0, i)
start += min(i.header_offset for i in zipfile.ZipFile(Disk(start, end - start)).infolist())      # (the image holds a smaller zip before it)
z = Disk(start, end - start); zf = zipfile.ZipFile(z); infos = sorted(zf.infolist(), key=lambda i: i.header_offset)
print(f'the zip: {z.length:,} bytes, {len(infos)} files')
def needed(n):
    p = n.removeprefix('AssetData/')
    if p == 'usr/standalone/update/ramdisk/x86_64SURamDisk.dmg': return True
    if p.startswith('payloadv2/image_patches/'): return p.split('/')[-1] in ('cryptex-system-x86_64', 'cryptex-app')
    return p.startswith('payloadv2/') and '/' not in p[len('payloadv2/'):]
want = []
for i, e in enumerate(infos):
    a, b = e.header_offset, infos[i + 1].header_offset if i + 1 < len(infos) else zf.start_dir
    if needed(e.filename) and not e.is_dir(): want.append([a, b])
want.append([zf.start_dir, z.length])
joined = []
for a, b in want:
    if joined and a - joined[-1][1] < 1 << 16: joined[-1][1] = b
    else: joined.append([a, b])
STEP = 8 << 20; pieces = []
for a, b in joined:
    for zz, o, ln in z.spans(a, b - a):
        for x in range(0, ln, STEP): pieces.append((zz + x, o + x, min(STEP, ln - x)))
def sha(p):
    with open(src, 'rb') as g: g.seek(at + p[1]); b = g.read(p[2])
    assert len(b) == p[2]; return hashlib.sha256(b).digest()
with ThreadPoolExecutor(3) as ex: sums = list(ex.map(sha, pieces))
u = url.encode()
with open(out, 'wb') as g:
    g.write(struct.pack('<IIQQQQ', len(pieces), len(u), PKG, place, z.length, size) + u)
    for (a, o, n), s in zip(pieces, sums): g.write(struct.pack('<QQI', a, place + o, n) + s)
print(f'{len(pieces)} pieces, {sum(p[2] for p in pieces):,} bytes to download; {out}: {os.path.getsize(out):,} bytes')
