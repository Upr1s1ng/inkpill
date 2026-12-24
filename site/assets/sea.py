"""Paints the home page's background: a long exposure of a grey sea with one small rock in it.

    python assets/sea.py [width] [height] [out.png] [night]

Nothing here is a photograph. The rock is a height field lit from the left, the rest is noise.
At night it is the same place under a moon that is just out of the picture, with one lamp on the rock.
"""
import sys
import numpy as np
from PIL import Image
from scipy.ndimage import gaussian_filter, map_coordinates

W, H = (int(sys.argv[1]), int(sys.argv[2])) if len(sys.argv) > 2 else (2880, 1800)
OUT = sys.argv[3] if len(sys.argv) > 3 else "sea.png"
NIGHT = "night" in sys.argv[4:]
rng = np.random.default_rng(11)
TALL = H > W  # a phone: the rock sits higher, clear of the words
HORIZON = 0.43 if TALL else 0.600


def fbm(w, h, sx, sy, octaves, seed, gain=0.5, ridged=False):
    """Smooth noise, about sx by sy features across, scaled to 0..1."""
    r = np.random.default_rng(seed)
    out, amp, tot = np.zeros((h, w), np.float32), 1.0, 0.0
    y, x = np.mgrid[0:h, 0:w].astype(np.float32)
    for o in range(octaves):
        gw, gh = int(sx * 2**o) + 4, int(sy * 2**o) + 4
        g = r.random((gh, gw)).astype(np.float32)
        n = map_coordinates(g, [y / h * (gh - 4) + 1.5, x / w * (gw - 4) + 1.5], order=3, mode="nearest")
        if ridged:
            n = 1 - np.abs(np.clip(n, 0, 1) * 2 - 1)
        out += n * amp
        tot += amp
        amp *= gain
    out /= tot
    return (out - out.min()) / (out.max() - out.min())


def ramp(t, stops):
    p = [s[0] for s in stops]
    c = np.array([s[1] for s in stops], np.float32)
    return np.stack([np.interp(t, p, c[:, k]) for k in range(3)], -1).astype(np.float32)


def rgb(day, night=None):
    h = night if NIGHT and night else day
    return [int(h[i:i + 2], 16) / 255 for i in (0, 2, 4)]


v = np.linspace(0, 1, H, dtype=np.float32)
u = np.linspace(0, 1, W, dtype=np.float32)
hy = int(HORIZON * H)
aspect = W / H

# --- sky: high thin cloud, brighter low on the left where the sun would be ---
s = v[:hy] / HORIZON
sky = ramp(s, [(0, rgb("8ea3b4", "152230")), (0.45, rgb("b3c1cb", "182632")), (0.8, rgb("d3d8d9", "22323f")), (1, rgb("dfe0dd", "31454f"))])[:, None, :].repeat(W, 1)
cl = fbm(W, hy, 3.2, 7, 6, 3, 0.52)
cl = gaussian_filter(cl, (2, 26))
band = fbm(W, hy, 1.6, 13, 5, 8, 0.5)
dens = np.clip((0.62 * cl + 0.38 * band - 0.34) * 1.9, 0, 1)
shade = np.array(rgb("7f93a5", "0e1822"), np.float32)
light = np.array(rgb("f0ece4", "2c3d4b"), np.float32)
fade = (1 - s)[:, None] ** 0.5
k = (dens * fade)[..., None]
sky = sky * (1 - 0.42 * k) + shade * 0.42 * k
k = (np.clip(1 - dens * 1.6, 0, 1) * fade)[..., None]
sky = sky * (1 - 0.24 * k) + light * 0.24 * k
X, Y = np.meshgrid(u, v[:hy])
sun = np.exp(-(((X - 0.30) / 0.42) ** 2 + ((Y - HORIZON) / 0.24) ** 2))[..., None]
sky = sky + (np.array(rgb("fbf3e6", "6f8893")) - sky) * (0.62 if NIGHT else 0.60) * sun

# --- sea: the sky upside down, smeared by a minute of waves ---
n = H - hy
t = np.linspace(0, 1, n, dtype=np.float32)
row = np.clip(hy - 1 - (t ** 0.8 * hy * 0.92).astype(int), 0, hy - 1)
sea = gaussian_filter(sky, (30, 60, 0))[row]
tint = ramp(t, [(0, rgb("ced5d7", "2b3d49")), (0.12, rgb("a9b9c2", "16232d")), (0.5, rgb("7e95a4", "0c151d")), (1, rgb("556f80", "060a0f"))])[:, None, :]
sea = sea * 0.34 + tint * 0.66
# Perspective: streaks get longer and taller towards us.
z = 1 / (t + 0.035)
nx, nz = 900, 1400
tex = gaussian_filter(rng.standard_normal((nz, nx)).astype(np.float32), (0.8, 16), mode="wrap")
tex2 = gaussian_filter(rng.standard_normal((nz, nx)).astype(np.float32), (4, 42), mode="wrap")
tex /= tex.std()
tex2 /= tex2.std()
xx = (u[None, :] - 0.5) * aspect * z[:, None]
zz = z[:, None].repeat(W, 1)
a = map_coordinates(tex, [(zz * 46) % nz, (xx * 60) % nx], order=1, mode="wrap")
b = map_coordinates(tex2, [(zz * 46) % nz, (xx * 46) % nx], order=1, mode="wrap")
near = np.clip(t * 1.5, 0, 1)[:, None]
st = (a * 0.010 + b * 0.019) * (0.45 if NIGHT else 1) * (0.22 + 0.78 * near)
sea += st[..., None]
gl = np.exp(-((u[None, :] - 0.30) / (0.17 + 0.42 * t[:, None])) ** 2) * np.exp(-t[:, None] * 2.6)
sea += (np.array(rgb("fdf4e6", "8aa3ad")) - sea) * (0.52 * gl * (0.93 + 0.55 * st / 0.02 * 0.1))[..., None]
img = np.concatenate([sky, sea], 0).astype(np.float32)

# A haze where the two meet.
d = np.abs(np.arange(H) - hy) / H
hz = np.exp(-(d / 0.022) ** 2)[:, None, None]
img += (np.array(rgb("dfe1df", "4d6570")) - img) * 0.80 * hz

# --- the rock ---
N = 1500 if W > 2000 else 900
gy, gx = np.mgrid[0:N, 0:N].astype(np.float32) / N * 2 - 1
q = fbm(N, N, 5, 5, 8, 21, 0.55, ridged=True)
m = fbm(N, N, 3, 3, 7, 5, 0.5)
wob = (m - 0.5)
gx2, gy2 = gx + wob * 0.30, gy + (fbm(N, N, 3, 3, 7, 6) - 0.5) * 0.30


def lump(cx, cy, rx, ry, top, p):
    r = np.sqrt(((gx2 - cx) / rx) ** 2 + ((gy2 - cy) / ry) ** 2)
    return top * np.clip(1 - r ** p, -1, 1)


base = np.maximum.reduce([
    lump(-0.12, 0.0, 0.40, 0.40, 0.36, 3.4),
    lump(-0.26, 0.05, 0.20, 0.30, 0.47, 3.0),
    lump(0.22, -0.05, 0.32, 0.30, 0.20, 3.0),
    lump(0.44, -0.12, 0.20, 0.20, 0.085, 2.4),
    lump(0.76, 0.12, 0.085, 0.10, 0.075, 2.0),
    lump(-0.72, -0.10, 0.05, 0.06, 0.028, 2.0),
])
hgt = base + (q - 0.55) * 0.24 * np.clip(base * 5 + 0.25, 0, 1) + (m - 0.5) * 0.10
# Bedding planes, tilted, worn by the sea.
strata = np.sin((hgt * 46 + gx * 9 + m * 7)) * 0.0075 * np.clip(base * 6, 0, 1)
hgt = hgt + strata
hgt = np.where(base < -0.02, np.minimum(hgt, -0.02), hgt)
cell = 2 / N
dhx, dhy = np.gradient(gaussian_filter(hgt, 0.8), cell)[1], np.gradient(gaussian_filter(hgt, 0.8), cell)[0]
nrm = np.stack([-dhx, np.ones_like(dhx), -dhy], -1)
nrm /= np.linalg.norm(nrm, axis=-1, keepdims=True)
occ = np.clip((hgt - gaussian_filter(hgt, 14)) * 9 + 0.62, 0.16, 1.15)

RW = int(W * (0.34 if TALL else 0.175))  # half-width of the rock's patch on the picture
cxp = int(W * (0.58 if TALL else 0.70))
CAM = 0.12
FAR = 4.2
ys = np.arange(hy - int(RW * 0.86), hy + int(RW * 0.24))
xs = np.arange(cxp - RW, cxp + RW)
px, py = np.meshgrid((xs - cxp) / RW, (hy - ys) / RW)
hit = np.zeros(px.shape, bool)
hx, hz_, hh = (np.zeros(px.shape, np.float32) for _ in range(3))
# Rays fan out from the camera; one unit across at the rock's middle.
prev = np.full(px.shape, 1.0, np.float32)
for depth in np.linspace(-0.98, 0.98, 760 if W < 2000 else 2400):
    f = (FAR + depth) / FAR
    wx, wy = px * f, CAM + py * f
    ix = np.clip((wx + 1) * 0.5 * (N - 1), 0, N - 1)
    iz = (depth + 1) * 0.5 * (N - 1)
    i0 = int(iz)
    g = hgt[i0][ix.astype(int)]
    now = ~hit & (g > wy) & (wy >= 0) & (np.abs(wx) < 0.99)
    hit |= now
    hx[now], hz_[now], hh[now] = ix[now], iz, g[now]
co = [hz_, hx]
nn = np.stack([map_coordinates(nrm[..., k], co, order=1) for k in range(3)], -1)
oc = map_coordinates(occ, co, order=1)
al = map_coordinates(fbm(N, N, 9, 9, 7, 33, 0.6), co, order=1)
L = np.array([-0.70, 0.52, -0.28])
L /= np.linalg.norm(L)
dif = np.clip(nn @ L, 0, 1)
up = np.clip(nn[..., 1], 0, 1)
wet = np.clip(1 - hh / 0.075, 0, 1)
stone = np.array(rgb("3a3d40", "20262b"))[None, None] * (0.62 + 0.75 * al[..., None])
moss = np.array(rgb("4c4f3c", "232a26"))[None, None]
mk = (np.clip((up - 0.60) * 2.6, 0, 1) * np.clip((hh - 0.17) * 6, 0, 1) * np.clip(al * 2.3 - 0.65, 0, 1))[..., None]
stone = stone * (1 - mk) + moss * mk
col = stone * (np.array([0.72, 0.90, 1.0] if NIGHT else [1.0, 0.95, 0.87]) * dif[..., None] * (1.7 if NIGHT else 2.1) + np.array([0.30, 0.40, 0.48] if NIGHT else [0.52, 0.60, 0.68]) * (0.26 + 0.55 * up[..., None])) * oc[..., None]
col *= (1 - 0.55 * wet)[..., None]
# Sea mist: thickest at the waterline.
mist = (0.12 + 0.80 * np.exp(-hh / 0.020))[..., None]
col = col * (1 - mist) + np.array(rgb("c9d1d4", "2e424d")) * mist
mask = gaussian_filter(hit.astype(np.float32), 0.7)[..., None]

patch = img[ys[0]:ys[-1] + 1, xs[0]:xs[-1] + 1]
# Its smeared likeness in the water, drawn first.
wl = np.where(hit.any(0), hit.shape[0] - 1 - hit[::-1].argmax(0), 0)
base_y = int(np.percentile(wl[wl > 0], 88)) + ys[0]
tall = np.zeros(len(xs), np.float32)
top = np.where(hit.any(0), hit.argmax(0), hit.shape[0])
tall[:] = np.clip(base_y - ys[0] - top, 0, None)
tall = gaussian_filter(tall, RW * 0.022)
rh = int(tall.max() * 1.25)
yy = np.arange(rh)[:, None]
dark = np.clip(1 - yy / np.maximum(tall[None, :] * 1.15, 1), 0, 1) ** 0.85 * np.clip(tall / 14, 0, 1)[None, :]
dark = gaussian_filter(dark, (rh * 0.03, RW * 0.020))
wob = map_coordinates(tex2, [(yy * 0.9).repeat(len(xs), 1) % nz, (xs[None, :] * 0.16).repeat(rh, 0) % nx], order=1, mode="wrap")
dark = np.clip(dark * (0.60 + 0.055 * wob), 0, 0.72)[..., None]
under = img[base_y:base_y + rh, xs[0]:xs[-1] + 1]
under[:] = under * (1 - dark) + np.array(rgb("4a5862", "05080c")) * dark
patch[:] = patch * (1 - mask) + col * mask
# Mist lying on the water round its foot.
my, mx = np.mgrid[0:H, xs[0] - RW // 4:min(W, xs[-1] + RW // 4)].astype(np.float32)
fog = fbm(mx.shape[1], 300, 6, 2, 5, 44)
fogy = np.clip((np.arange(H) - base_y + 150), 0, 299).astype(int)
fg = fog[fogy] * np.exp(-((my - base_y - H * 0.003) / (H * 0.011)) ** 2) * np.exp(-((mx - cxp) / (RW * 0.92)) ** 4)
sl = img[:, xs[0] - RW // 4:min(W, xs[-1] + RW // 4)]
sl += (np.array(rgb("d8dddd", "3d535e")) - sl) * np.clip(fg * 1.5, 0, 0.9)[..., None]

if NIGHT:
    # One lamp, two thirds of the way down the rock's right shoulder, and its smear on the water.
    lx = cxp + RW * 0.20
    c = int(lx) - xs[0]
    ly = ys[0] + top[c] + RW * 0.055
    ey, ex = np.mgrid[0:H, 0:W].astype(np.float32)
    r2 = ((ex - lx) ** 2 + (ey - ly) ** 2) / RW ** 2
    lamp = np.array([1.0, 0.70, 0.36], np.float32)
    img += lamp * (1.5 * np.exp(-r2 / 0.000022) + 0.42 * np.exp(-r2 / 0.0011) + 0.10 * np.exp(-r2 / 0.018))[..., None]
    fall = np.clip((ey - base_y) / RW, 0, None)
    wide = 0.010 + 0.05 * fall
    path = np.exp(-(((ex - lx) / RW) / wide) ** 2) * np.exp(-fall / 0.17) * (ey > base_y)
    row = map_coordinates(tex2, [(np.arange(H) * 0.9) % nz, np.full(H, 40.0)], order=1, mode="wrap")
    img += lamp * (0.30 * path * np.clip(0.7 + 0.35 * row, 0.1, 1.5)[:, None])[..., None]

# --- lens and film ---
vx, vy = np.meshgrid(u - 0.5, v - 0.5)
img *= (1 - (0.3 if NIGHT else 0.16) * (vx ** 2 * 1.5 + vy ** 2 * 1.5))[..., None]
soft = np.stack([gaussian_filter(img[..., k], H * 0.012) for k in range(3)], -1)
img = img * 0.90 + soft * 0.10
grain = gaussian_filter(rng.standard_normal((H, W)).astype(np.float32), 0.8)
img += (grain / grain.std() * (0.0042 if NIGHT else 0.005))[..., None]
Image.fromarray((np.clip(img, 0, 1) * 255 + 0.5).astype(np.uint8)).save(OUT)
