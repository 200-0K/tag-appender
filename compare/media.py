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
