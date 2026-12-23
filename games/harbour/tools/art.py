"""Draws every picture of the game: python3 tools/art.py (needs Pillow and numpy)."""
import json, math, os, random
import numpy as np
from PIL import Image, ImageDraw, ImageFilter
os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
W, H = 2560, 1600
rng = np.random.default_rng(11); random.seed(11)
INK = (58, 42, 30)

def noise(w, h, cell, seed):
    r = np.random.default_rng(seed)
    gw, gh = w // cell + 3, h // cell + 3
    g = r.random((gh, gw))
    y, x = np.mgrid[0:h, 0:w] / cell
    xi, yi = x.astype(int), y.astype(int)
    fx, fy = x - xi, y - yi
    fx, fy = fx * fx * (3 - 2 * fx), fy * fy * (3 - 2 * fy)
    a = g[yi, xi] * (1 - fx) + g[yi, xi + 1] * fx
    b = g[yi + 1, xi] * (1 - fx) + g[yi + 1, xi + 1] * fx
    return a * (1 - fy) + b * fy

def fbm(w, h, cell, seed, n=5):
    t, amp, s = 0, 1, 0
    for i in range(n):
        t = t + noise(w, h, max(2, cell >> i), seed + i) * amp; s += amp; amp *= .5
    return t / s

def hexc(s): return np.array([int(s[i:i + 2], 16) for i in (0, 2, 4)], float)
def mix(a, b, t): return a * (1 - t[..., None]) + b * t[..., None]
def smooth(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1); return t * t * (3 - 2 * t)

# ---------- the map
y, x = np.mgrid[0:H, 0:W].astype(float)
n = fbm(W, H, 420, 3) - .5
# signed distance to the sea, in pixels: land above and left of an S-shaped coast with a sheltered bay
coast = 1010 + 170 * np.sin(x / 330 + .6) - .16 * (x - 1280)
coast = coast - 330 * np.exp(-((x - 1420) / 300) ** 2)
d = coast - y + n * 260
isl = 150 - np.hypot((x - 2060) * .8, (y - 1290) * 1.15) + n * 180   # an island with a lighthouse
d = np.maximum(d, isl)
paper = fbm(W, H, 90, 40, 6); grain = rng.random((H, W))
sea = mix(hexc("2b6a78"), hexc("4f97a0"), smooth(-420, 0, d))
sea = mix(sea, hexc("8fc7bd"), smooth(-70, 0, d) * .85)
for k, off in enumerate((18, 40, 68, 104)):                          # engraved shore lines
    line = np.exp(-((d + off + 5 * np.sin(x / 23 + k)) / 2.2) ** 2)
    sea = mix(sea, hexc("e8f2e4"), line * (.65 - .13 * k))
sea *= (0.95 + paper * .1)[..., None]
grass = mix(hexc("c9c583"), hexc("9fae68"), smooth(.35, .7, fbm(W, H, 260, 8)))
grass = mix(grass, hexc("7d9a5c"), smooth(.52, .7, fbm(W, H, 180, 21)) * .7)
hill = smooth(330, 760, d + n * 200)
grass = mix(grass, hexc("b0a472"), hill * .6)
sand = hexc("efdcaa")
land = mix(np.broadcast_to(sand, grass.shape), grass, smooth(14, 52, d))
e = d * .5 + fbm(W, H, 120, 5) * 150                                 # soft relief light from the upper left
gy, gx = np.gradient(e); land *= np.clip(1 + (gx + gy) * -.10, .82, 1.16)[..., None]
land *= (0.93 + paper * .14)[..., None]
img = np.where((d > 0)[..., None], land, sea)
img = mix(img, np.array(INK, float), np.exp(-(d / 2.3) ** 2) * .85)
img += (grain - .5)[..., None] * 7
m = Image.fromarray(np.clip(img, 0, 255).astype("uint8")).convert("RGBA")
D = lambda px, py: d[int(min(H - 1, max(0, py))), int(min(W - 1, max(0, px)))]

S = 2
def layer(): 
    i = Image.new("RGBA", (W * S, H * S), (0, 0, 0, 0)); return i, ImageDraw.Draw(i)
def put(base, i): base.alpha_composite(i.resize((W, H), Image.LANCZOS))
def curve(p, steps=24):
    out = []
    q = [p[0]] + p + [p[-1]]
    for i in range(1, len(q) - 2):
        for s in range(steps):
            t = s / steps
            out.append(tuple(.5 * (2 * q[i][k] + (q[i + 1][k] - q[i - 1][k]) * t + (2 * q[i - 1][k] - 5 * q[i][k] + 4 * q[i + 1][k] - q[i + 2][k]) * t * t + (3 * q[i][k] - q[i - 1][k] - 3 * q[i + 1][k] + q[i + 2][k]) * t ** 3) for k in (0, 1)))
    return out + [p[-1]]
roads = [[(0, 420), (330, 500), (620, 610), (900, 560), (1130, 470), (1420, 470), (1700, 560), (1980, 540), (2300, 420), (2560, 380)],
         [(900, 560), (870, 720), (760, 860)], [(1420, 470), (1430, 330), (1330, 150), (1360, 0)], [(1130, 470), (1190, 590), (1290, 610)], [(1980, 540), (1960, 660), (1880, 730)],
         [(620, 610), (560, 420), (640, 220), (600, 0)]]
i, dr = layer()
for w, c in ((20, (92, 70, 44, 120)), (14, (226, 205, 150, 255))):
    for r in roads:
        pts = [(a * S, b * S) for a, b in curve(r)]
        dr.line(pts, fill=c, width=w * S, joint="curve")
put(m, i)
# fields with furrows
i, dr = layer()
fields = [(250, 250, 170, 110, -12), (430, 330, 130, 100, 8), (240, 640, 150, 90, 14), (1650, 260, 170, 110, 9), (1850, 300, 130, 120, -7), (820, 250, 150, 90, 5), (2150, 230, 150, 100, -10)]
for fx, fy, fw, fh, a in fields:
    c = random.choice([(216, 184, 96), (190, 170, 84), (168, 172, 92)])
    ca, sa = math.cos(math.radians(a)), math.sin(math.radians(a))
    R = lambda u, v: ((fx + u * ca - v * sa) * S, (fy + u * sa + v * ca) * S)
    dr.polygon([R(-fw / 2, -fh / 2), R(fw / 2, -fh / 2 + 8), R(fw / 2 - 6, fh / 2), R(-fw / 2 + 5, fh / 2 - 5)], fill=c + (235,), outline=INK + (200,), width=2 * S)
    v = -fh / 2 + 9
    while v < fh / 2 - 6:
        dr.line([R(-fw / 2 + 8, v), R(fw / 2 - 10, v + 4)], fill=(120, 92, 44, 120), width=S); v += 9
put(m, i)
# trees and hill marks, back to front
i, dr = layer()
forest = fbm(W, H, 230, 77)
roadpts = [q for r in roads for q in curve(r, 10)]
def free(px, py, rad):
    if any(abs(px - q[0]) < rad and abs(py - q[1]) < rad for q in roadpts): return False
    return not any(abs(px - f[0]) < f[2] / 2 + 14 and abs(py - f[1]) < f[3] / 2 + 14 for f in fields)
trees = []
for _ in range(26000):
    px, py = random.uniform(0, W), random.uniform(0, H)
    dd = D(px, py)
    if dd < 46: continue
    f = forest[int(py), int(px)]
    if f > .56 - (.07 if dd > 420 else 0) and free(px, py, 24): trees.append((py, px, f))
    elif random.random() < .006 and free(px, py, 24): trees.append((py, px, 0))
trees.sort(); kept = []; cells = {}
for t in trees:
    k = (int(t[1] // 17), int(t[0] // 15))
    if k in cells: continue
    cells[k] = 1; kept.append(t)
for py, px, f in kept:
    s = random.uniform(9, 15); g = random.choice([(92, 122, 70), (78, 110, 66), (110, 134, 76), (128, 140, 74)])
    dr.ellipse([(px - s) * S, (py - 2) * S, (px + s * 1.3) * S, (py + s * .7) * S], fill=(40, 40, 20, 60))
    if random.random() < .45:
        for q in (0, 1):
            yy = py - s * q * .8; ww = s * (1 - .25 * q)
            dr.polygon([((px - ww) * S, yy * S), (px * S, (yy - s * 1.7) * S), ((px + ww) * S, yy * S)], fill=g + (255,), outline=INK + (210,), width=S)
    else:
        dr.ellipse([(px - s) * S, (py - s * 1.8) * S, (px + s) * S, (py + s * .2) * S], fill=g + (255,), outline=INK + (210,), width=S)
        dr.ellipse([(px - s * .6) * S, (py - s * 1.6) * S, (px + s * .2) * S, (py - s * .8) * S], fill=tuple(min(255, c + 24) for c in g) + (255,))
put(m, i)
# compass rose and sea script
i, dr = layer()
cx, cy = 330, 1330
for k in range(16):
    a = k * math.pi / 8; r = 118 if k % 4 == 0 else 84 if k % 2 == 0 else 54
    for sgn, col in ((-1, (240, 226, 190, 225)), (1, (50, 78, 88, 225))):
        b = a + sgn * math.pi / 16
        dr.polygon([(cx * S, cy * S), ((cx + math.sin(a) * r) * S, (cy - math.cos(a) * r) * S), ((cx + math.sin(b) * r * .32) * S, (cy - math.cos(b) * r * .32) * S)], fill=col, outline=INK + (180,))
for r in (126, 134): dr.ellipse([(cx - r) * S, (cy - r) * S, (cx + r) * S, (cy + r) * S], outline=(240, 226, 190, 190), width=S * 2)
for _ in range(150):
    px, py = random.uniform(0, W), random.uniform(900, H)
    if D(px, py) < -150 and math.hypot(px - cx, py - cy) > 170:
        s = random.uniform(9, 16)
        for q in (0, 1): dr.arc([(px + q * s * 1.6) * S, py * S, (px + q * s * 1.6 + s * 1.6) * S, (py + s) * S], 200, 340, fill=(225, 240, 232, 120), width=S * 2)
put(m, i)
m.convert("RGB").save("art/map.png", optimize=True)
g = [[(0 if D(cx * 32 + 16, cy * 32 + 16) < -6 else 1) for cx in range(80)] for cy in range(50)]
json.dump({"cell": 32, "rows": ["".join(map(str, r)) for r in g]}, open("art/land.json", "w"))

# ---------- buildings: front view with a slanted roof, all in one hand
Q = 4
class Pen:
    def __init__(s, w, h): s.w, s.h = w, h; s.i = Image.new("RGBA", (w * Q, h * Q), (0, 0, 0, 0)); s.d = ImageDraw.Draw(s.i)
    def poly(s, p, f, o=INK, w=2): s.d.polygon([(a * Q, b * Q) for a, b in p], fill=f, outline=o, width=int(w * Q))
    def rect(s, x, y, w, h, f, o=INK, lw=2): s.d.rectangle([x * Q, y * Q, (x + w) * Q, (y + h) * Q], fill=f, outline=o, width=int(lw * Q))
    def oval(s, x, y, w, h, f, o=INK, lw=2): s.d.ellipse([x * Q, y * Q, (x + w) * Q, (y + h) * Q], fill=f, outline=o, width=int(lw * Q))
    def line(s, p, f=INK, w=2): s.d.line([(a * Q, b * Q) for a, b in p], fill=f, width=int(w * Q), joint="curve")
    def shadow(s, x, y, w, h):
        t = Image.new("RGBA", s.i.size, (0, 0, 0, 0)); ImageDraw.Draw(t).ellipse([x * Q, y * Q, (x + w) * Q, (y + h) * Q], fill=(30, 24, 14, 110))
        s.i.alpha_composite(t.filter(ImageFilter.GaussianBlur(3 * Q)))
    def save(s, name): s.i.resize((s.w * 2, s.h * 2), Image.LANCZOS).save(name, optimize=True)
def dark(c, k=.8): return tuple(int(v * k) for v in c)
RED, SLATE, STRAW = (190, 84, 58), (84, 106, 122), (206, 166, 92)
WALL, TIMB, STONE = (240, 224, 188), (170, 126, 82), (196, 186, 166)
def house(p, x, y, w, h, roof, wall, rh, side=.36, door=True, win=2, chimney=False):
    """x, y: lower left corner of the gable side"""
    g = w * side
    if chimney: p.rect(x + w * .72, y - h - rh - 6, 7, rh * .8, dark(STONE))
    p.rect(x + g, y - h, w - g, h, wall)                       # long wall
    p.poly([(x, y), (x, y - h), (x + g / 2, y - h - rh), (x + g, y - h), (x + g, y)], dark(wall, .86))
    p.poly([(x + g / 2, y - h - rh), (x + w - g / 2 + 2, y - h - rh), (x + w + 4, y - h + 3), (x + g + 1, y - h + 3)], roof)
    p.line([(x - 4, y - h + 4), (x + g / 2, y - h - rh - 1), (x + g + 3, y - h + 4)], dark(roof, .7), 3.4)
    n = int((w - g) / 9)
    for k in range(1, 4):
        t = k / 4; xa = x + g / 2 + (g / 2) * t; xb = x + w - g / 2 + (g / 2 + 4) * t; yy = y - h - rh + rh * t
        p.line([(xa + 1, yy), (xb - 1, yy)], dark(roof, .82), 1)
        for q in range(n): 
            xx = xa + (xb - xa) * (q + .5 * (k % 2) + .3) / n; p.line([(xx, yy), (xx + 1, yy + rh / 4)], dark(roof, .82), 1)
    if door: p.rect(x + g * .32, y - h * .62, g * .36, h * .62, (110, 72, 46), lw=1.5)
    for k in range(win):
        ww = 8; xx = x + g + (w - g) * (k + .5) / win - ww / 2; p.rect(xx, y - h * .72, ww, 9, (255, 214, 120), lw=1.5); p.line([(xx + ww / 2, y - h * .72), (xx + ww / 2, y - h * .72 + 9)], w=1)
def flag(p, x, y, c): p.line([(x, y), (x, y - 26)], w=2); p.poly([(x, y - 26), (x + 17, y - 22), (x, y - 16)], c, w=1.5)
def crate(p, x, y, s=12): p.rect(x, y - s, s, s, (196, 150, 96), lw=1.5); p.line([(x, y - s), (x + s, y)], w=1)
def boat(p, x, y, s=1, c=(178, 72, 54)): p.poly([(x, y), (x + 44 * s, y), (x + 36 * s, y + 13 * s), (x + 8 * s, y + 13 * s)], c)

p = Pen(150, 120); p.shadow(8, 92, 136, 22)
house(p, 58, 70, 50, 20, SLATE, WALL, 17, chimney=True); house(p, 10, 100, 58, 24, RED, WALL, 20, chimney=True); house(p, 78, 104, 62, 25, (170, 96, 66), (232, 206, 170), 19); p.save("art/house.png")
p = Pen(150, 120); p.shadow(6, 92, 140, 22)
house(p, 16, 86, 74, 26, SLATE, (150, 178, 178), 22); p.rect(4, 94, 142, 9, TIMB)
for k in range(6): p.rect(10 + k * 26, 102, 5, 13, dark(TIMB), lw=1.5)
p.line([(100, 94), (100, 46)], w=3); p.line([(136, 94), (136, 54)], w=3); p.poly([(100, 50), (136, 57), (133, 80), (118, 86), (104, 78)], (214, 226, 210, 120), w=1)
for k in range(1, 5): p.line([(100 + 7 * k, 51 + 1.4 * k), (102 + 7 * k, 82)], w=.8); p.line([(100, 50 + 7 * k), (135, 55 + 6 * k)], w=.8)
for k in range(4): p.oval(106 + k * 7, 85 + (k % 2) * 2, 10, 5, (170, 194, 200), lw=1)
p.save("art/fishery.png")
p = Pen(150, 140); p.shadow(10, 112, 130, 22)
house(p, 66, 122, 74, 28, STRAW, (206, 120, 84), 26, win=2); p.poly([(16, 122), (24, 58), (52, 58), (60, 122)], STONE); p.poly([(20, 60), (38, 36), (56, 60)], RED); p.rect(32, 100, 12, 22, (110, 72, 46), lw=1.5); p.oval(34, 72, 9, 9, (255, 214, 120), lw=1.5)
p.oval(120, 112, 18, 14, STRAW, lw=1.5); p.oval(106, 116, 16, 12, dark(STRAW, .92), lw=1.5); p.save("art/farm.png")
p = Pen(110, 110)
for k in range(4):
    a = k * math.pi / 2; c, s = math.cos(a), math.sin(a); R = lambda u, v: (55 + u * c - v * s, 55 + u * s + v * c)
    p.line([R(0, 0), R(50, 0)], w=3); p.poly([R(12, 1), R(50, 1), R(50, 13), R(14, 11)], (248, 238, 214, 235), w=1.5)
    for q in (22, 32, 42): p.line([R(q, 1), R(q, 12)], w=1)
p.oval(50, 50, 10, 10, (110, 72, 46)); p.save("art/sails.png")
p = Pen(130, 120); p.shadow(8, 92, 116, 20)
house(p, 14, 102, 86, 30, (176, 108, 70), (246, 228, 196), 26, win=2, chimney=False); p.rect(80, 34, 14, 34, dark(STONE)); p.rect(77, 30, 20, 6, STONE)
p.poly([(46, 74), (98, 74), (104, 84), (40, 84)], (214, 120, 92)); 
for k in range(3): p.poly([(48 + k * 18, 74), (57 + k * 18, 74), (57 + k * 19, 84), (45 + k * 19, 84)], (250, 240, 216), w=1)
p.oval(100, 88, 16, 10, (214, 158, 84), lw=1.5); p.oval(106, 95, 16, 10, (226, 174, 98), lw=1.5); p.save("art/bakery.png")
p = Pen(150, 110); p.shadow(6, 84, 138, 20)
house(p, 40, 92, 92, 24, (128, 112, 84), (190, 146, 98), 22, side=.3, win=2)
for k, (a, b) in enumerate([(4, 90), (18, 90), (32, 90), (11, 79), (25, 79), (18, 68)]): p.oval(a, b - 12, 14, 14, (206, 162, 108), lw=1.8); p.oval(a + 4, b - 8, 6, 6, (184, 138, 88), lw=1)
p.oval(98, 62, 30, 30, (206, 210, 208)); p.oval(109, 73, 8, 8, INK)
for k in range(12): a = k * math.pi / 6; p.line([(113 + 14 * math.cos(a), 77 + 14 * math.sin(a)), (113 + 18 * math.cos(a + .2), 77 + 18 * math.sin(a + .2))], w=2)
p.save("art/sawmill.png")
p = Pen(150, 120); p.shadow(6, 92, 138, 20)
house(p, 8, 102, 80, 30, (120, 92, 130), WALL, 26, win=2); p.line([(92, 60), (92, 102)], w=3); p.line([(144, 64), (144, 102)], w=3); p.line([(92, 62), (144, 66)], w=2)
for k, c in enumerate([(196, 84, 66), (60, 124, 132), (228, 180, 86)]): p.poly([(96 + k * 16, 63 + k), (109 + k * 16, 64 + k), (110 + k * 16, 92), (103 + k * 16, 88), (96 + k * 16, 92)], c, w=1.5)
p.save("art/weaver.png")
p = Pen(200, 150); p.shadow(4, 112, 190, 26)
house(p, 8, 100, 78, 32, RED, STONE, 26, win=3); p.rect(2, 104, 150, 12, TIMB)
for k in range(6): p.rect(10 + k * 26, 116, 6, 18, dark(TIMB), lw=1.5)
p.line([(104, 104), (104, 44)], w=4); p.line([(104, 48), (146, 30)], w=4); p.line([(146, 30), (146, 62)], w=1.5); crate(p, 139, 76, 14); crate(p, 88, 104); crate(p, 76, 104); crate(p, 82, 92)
boat(p, 142, 118, 1.2, (120, 70, 50)); p.line([(168, 118), (168, 68)], w=2.5); p.poly([(171, 70), (194, 104), (171, 108)], (248, 238, 214)); p.poly([(165, 76), (165, 108), (148, 106)], (238, 222, 190)); p.save("art/quay.png")
p = Pen(130, 130); p.shadow(8, 102, 116, 20)
house(p, 14, 112, 92, 42, (92, 74, 66), (236, 210, 160), 28, win=3, chimney=True)
for a, b in ((47, 70), (47, 112), (76, 70), (106, 70)): p.line([(a, b), (a, 112)], (110, 72, 46), 3)
p.line([(47, 92), (106, 92)], (110, 72, 46), 3); p.line([(22, 74), (4, 74)], w=2.5); p.rect(0, 78, 17, 16, (228, 180, 86), lw=1.5); p.rect(4, 82, 7, 8, (250, 240, 216), lw=1)
for k in range(3): p.oval(108 + k * 6 - (k == 2) * 9, 98 - (k == 2) * 10, 11, 13, (150, 100, 62), lw=1.5)
p.save("art/tavern.png")
p = Pen(130, 120); p.shadow(8, 92, 116, 20)
house(p, 12, 102, 94, 32, (76, 128, 128), (250, 244, 228), 26, win=3); p.oval(20, 50, 18, 18, (250, 244, 228)); p.rect(27, 53, 4, 12, (190, 70, 56), o=None); p.rect(23, 57, 12, 4, (190, 70, 56), o=None)
for k in range(4): p.oval(100 + (k % 2) * 9, 92 - (k // 2) * 7 + 2, 12, 10, (110, 150, 84), lw=1)
p.save("art/infirmary.png")
p = Pen(80, 150); p.shadow(8, 126, 66, 18)
p.poly([(20, 138), (28, 44), (50, 44), (58, 138)], (246, 236, 214))
for k in (0, 1, 2): a = 58 + k * 28; p.poly([(27 - k * 2.4, a), (51 + k * 2.4, a), (52.4 + k * 2.4, a + 13), (25.6 - k * 2.4, a + 13)], (190, 84, 58), w=1)
p.rect(24, 36, 30, 8, STONE); p.rect(30, 20, 18, 16, (255, 220, 130)); p.poly([(26, 20), (39, 6), (52, 20)], (84, 106, 122)); p.save("art/lighthouse.png")
p = Pen(90, 90); p.shadow(8, 64, 74, 16)
for a in (18, 68): p.line([(a, 76), (a, 30)], (170, 126, 82), 4)
p.line([(12, 40), (76, 40)], (170, 126, 82), 4); p.line([(18, 74), (68, 34)], (170, 126, 82), 3); p.rect(12, 58, 66, 18, STONE)
for a in range(3): p.line([(12 + 20 * a + 8, 58), (12 + 20 * a + 8, 66)], w=1); p.line([(12 + 20 * a + 18, 66), (12 + 20 * a + 18, 76)], w=1)
p.line([(12, 66), (78, 66)], w=1); crate(p, 40, 58); p.save("art/scaffold.png")
p = Pen(110, 100); boat(p, 10, 72, 2, (120, 70, 50)); p.line([(52, 72), (52, 8)], w=3); p.poly([(56, 10), (94, 60), (56, 66)], (250, 240, 216)); p.poly([(48, 18), (48, 66), (18, 62)], (238, 222, 190)); p.line([(14, 78), (92, 78)], (228, 180, 86), 2); p.save("art/ship.png")
p = Pen(64, 60); boat(p, 8, 42, 1.05); p.line([(30, 42), (30, 8)], w=2); p.poly([(33, 10), (54, 36), (33, 38)], (214, 226, 210)); p.save("art/boat.png")

# ---------- faces: hair, skin, hat and collar from a small set
SK = [(244, 208, 172), (226, 178, 134), (188, 132, 92), (140, 92, 64), (250, 222, 196)]
HA = [(70, 46, 32), (178, 112, 54), (222, 184, 108), (44, 38, 40), (186, 182, 176), (150, 70, 42)]
for k in range(24):
    r = random.Random(k * 7 + 1); p = Pen(64, 64); bg = [(200, 216, 204), (238, 214, 168), (214, 196, 208), (190, 208, 222)][k % 4]
    p.rect(0, 0, 64, 64, bg, o=None); s, h = SK[k % 5], HA[r.randrange(6)] if k % 8 else HA[4]; c = [(60, 124, 132), (190, 84, 58), (120, 92, 130), (206, 160, 80), (84, 106, 122)][r.randrange(5)]
    long = k % 2
    if long: p.oval(12, 10, 40, 50, h)
    p.oval(6, 48, 52, 40, c); p.rect(26, 40, 12, 14, dark(s, .9), o=None); p.poly([(24, 50), (40, 50), (32, 59)], (246, 236, 214), w=1)
    p.oval(16, 14, 32, 34, s)
    if long: p.d.pieslice([15 * Q, 9 * Q, 49 * Q, 41 * Q], 180, 360, fill=h, outline=INK, width=2 * Q)
    else: p.d.chord([14 * Q, 8 * Q, 50 * Q, 40 * Q], 190, 350, fill=h, outline=INK, width=2 * Q)
    if k % 3 == 1: p.d.pieslice([12 * Q, 4 * Q, 52 * Q, 36 * Q], 180, 360, fill=c, outline=INK, width=2 * Q); p.rect(9, 18, 46, 5, dark(c, .8), lw=1.5)
    for a in (25, 36): p.oval(a, 30, 3.4, 4, INK, o=None)
    p.d.arc([27 * Q, 34 * Q, 37 * Q, 42 * Q], 20, 160, fill=(130, 60, 48), width=int(1.6 * Q))
    if not long and k % 4 == 2: p.d.chord([19 * Q, 30 * Q, 45 * Q, 50 * Q], 10, 170, fill=h, outline=INK, width=Q)
    p.oval(20, 36, 5, 3, (226, 138, 112, 130), o=None); p.oval(39, 36, 5, 3, (226, 138, 112, 130), o=None)
    p.i.resize((96, 96), Image.LANCZOS).convert("RGB").save(f"art/faces/{k}.png", optimize=True)

# ---------- goods as things to pick up
def good(name, f): p = Pen(64, 64); p.shadow(8, 46, 48, 12); f(p); p.save(f"art/{name}.png")
def g_fish(p):
    p.poly([(6, 30), (6, 56), (58, 56), (58, 30)], (196, 150, 96)); p.line([(6, 43), (58, 43)], w=1.5)
    for k in range(4): p.oval(8 + k * 11, 14 + (k % 2) * 5, 16, 24, (150, 184, 194), lw=1.8); p.oval(13 + k * 11, 19 + (k % 2) * 5, 4, 4, INK, o=None)
    p.rect(6, 36, 52, 20, (196, 150, 96)); p.line([(6, 46), (58, 46)], w=1.5)
def g_bread(p):
    for a, b in ((8, 34), (28, 38), (16, 20)): p.oval(a, b, 32, 19, (220, 164, 88)); [p.line([(a + 9 + q * 7, b + 4), (a + 6 + q * 7, b + 13)], (150, 96, 44), 2) for q in range(3)]
def g_grain(p): p.poly([(14, 58), (8, 34), (18, 20), (46, 20), (56, 34), (50, 58)], (222, 200, 150)); p.oval(17, 12, 30, 14, (228, 180, 86)); p.line([(18, 24), (46, 24)], (150, 96, 44), 3); p.line([(32, 54), (32, 34)], (170, 120, 50), 2); [p.line([(32, 48 - q * 6), (32 + s * 8, 42 - q * 6)], (170, 120, 50), 2) for q in range(3) for s in (-1, 1)]
def g_timber(p): [ (p.oval(a, b, 20, 20, (206, 162, 108)), p.oval(a + 5, b + 5, 10, 10, (184, 138, 88), lw=1.2)) for a, b in ((4, 38), (22, 38), (40, 38), (13, 22), (31, 22), (22, 6)) ]
def g_cloth(p): [p.rect(8 + k, 42 - k * 11, 46 - k * 2, 12, c) for k, c in enumerate([(60, 124, 132), (196, 84, 66), (228, 180, 86)])]; p.line([(30, 20), (30, 54)], (246, 236, 214), 3)
def g_remedy(p): p.rect(26, 6, 12, 10, (170, 126, 82)); p.poly([(27, 16), (37, 16), (37, 24), (50, 40), (50, 56), (14, 56), (14, 40), (27, 24)], (190, 222, 208)); p.poly([(16, 40), (48, 40), (48, 54), (16, 54)], (84, 150, 110), o=None); p.rect(24, 38, 16, 14, (250, 244, 228), lw=1.2); p.rect(30, 40, 4, 10, (190, 70, 56), o=None); p.rect(27, 43, 10, 4, (190, 70, 56), o=None)
def g_coin(p): [p.oval(12 + (k % 2) * 3, 42 - k * 8, 38, 16, (232, 186, 88)) for k in range(5)]; p.oval(20, 13, 24, 9, (246, 212, 130), lw=1)
for n_, f_ in list(globals().items()):
    if n_.startswith("g_"): good(n_[2:], f_)

# ---------- line icons as svg; two colours so that they read on light and dark
def icon(name, body): open(f"art/icons/{name}.svg", "w").write(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="#3a2a1e" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">{body}</svg>')
A, B, C = 'fill="#e8b45a"', 'fill="#c2573d"', 'fill="#5aa0a6"'
icon("people", f'<circle cx="9" cy="8" r="3.6" {A}/><path d="M2.5 20c0-4 3-6.5 6.5-6.5s6.5 2.500 6.500 6.500z" {B}/><path d="M15 5a3.300 3.300 0 0 1 0 6.400M18 20h3.500c0-3.500-1.800-5.800-4.500-6.300"/>')
icon("web", f'<path d="M6 6C12 5 12 18 18 18M6 6c1 8 4 12 12 12M6 6c4-3 9-2 12 1"/><circle cx="6" cy="6" r="3" {B}/><circle cx="18" cy="18" r="3" {C}/><circle cx="18" cy="7" r="2.500" {A}/>')
icon("ledger", f'<path d="M4 4v16h16"/><path d="M7 15l4-5 3.500 3L20 6" stroke="#c2573d" stroke-width="2.400"/>')
icon("stores", f'<path d="M3 9l9-5 9 5v11H3z" {A}/><path d="M7 20v-7h10v7M7 16.500h10"/>')
icon("chronicle", f'<path d="M5 3h12l3 3v15H5z" fill="#f6ecd2"/><path d="M8 9h8M8 13h8M8 17h5"/>')
icon("build", f'<path d="M4 20l9-9" stroke-width="3.500"/><path d="M10 6l5-3 6 6-3 5z" {A}/>')
icon("close", '<path d="M6 6l12 12M18 6L6 18" stroke-width="2.600"/>')
icon("fold", '<path d="M5 9l7 7 7-7" stroke-width="2.600"/>')
icon("menu", '<path d="M4 7h16M4 12h16M4 17h16" stroke-width="2.600"/>')
icon("pause", f'<rect x="6" y="5" width="4" height="14" {B}/><rect x="14" y="5" width="4" height="14" {B}/>')
icon("play", f'<path d="M7 4l12 8-12 8z" {A}/>')
icon("fast", f'<path d="M3 5l8 7-8 7zM12 5l8 7-8 7z" {A}/>')
icon("faster", f'<path d="M2 6l6 6-6 6zM9 6l6 6-6 6zM16 6l6 6-6 6z" {A}/>')
icon("plus", '<path d="M12 5v14M5 12h14" stroke-width="3"/>')
icon("minus", '<path d="M5 12h14" stroke-width="3"/>')
icon("repair", f'<path d="M5 19l8-8" stroke-width="3.500"/><path d="M12 7a4.500 4.500 0 0 1 6-3l-2.500 3 1.500 2.500 3.500-1a4.500 4.500 0 0 1-6 4.500z" {A}/>')
icon("heart", f'<path d="M12 20C4 14 3 10 4.500 7 6.500 3.800 10.500 4.500 12 8c1.500-3.500 5.500-4.200 7.500-1C21 10 20 14 12 20z" {B}/>')
icon("ban", f'<circle cx="12" cy="12" r="8" fill="#f6ecd2"/><path d="M6.500 6.500l11 11" stroke="#c2573d" stroke-width="2.600"/>')
icon("clear", f'<circle cx="12" cy="12" r="4.500" {A}/><path d="M12 2.500v2M12 19.500v2M2.500 12h2M19.500 12h2M5.300 5.300l1.400 1.400M17.300 17.300l1.400 1.400M18.700 5.300l-1.400 1.400M6.700 17.300l-1.400 1.400"/>')
CL = '<path d="M7 15a4 4 0 0 1 .5-8 5.500 5.500 0 0 1 10.300 1.500A3.300 3.300 0 0 1 17.500 15z" fill="#{}"/>'
icon("breeze", '<path d="M3 9h11a2.800 2.800 0 1 0-2.800-2.800M3 13h15a2.800 2.800 0 1 1-2.800 2.800M3 17h8" stroke-width="2.200"/>')
icon("rain", CL.format("c9d6d6") + '<path d="M8 18l-1 3M12 18l-1 3M16 18l-1 3" stroke="#2f7f94" stroke-width="2.200"/>')
icon("fog", CL.format("eee6d2") + '<path d="M4 18h16M7 21h11"/>')
icon("storm", CL.format("8d97a4") + '<path d="M13 14l-3 4h4l-3 4" stroke="#d8912a" stroke-width="2.400"/>')
icon("cold", '<path d="M12 3v18M4.200 7.500l15.600 9M19.800 7.500l-15.600 9M9.500 4.500L12 7l2.500-2.500M9.500 19.500L12 17l2.500 2.500" stroke="#2f7f94" stroke-width="2.200"/>')
icon("moon", '<path d="M19 14.500A8 8 0 1 1 10 4.500a6.500 6.500 0 0 0 9 10z" fill="#dfe6ea"/>')
icon("bed", f'<path d="M3 6v13M3 16h18v3M21 16v-3a3 3 0 0 0-3-3H9v6" {C}/><circle cx="6" cy="12" r="1.800" {A}/>')
icon("anchor", f'<circle cx="12" cy="5" r="2.200" {A}/><path d="M12 7.500V21M7 11h10M4 14c.5 4.500 4 7 8 7s7.500-2.500 8-7" stroke-width="2.200"/>')
icon("food", f'<path d="M3 13h18c0 4.500-3.500 7-9 7s-9-2.500-9-7z" {B}/><path d="M8 9c0-2 1.500-2 1.500-4M13 9c0-2 1.500-2 1.500-4"/>')
Image.open("art/lighthouse.png").resize((68, 128)).crop((2, 6, 66, 70)).resize((256, 256), Image.LANCZOS).save("art/icon.png")
i = Image.new("RGBA", (8, 40)); ImageDraw.Draw(i).line([(6, 0), (1, 40)], fill=(220, 235, 240, 190), width=2); i.save("art/drop.png")
