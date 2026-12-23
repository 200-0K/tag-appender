import io, os, struct, sys
import numpy as np
from PIL import Image
Image.MAX_IMAGE_PIXELS = None
S = sys.argv[1] + '/'
os.makedirs(S, exist_ok=True)
rng = np.random.default_rng(1)
def photo(w, h):
    small = rng.integers(0, 255, (h // 200 + 2, w // 200 + 2, 3), dtype=np.uint8)
    im = np.asarray(Image.fromarray(small).resize((w, h), Image.BICUBIC)).astype(np.int16)
    fine = np.asarray(Image.fromarray(rng.integers(0, 40, (1024, 1024, 3), dtype=np.uint8)).resize((2048, 2048), Image.BILINEAR)).astype(np.int16)
    im += np.tile(fine, (h // 2048 + 1, w // 2048 + 1, 1))[:h, :w] - 20
    return Image.fromarray(im.clip(0, 255).astype(np.uint8))
big = photo(11536, 8652)
mid = big.resize((5648, 4236))
mid.resize((1600, 1200)).save(S + 'j002.jpg', quality=88)
mid.resize((4000, 3000)).save(S + 'j012.jpg', quality=88)
mid.save(S + 'j024.jpg', quality=90)
big.resize((8160, 6120)).save(S + 'j050.jpg', quality=88)
big.save(S + 'j100.jpg', quality=85)
mid.save(S + 'p024.png', compress_level=3)
big.save(S + 'p100.png', compress_level=1)
big.save(S + 't100.tif', compression='tiff_lzw')
mid.save(S + 'w024.webp', quality=80, method=1)
t = io.BytesIO(); mid.resize((160, 120)).save(t, 'JPEG', quality=70); t = t.getvalue()
def ifd(entries, nxt):
    return struct.pack('<H', len(entries)) + b''.join(struct.pack('<HHII', *e) for e in entries) + struct.pack('<I', nxt)
b = 8 + 2 + 12 + 4; d = b + 2 + 36 + 4
body = b'II*\0' + struct.pack('<I', 8) + ifd([(0x112, 3, 1, 1)], b) + ifd([(0x103, 3, 1, 6), (0x201, 4, 1, d), (0x202, 4, 1, len(t))], 0) + t
mid.save(S + 'e024.jpg', quality=90, exif=b'Exif\0\0' + body)
D = sys.argv[2] + '/'
os.makedirs(D, exist_ok=True)
pages = [big.resize((2480, 3508)).rotate(i) for i in range(12)]
pages[0].save(D + 'scan a4.pdf', save_all=True, append_images=pages[1:], quality=85)
large = [mid.rotate(i) for i in range(6)]
large[0].save(D + 'scan 24mp.pdf', save_all=True, append_images=large[1:], quality=88)
n = 3000
kids = ' '.join(f'{4 + 2 * i} 0 R' for i in range(n))
objs = [b'<< /Type /Catalog /Pages 2 0 R >>', f'<< /Type /Pages /Kids [{kids}] /Count {n} >>'.encode(), b'<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>']
for i in range(n):
    objs.append(f'<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents {5 + 2 * i} 0 R /Resources << /Font << /F1 3 0 R >> >> >>'.encode())
    text = 'BT /F1 11 Tf 50 790 Td 14 TL ' + ' '.join(f'(Page {i + 1} line {k} of a long document with a lot of text on it) Tj T*' for k in range(50)) + ' ET'
    objs.append(f'<< /Length {len(text)} >>\nstream\n{text}\nendstream'.encode())
out = bytearray(b'%PDF-1.4\n'); off = []
for k, o in enumerate(objs):
    off.append(len(out)); out += f'{k + 1} 0 obj\n'.encode() + o + b'\nendobj\n'
x = len(out)
out += f'xref\n0 {len(objs) + 1}\n0000000000 65535 f \n'.encode() + b''.join(b'%010d 00000 n \n' % a for a in off) + f'trailer\n<< /Size {len(objs) + 1} /Root 1 0 R >>\nstartxref\n{x}\n%%EOF'.encode()
open(D + 'text 3000 pages.pdf', 'wb').write(out)
