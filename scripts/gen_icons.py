import os, struct, zlib, sys

icon_dir = sys.argv[1] if len(sys.argv) > 1 else os.path.join("src-tauri", "icons")
os.makedirs(icon_dir, exist_ok=True)

def make_png(path, size=256):
    w = h = size
    raw = bytearray()
    for y in range(h):
        raw.append(0)
        for x in range(w):
            raw += bytes([0x5b, 0x8a, 0xf5, 0xff])
    def chunk(tag, data):
        return struct.pack('>I', len(data)) + tag + data + struct.pack('>I', zlib.crc32(tag + data) & 0xffffffff)
    sig = b'\x89PNG\r\n\x1a\n'
    ihdr = struct.pack('>IIBBBBB', w, h, 8, 6, 0, 0, 0)
    idat = zlib.compress(bytes(raw))
    png = sig + chunk(b'IHDR', ihdr) + chunk(b'IDAT', idat) + chunk(b'IEND', b'')
    with open(path, 'wb') as f:
        f.write(png)
    return png

p256 = make_png(os.path.join(icon_dir, "256x256.png"), 256)
make_png(os.path.join(icon_dir, "128x128.png"), 128)
make_png(os.path.join(icon_dir, "128x128@2x.png"), 128)
make_png(os.path.join(icon_dir, "32x32.png"), 32)
make_png(os.path.join(icon_dir, "icon.png"), 512)

with open(os.path.join(icon_dir, "icon.ico"), 'wb') as f:
    header = struct.pack('<HHH', 0, 1, 1)
    entry = struct.pack('<BBBBHHII', 0, 0, 0, 0, 1, 32, len(p256), 22)
    f.write(header + entry + p256)

def icns_type(size):
    return b'icp5' if size == 256 else b'icp4' if size == 512 else b'icp3'

with open(os.path.join(icon_dir, "icon.icns"), 'wb') as f:
    entry_len = 8 + len(p256)
    total_len = 8 + entry_len
    header = b'icns' + struct.pack('>I', total_len)
    entry = icns_type(256) + struct.pack('>I', entry_len) + p256
    f.write(header + entry)

print("icons generated:")
for name in sorted(os.listdir(icon_dir)):
    print(" ", name, os.path.getsize(os.path.join(icon_dir, name)), "bytes")
