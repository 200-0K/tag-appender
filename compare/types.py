import io, os, random, struct, sys
import numpy as np
from PIL import Image
S = sys.argv[1] + '/'
os.makedirs(S, exist_ok=True)
rng = np.random.default_rng(1)
def photo(w, h):
    small = rng.integers(0, 255, (h // 200 + 2, w // 200 + 2, 3), dtype=np.uint8)
    im = np.asarray(Image.fromarray(small).resize((w, h), Image.BICUBIC)).astype(np.int16)
    fine = np.tile(rng.integers(-15, 15, (1024, 1024, 3), dtype=np.int16), (h // 1024 + 1, w // 1024 + 1, 1))[:h, :w]
    return (im + fine).clip(0, 255).astype(np.uint8)
def psd(name, w, h, layers, thumb):
    a = photo(w, h); big = name.endswith('.psb'); q = '>Q' if big else '>I'
    t = io.BytesIO(); Image.fromarray(a[::h // 120, ::h // 120]).save(t, 'JPEG'); t = t.getvalue()
    res = b'8BIM' + struct.pack('>H', 1036) + b'\0\0' + struct.pack('>I', 28 + len(t)) + b'\0' * 28 + t + b'\0' * (len(t) % 2) if thumb else b''
    with open(S + name, 'wb') as f:
        f.write(b'8BPS' + struct.pack('>H', 2 if big else 1) + b'\0' * 6 + struct.pack('>HIIHH', 3, h, w, 8, 3) + struct.pack('>I', 0) + struct.pack('>I', len(res)) + res)
        f.write(struct.pack(q, layers) + struct.pack(q, 2) + struct.pack('>H', 1))
        f.seek(layers - (10 if big else 6), 1)
        f.write(struct.pack('>H', 0))
        for c in range(3): f.write(a[:, :, c].tobytes())
psd('photoshop 60 MP.psd', 9000, 6700, 300 << 20, True)
psd('photoshop 144 MP, 3 GB.psb', 12000, 12000, 3 << 30, True)
random.seed(2)
for name, n in (('drawing 1 MB.svg', 11000), ('drawing 13 MB.svg', 150000)):
    with open(S + name, 'w') as f:
        f.write('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4000 3000">')
        for i in range(n):
            x, y, r = random.random() * 4000, random.random() * 3000, lambda: random.random() * 60
            f.write(f'<path d="M{x:.2f} {y:.2f}l{r():.2f} {r():.2f}l{r():.2f} -{r():.2f}z" fill="hsl({i % 360},70%,50%)" opacity=".7"/>')
        f.write('</svg>')
with open(S + 'text 460 MB.md', 'w') as f:
    line = ' '.join(random.choice(['tag', 'photo', 'river', 'light', 'stone']) for _ in range(4000))
    for i in range(20000): f.write(f'{i} {line}\n')
