"""Draws every picture of the game. Run: python3 tools/art.py (needs numpy and Pillow)."""
import math, os, random
import numpy as np
from PIL import Image, ImageDraw, ImageFilter

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "art")
SS = 4
INK, CLOAK, CLOAK_L, SCARF, CREAM = "#141828", "#3f74b8", "#86b8ee", "#e0683c", "#ffe9c4"


def rgb(c, a=255):
    c = c.lstrip("#")
    return tuple(int(c[i:i + 2], 16) for i in (0, 2, 4)) + (a,)


def mix(a, b, t):
    a, b = rgb(a), rgb(b)
    return tuple(int(a[i] + (b[i] - a[i]) * t) for i in range(3)) + (255,)


class Pen:
    """A supersampled canvas in units of the final picture."""
    def __init__(self, w, h):
        self.w, self.h = w, h
        self.im = Image.new("RGBA", (w * SS, h * SS), (0, 0, 0, 0))
        self.d = ImageDraw.Draw(self.im)

    def s(self, pts): return [(x * SS, y * SS) for x, y in pts]
    def poly(self, pts, c): self.d.polygon(self.s(pts), fill=c if isinstance(c, tuple) else rgb(c))
    def oval(self, x, y, rx, ry, c): self.d.ellipse([(x - rx) * SS, (y - ry) * SS, (x + rx) * SS, (y + ry) * SS], fill=c if isinstance(c, tuple) else rgb(c))
    def line(self, pts, w, c):
        c = c if isinstance(c, tuple) else rgb(c)
        self.d.line(self.s(pts), fill=c, width=int(w * SS), joint="curve")
        for x, y in pts: self.oval(x, y, w / 2, w / 2, c)
    def curve(self, pts, c): self.poly(smooth(pts), c)
    def done(self): return self.im.resize((self.w, self.h), Image.LANCZOS)


def smooth(pts, n=8):
    out, k = [], len(pts)
    for i in range(k):
        p0, p1, p2, p3 = (pts[(i + j) % k] for j in (-1, 0, 1, 2))
        for t in (j / n for j in range(n)):
            out.append(tuple(0.5 * (2 * p1[a] + (p2[a] - p0[a]) * t + (2 * p0[a] - 5 * p1[a] + 4 * p2[a] - p3[a]) * t * t
                                    + (3 * p1[a] - p0[a] - 3 * p2[a] + p3[a]) * t ** 3) for a in (0, 1)))
    return out


def save(im, name): im.save(os.path.join(ROOT, name), optimize=True)


# ---------------------------------------------------------------- the lamplighter
def hero(lean=0, bob=0, legs=((-7, 0), (7, 0)), tail=0, squash=0, blink=False, arm=0):
    p = Pen(112, 112)
    cx, foot = 56, 104
    top = foot - 78 + bob + squash
    for i, (dx, dy) in enumerate(legs):
        c = mix(INK, CLOAK, 0.25 if i else 0.05)
        p.line([(cx + lean * .2 + (-6 if i == 0 else 6), foot - 26), (cx + dx, foot - 5 + dy)], 8, c)
        p.oval(cx + dx + 3, foot - 4 + dy, 7, 4.5, c)
    hx = cx + lean
    body = [(hx - 4, top + 4), (hx + 14, top + 12), (hx + 19, top + 28), (cx + 20, foot - 30 + bob * .5),
            (cx + 23, foot - 16), (cx + 4, foot - 13), (cx - 14, foot - 15), (cx - 25 - tail, foot - 17 - tail * .35), (cx - 20, foot - 36 + bob * .5),
            (hx - 19, top + 26), (hx - 14, top + 9)]
    p.curve([(x - 1.5, y - 2) for x, y in body], INK)
    p.curve([(x + 1, y) for x, y in [(cx + (x - cx) * .93, top + (y - top) * .97 + 1) for x, y in body]], CLOAK)
    # lit front edge
    p.line(smooth([(hx + 13, top + 13), (hx + 17, top + 28), (cx + 18, foot - 30), (cx + 20, foot - 18), (cx + 18, foot - 30), (hx + 17, top + 28)])[8:30], 3, CLOAK_L)
    # hood opening and face
    p.oval(hx + 6, top + 23, 12.5, 13, INK)
    if blink:
        p.line([(hx + 4, top + 24), (hx + 7, top + 24)], 2, CREAM); p.line([(hx + 12, top + 24), (hx + 15, top + 24)], 2, CREAM)
    else:
        p.oval(hx + 5.5, top + 23, 2.7, 4.2, CREAM); p.oval(hx + 13.5, top + 23, 2.5, 4.2, CREAM)
    # scarf
    p.line([(hx - 14, top + 35), (hx, top + 40), (hx + 15, top + 36)], 8, SCARF)
    p.poly(smooth([(hx - 12, top + 32), (hx - 26 - tail, top + 32 - tail * .5), (hx - 34 - tail * 1.3, top + 40 - tail * .9), (hx - 24 - tail, top + 42 - tail * .5), (hx - 12, top + 41)]), SCARF)
    p.line([(cx + 8, foot - 36), (cx + 22, foot - 40 + arm)], 7, mix(CLOAK, INK, .35))
    return p.done()


def sheet(frames, cols, name):
    w, h = frames[0].size
    rows = math.ceil(len(frames) / cols)
    im = Image.new("RGBA", (w * cols, h * rows))
    for i, f in enumerate(frames): im.paste(f, (i % cols * w, i // cols * h))
    save(im, name)


def make_hero():
    f = [hero(bob=b, tail=t, blink=k) for b, t, k in ((0, 0, 0), (1, 1, 0), (2, 2, 0), (1, 1, 0), (0, 0, 0), (1, 1, 1), (2, 2, 0), (1, 1, 0))]
    for i in range(8):
        a = i / 8 * math.tau
        legs = tuple((math.cos(a + o) * 17, min(0, -math.sin(a + o) * 11)) for o in (0, math.pi))
        f.append(hero(lean=7, bob=-abs(math.sin(a)) * 5 + 2, legs=legs, tail=10 + 4 * math.sin(a * 2)))
    f += [hero(lean=3, bob=-5, legs=((-9, -6), (9, -14)), tail=-3, arm=-8),           # 16 rise
          hero(lean=2, bob=-3, legs=((-10, -4), (8, -8)), tail=14, arm=-14),           # 17 fall
          hero(lean=-3, bob=0, legs=((8, -10), (13, 0)), tail=8, arm=-20),             # 18 wall
          hero(lean=-8, bob=2, legs=((-12, 0), (12, -4)), tail=-6, blink=True),        # 19 hurt
          hero(bob=8, squash=4, legs=((-12, 0), (12, 0)), tail=4)]                     # 20 land
    f += [Image.new("RGBA", (112, 112))] * 3
    sheet(f, 8, "hero.png")


def make_lantern():
    p = Pen(48, 64)
    p.line([(24, 2), (24, 12)], 3, "#8d99b8")
    p.poly([(14, 20), (34, 20), (29, 11), (19, 11)], "#54617f")
    p.poly([(15, 20), (33, 20), (35, 46), (13, 46)], "#ffca6e")
    p.oval(24, 34, 6, 10, "#fff6dd")
    for x in (15, 33): p.line([(x, 20), (x + (x - 24) * .15, 46)], 3, "#54617f")
    p.poly([(10, 45), (38, 45), (35, 53), (13, 53)], "#54617f")
    save(p.done(), "lantern.png")


# ---------------------------------------------------------------- creatures
def make_shade():
    f = []
    for i in range(6):
        a = i / 6 * math.tau
        p = Pen(128, 112)
        for lay, col, g in ((0, "#0a0c18", 0), (1, "#1a1c38", 5)):
            pts = [(34 + g, 96)]
            for k in range(11):
                t = k / 10
                x = 22 + g + t * (84 - 2 * g)
                y = 62 - math.sin(t * math.pi) ** .8 * (42 - g) + math.sin(a + k * 1.9) * (4 if k not in (0, 10) else 7) + g
                if k in (2, 8): y -= 13 - g            # horns
                pts.append((x, y))
            pts += [(96 - g, 96)]
            for k in range(6): pts.append((92 - g - k * (58 - 2 * g) / 5, 100 + (6 if k % 2 else -5) * math.sin(a + k)))
            p.curve(pts, col)
        f.append(p.done())
    sheet(f, 6, "shade.png")
    p = Pen(128, 112)
    for s in (-1, 1):
        p.poly(smooth([(64 + s * 6 + 10, 58), (64 + s * 15 + 10, 47), (64 + s * 22 + 10, 52), (64 + s * 15 + 10, 61)]), "#c8f4ff")
    save(p.done(), "shade_eyes.png")


def make_moth():
    f = []
    for i in range(6):
        o = abs(math.cos(i / 6 * math.pi))
        p = Pen(96, 80)
        for s in (-1, 1):
            w = s * (8 + 28 * o)
            p.curve([(48, 40), (48 + w * .7, 14), (48 + w * 1.15, 12), (48 + w, 34), (48 + w * .4, 44)], "#8fa7b8")
            p.curve([(48, 42), (48 + w * .8, 46), (48 + w * .7, 64), (48 + w * .25, 60)], "#6b8199")
            p.oval(48 + w * .72, 26, 3.5 * (.4 + o), 5, "#e9dcb8"); p.oval(48 + w * .72, 26, 1.8 * (.4 + o), 2.6, "#2b3350")
            p.line([(48 + s * 2, 26), (48 + s * 9, 14)], 1.6, "#d9e2e8")
        p.oval(48, 42, 5.5, 17, "#d8dfe2"); p.oval(48, 30, 6, 6, "#f2f0e4")
        f.append(p.done())
    sheet(f, 6, "moth.png")


def make_husk():
    """Frame 0-3 walking flesh, 4 the stone it becomes in light."""
    f = []
    for i in range(5):
        stone = i == 4
        a = i / 4 * math.tau
        p = Pen(112, 112)
        c1, c2, c3 = ("#3a4356", "#77839b", "#a9b4c8") if stone else ("#120f1e", "#3a2f4c", "#5b4a72")
        l = 0 if stone else math.sin(a) * 8
        p.line([(40, 84), (38 + l, 105)], 15, c1); p.line([(72, 84), (74 - l, 105)], 15, c1)
        b = 0 if stone else abs(math.cos(a)) * 3
        p.poly([(24, 30 + b), (36, 20 + b), (76, 20 + b), (88, 30 + b), (86, 92), (26, 92)], c1)
        p.poly([(29, 33 + b), (39, 25 + b), (73, 25 + b), (83, 33 + b), (81, 87), (31, 87)], c2)
        p.poly([(29, 33 + b), (39, 25 + b), (73, 25 + b), (83, 33 + b)], c3)
        p.line([(52, 60 + b), (46, 70 + b), (53, 80)], 2.4, c1); p.line([(74, 40 + b), (68, 50 + b)], 2.4, c1)
        for x in (43, 65): p.oval(x, 48 + b, 6.5, 5, INK)
        p.line([(42, 63 + b), (50, 66 + b), (58, 63 + b), (68, 66 + b)], 3, INK)
        f.append(p.done())
    sheet(f, 5, "husk.png")


# ---------------------------------------------------------------- the world
def noise(w, h, cell, rng):
    gw, gh = max(1, w // cell), max(1, h // cell)
    g = rng.random((gh, gw))
    ys, xs = np.arange(h) / cell, np.arange(w) / cell
    y0, x0 = ys.astype(int), xs.astype(int)
    fy, fx = (ys - y0)[:, None], (xs - x0)[None]
    fy, fx = fy * fy * (3 - 2 * fy), fx * fx * (3 - 2 * fx)
    at = lambda y, x: g[np.ix_(y % gh, x % gw)]
    return (at(y0, x0) * (1 - fx) + at(y0, x0 + 1) * fx) * (1 - fy) + (at(y0 + 1, x0) * (1 - fx) + at(y0 + 1, x0 + 1) * fx) * fy


N, E, S, W = 1, 2, 4, 8
VARIANTS = 4


def make_tiles():
    """Columns: which sides are open (bits N E S W). Rows: variants, then slick stone."""
    rnd, rng = random.Random(5), np.random.default_rng(5)
    T = 64
    im = Image.new("RGBA", (T * 16, T * (VARIANTS + 1)))
    grain = noise(T, T, 8, rng) * .6 + noise(T, T, 4, rng) * .4
    for v in range(VARIANTS + 1):
        slick = v == VARIANTS
        for m in range(16):
            p = Pen(T, T)
            base = "#625a62" if not slick else "#2f5a5c"
            p.poly([(0, 0), (T, 0), (T, T), (0, T)], mix(base, INK, .62))
            split = {0: [(0, 0, T, T)], 1: [(0, 0, T, 32), (0, 32, 28, T), (28, 32, T, T)], 2: [(0, 0, 38, 32), (38, 0, T, 32), (0, 32, T, T)],
                     3: [(0, 0, 32, T), (32, 0, T, 34), (32, 34, T, T)], 4: [(0, 0, T, T)]}[v]
            for (x0, y0, x1, y1) in split:
                c = mix(base, "#8b7f7e" if not slick else "#3f7d78", rnd.random() * .55)
                g = 2.2
                q = [(x0 + g + rnd.random() * 2, y0 + g + 2), (x0 + g + 4, y0 + g), (x1 - g - 4, y0 + g), (x1 - g, y0 + g + 3),
                     (x1 - g - rnd.random() * 2, y1 - g - 3), (x1 - g - 4, y1 - g), (x0 + g + 4, y1 - g), (x0 + g, y1 - g - 3)]
                p.poly(q, mix("#%02x%02x%02x" % c[:3], INK, .28))
                p.poly([(x, y - 1.6) for x, y in q], c)
                p.line([(q[1][0], q[1][1]), (q[2][0], q[2][1])], 1.6, mix("#%02x%02x%02x" % c[:3], "#e0d2c4", .35))
                if rnd.random() < .5 and not slick:
                    x, y = x0 + 12 + rnd.random() * (x1 - x0 - 24), y0 + 8
                    p.line([(x, y), (x + 4, y + 8), (x + 1, y + 15)], 1.4, mix(base, INK, .6))
            a = np.asarray(p.done()).astype(float)
            a[..., :3] *= (.82 + .36 * grain)[..., None]
            # Open sides: broken outline, light lip, moss on top.
            alpha = a[..., 3]
            yy, xx = np.mgrid[0:T, 0:T].astype(float)
            wob = 2.2 + 2.0 * np.sin(np.arange(T) / T * math.tau * 2 + v * 1.7) + 1.2 * np.sin(np.arange(T) / T * math.tau * 5 + v)
            d = np.full((T, T), 99.0)
            if m & N: d = np.minimum(d, yy - 0)
            if m & S: d = np.minimum(d, T - 1 - yy - wob[None])
            if m & W: d = np.minimum(d, xx - wob[:, None] * .7)
            if m & E: d = np.minimum(d, T - 1 - xx - wob[:, None] * .7)
            R = 13
            for bits, cx, cy in ((N | W, R, R), (N | E, T - 1 - R, R), (S | W, R + 2, T - 1 - R - 2), (S | E, T - 1 - R - 2, T - 1 - R - 2)):
                if m & bits == bits:
                    c = ((xx < cx) if bits & W else (xx > cx)) & ((yy < cy) if bits & N else (yy > cy))
                    d = np.where(c, np.minimum(d, R - np.hypot(xx - cx, yy - cy)), d)
            a[..., 3] = alpha * np.clip(d + .5, 0, 1)
            lip = np.clip(1 - np.abs(d - 3) / 3.5, 0, 1)[..., None]
            a[..., :3] = a[..., :3] * (1 - lip * .5) + np.array(rgb("#d8ccc4")[:3]) * lip * .5
            if m & N:
                moss = noise(T, T, 8, rng)
                depth = 5 + 7 * moss[8][None] + 4 * np.sin(xx / T * math.tau * 3 + v)
                t = np.clip((depth - yy) / 2.5, 0, 1)[..., None] * (1 if not slick else .4)
                shade = np.clip(1 - yy / 11, 0, 1)[..., None]
                col = np.array(rgb("#3f7a6c")[:3]) * (1 - shade) + np.array(rgb("#86c9a4")[:3]) * shade
                a[..., :3] = a[..., :3] * (1 - t) + col * t
            if slick:
                run = np.clip(np.sin(xx / T * math.tau * 3) * .5 + np.sin(xx / T * math.tau * 5 + 1) * .5, 0, 1)
                gl = (run * .55)[..., None]
                a[..., :3] = a[..., :3] * (1 - gl) + np.array(rgb("#7fe0c0")[:3]) * gl
            im.paste(Image.fromarray(np.clip(a, 0, 255).astype(np.uint8), "RGBA"), (m * T, v * T))
    save(im, "tiles.png")


def make_props():
    p = Pen(64, 64)                                                     # thorns
    for x, h, l in ((8, 34, -5), (20, 50, 3), (33, 40, -3), (44, 54, 4), (56, 36, 5)):
        p.poly([(x - 7, 64), (x + l, 64 - h), (x + 7, 64)], "#3b1f3a"); p.poly([(x - 2, 64), (x + l, 64 - h), (x + 7, 64)], "#7a2f55")
        p.poly([(x + l * .72 - 2.2, 64 - h * .72), (x + l, 64 - h), (x + l * .72 + 2.6, 64 - h * .72)], "#ff7d8c")
    p.line([(0, 63), (64, 63)], 5, "#3b1f3a")
    save(p.done(), "thorns.png")
    p = Pen(64, 64)                                                     # plank, one tile
    p.poly([(0, 2), (64, 2), (64, 16), (0, 16)], "#2a2030"); p.poly([(0, 2), (64, 2), (64, 12), (0, 12)], "#8a6a55"); p.poly([(0, 2), (64, 2), (64, 5), (0, 5)], "#c9a27a")
    p.line([(31, 3), (31, 13)], 2, "#4a3540"); p.oval(12, 8, 1.6, 1.6, "#2a2030"); p.oval(50, 8, 1.6, 1.6, "#2a2030")
    save(p.done(), "plank.png")
    for w in (3,):                                                 # moving platforms
        p = Pen(64 * w, 40)
        p.poly([(6, 4), (64 * w - 6, 4), (64 * w - 14, 34), (14, 34)], "#1d2436"); p.poly([(4, 2), (64 * w - 4, 2), (64 * w - 6, 20), (6, 20)], "#7a8aa8")
        p.poly([(4, 2), (64 * w - 4, 2), (64 * w - 4, 7), (4, 7)], "#c3d2ec")
        for k in range(w * 2): p.oval(20 + k * (64 * w - 40) / (w * 2 - 1), 13, 3, 3, "#2b3550")
        save(p.done(), f"mover{w}.png")
    p = Pen(96, 192)                                                    # lamp post
    p.poly([(30, 192), (66, 192), (58, 178), (38, 178)], "#54617f"); p.line([(48, 180), (48, 62)], 8, "#54617f"); p.line([(46, 180), (46, 62)], 2.5, "#8d9cc0")
    p.poly([(26, 26), (70, 26), (60, 10), (36, 10)], "#54617f"); p.oval(48, 8, 5, 5, "#54617f")
    p.poly([(29, 28), (67, 28), (61, 62), (35, 62)], "#26304a"); p.line([(29, 28), (35, 62), (61, 62), (67, 28)], 4, "#54617f")
    save(p.done(), "lamp.png")
    p = Pen(96, 192); p.poly([(32, 30), (64, 30), (59, 60), (37, 60)], "#ffc869"); p.oval(48, 46, 8, 13, "#fff6dd"); save(p.done(), "lamp_fire.png")
    p = Pen(64, 64)                                                     # ember
    p.curve([(32, 8), (44, 28), (46, 44), (32, 56), (18, 44), (22, 30)], "#ff7a3c"); p.curve([(33, 22), (40, 36), (39, 46), (32, 51), (25, 45), (27, 36)], "#ffc05a"); p.oval(32, 43, 4, 6, "#fff3cf")
    save(p.done(), "ember.png")
    p = Pen(128, 192)                                                   # way out
    p.poly([(8, 192), (8, 70), (24, 30), (64, 8), (104, 30), (120, 70), (120, 192)], "#54617f"); p.poly([(14, 192), (14, 72), (28, 36), (64, 16), (100, 36), (114, 72), (114, 192)], "#7a8aa8")
    p.poly([(24, 192), (24, 76), (36, 46), (64, 30), (92, 46), (104, 76), (104, 192)], "#0b0e1a")
    for k in range(5): p.poly([(24 + k * 9, 192 - k * 15), (104, 192 - k * 15), (104, 180 - k * 15), (24 + k * 9, 180 - k * 15)], mix("#2a3450", "#5a6b90", k / 5))
    save(p.done(), "door.png")
    p = Pen(256, 384)                                                   # the great beacon
    p.poly([(40, 384), (216, 384), (190, 340), (66, 340)], "#54617f"); p.poly([(84, 340), (172, 340), (160, 190), (96, 190)], "#6f6a74")
    p.poly([(84, 340), (110, 340), (114, 190), (96, 190)], "#948c90")
    p.poly([(30, 190), (226, 190), (200, 150), (56, 150)], "#54617f"); p.poly([(30, 190), (226, 190), (222, 180), (34, 180)], "#9fb3d6")
    for x in (44, 212): p.line([(x, 184), (128 + (x - 128) * .75, 40)], 8, "#54617f")
    p.poly([(40, 50), (216, 50), (170, 14), (86, 14)], "#54617f"); p.oval(128, 10, 10, 8, "#54617f")
    save(p.done(), "beacon.png")
    y, x = np.mgrid[0:256, 0:256]                                       # soft glow
    g = np.clip(1 - np.hypot(x - 127.5, y - 127.5) / 127, 0, 1) ** 2.4
    save(Image.fromarray(np.dstack([np.full((256, 256, 3), 255, np.uint8), (g * 255).astype(np.uint8)]), "RGBA"), "glow.png")
    p = Pen(96, 96); p.line([(4, 90), (30, 40), (60, 12)], 3, "#31504f")
    for t in range(6):
        x, y = 8 + t * 10, 82 - t * 14
        p.curve([(x, y), (x + 16, y - 4), (x + 24, y + 6), (x + 10, y + 7)], "#3f7a6c"); p.curve([(x, y), (x - 6, y - 14), (x + 4, y - 20), (x + 6, y - 6)], "#5a9c84")
    save(p.done(), "fern.png")
    p = Pen(64, 192)
    for x, l in ((14, 120), (26, 176), (40, 96), (50, 146)):
        pts = [(x + math.sin(t * 1.1 + x) * 3, t * l / 12) for t in range(13)]; p.line(pts, 2.4, "#2f5a52")
        for q in pts[2::2]: p.oval(q[0] + 3, q[1], 4, 2.4, "#4f8f7a")
    save(p.done(), "vine.png")


def make_backdrops():
    W, H = 1536, 768
    rng, rnd = np.random.default_rng(3), random.Random(8)
    y = np.linspace(0, 1, 256)[:, None, None]
    sky = (np.array([18, 24, 48]) * (1 - y) + np.array([46, 66, 104]) * y) * np.ones((256, 16, 1))
    save(Image.fromarray(np.clip(sky, 0, 255).astype(np.uint8), "RGB"), "sky.png")

    def layer(col, dark, name, seed, draw):
        rnd.seed(seed)
        im = Image.new("L", (W * 2, H * 2)); d = ImageDraw.Draw(im)
        def wrap(f):
            for o in (-W, 0, W): f(o)
        draw(d, wrap)
        m = im.resize((W, H), Image.LANCZOS)
        a = np.asarray(m).astype(float) / 255
        n = noise(W, H, 48, rng) * .5 + noise(W, H, 12, rng) * .3 + noise(W, H, 6, rng) * .2
        yy = np.linspace(0, 1, H)[:, None]
        c = np.array(rgb(col)[:3]) * (.72 + .5 * n)[..., None]
        c = c * (1 - yy[..., None] * .6) + np.array(rgb(dark)[:3]) * yy[..., None] * .6
        # a thin lighter edge, as if light came from above
        up = np.roll(a, 3, 0); edge = np.clip(a - up, 0, 1)[..., None]
        c = c + edge * 34
        save(Image.fromarray(np.dstack([np.clip(c, 0, 255), a * 255]).astype(np.uint8), "RGBA"), name)

    def R(d, x0, y0, x1, y1): d.rectangle([x0 * 2, y0 * 2, x1 * 2, y1 * 2], fill=255)
    def P(d, pts): d.polygon([(x * 2, y * 2) for x, y in pts], fill=255)

    def far(d, wrap):                                       # a drowned town: towers and arches
        for i in range(13):
            x, w, t = i * W / 13 + rnd.random() * 40, 46 + rnd.random() * 60, 230 + rnd.random() * 260
            roof = rnd.random() < .5
            wins = [(rnd.random(), rnd.random()) for _ in range(5)]
            def f(o):
                R(d, x + o, t, x + o + w, H)
                if roof: P(d, [(x + o - 6, t), (x + o + w / 2, t - 52), (x + o + w + 6, t)])
                else:
                    for k in range(4): R(d, x + o + k * w / 4, t - 11, x + o + k * w / 4 + w / 8, t)
                for a, b in wins: d.rectangle([(x + o + 9 + a * (w - 24)) * 2, (t + 22 + b * 150) * 2, (x + o + 15 + a * (w - 24)) * 2, (t + 36 + b * 150) * 2], fill=60)
            wrap(f)
        for i in range(4):
            x = i * W / 4 + 60
            def f(o):
                R(d, x + o, 560, x + o + 300, 582)
                for k in range(4):
                    R(d, x + o + k * 92, 580, x + o + k * 92 + 20, H)
                    d.pieslice([(x + o + k * 92 + 12) * 2, 570 * 2, (x + o + k * 92 + 100) * 2, 670 * 2], 180, 360, fill=0) if False else None
            wrap(f)

    def mid(d, wrap):                                       # cave teeth and pillars
        for i in range(26):
            x, w, h = rnd.random() * W, 20 + rnd.random() * 70, 60 + rnd.random() * 250
            wrap(lambda o: P(d, [(x + o - w, -4), (x + o + w, -4), (x + o + w * .3, h * .5), (x + o + 4, h), (x + o - w * .35, h * .55)]))
        for i in range(24):
            x, w, h = rnd.random() * W, 30 + rnd.random() * 90, 50 + rnd.random() * 220
            wrap(lambda o: P(d, [(x + o - w, H), (x + o - w * .4, H - h * .55), (x + o - 4, H - h), (x + o + w * .3, H - h * .5), (x + o + w, H)]))
        for i in range(4):
            x, w = i * W / 4 + 90 + rnd.random() * 120, 34 + rnd.random() * 20
            wrap(lambda o: P(d, [(x + o - w * 1.8, -4), (x + o + w * 1.8, -4), (x + o + w * .7, 150), (x + o + w * .6, 520), (x + o + w * 1.9, H), (x + o - w * 1.9, H), (x + o - w * .7, 540), (x + o - w * .6, 170)]))
    layer("#8a8894", "#44485c", "far.png", 21, far)
    layer("#5c5a68", "#2c2e40", "mid.png", 4, mid)


def make_morning():
    W, H = 1280, 720
    y = np.linspace(0, 1, H)[:, None]; x = np.linspace(-1, 1, W)[None]
    stops = [(0, "#6f8fc4"), (.35, "#e8b8a8"), (.62, "#ffd9a0"), (1, "#ffe9c4")]
    a = np.zeros((H, W, 3))
    for k in range(3): a[..., k] = np.interp(y[:, 0], [s[0] for s in stops], [rgb(s[1])[k] for s in stops])[:, None]
    sun = np.clip(1 - np.hypot(x * 1.78 * .5, y - .66) / .55, 0, 1) ** 2
    a += sun[..., None] * np.array([60, 50, 30])
    im = Image.fromarray(np.clip(a, 0, 255).astype(np.uint8), "RGB").convert("RGBA").resize((W * 2, H * 2))
    d = ImageDraw.Draw(im); rnd = random.Random(12)
    R = lambda b, c: d.rectangle([v * 2 for v in b], fill=c); P = lambda p, c: d.polygon([(u * 2, v * 2) for u, v in p], fill=c)
    for depth, col, base in ((0, "#c99a94", 520), (1, "#8f6f86", 575), (2, "#4a3a5c", 640)):
        c = rgb(col); u = -20
        while u < W:
            w = 34 + rnd.random() * 46; t = base - 30 - rnd.random() * (120 - depth * 20)
            if depth == 2 and 520 < u + w and u < 1080: t = 668
            R((u, t, u + w, H), c)
            if rnd.random() < .7: P([(u - 5, t), (u + w / 2, t - 24 - rnd.random() * 26), (u + w + 5, t)], c)
            for _ in range(4):
                if depth and rnd.random() < .8: q, r = u + 8 + rnd.random() * (w - 20), t + 12 + rnd.random() * 60; R((q, r, q + 6, r + 10), rgb("#ffd27a"))
            u += w + rnd.random() * 12
    P([(0, H), (0, 690), (400, 668), (860, 668), (W, 694), (W, H)], rgb("#241a34"))
    im = im.resize((W, H), Image.LANCZOS)
    b = Image.open(os.path.join(ROOT, "beacon.png")).resize((200, 300), Image.LANCZOS); im.alpha_composite(b, (860, 380))
    g = Image.open(os.path.join(ROOT, "glow.png")).resize((420, 420)); g = Image.merge("RGBA", [Image.new("L", g.size, v) for v in (255, 236, 170)] + [g.getchannel("A")]); im.alpha_composite(g, (750, 230))
    e = Image.open(os.path.join(ROOT, "ember.png")).resize((74, 74), Image.LANCZOS); im.alpha_composite(e, (923, 404))
    h = Image.open(os.path.join(ROOT, "hero.png")).crop((0, 0, 112, 112)); im.alpha_composite(h, (640, 566))
    save(im.convert("RGB"), "morning.png")


def make_icon():
    p = Pen(256, 256); p.d.rounded_rectangle([0, 0, 256 * SS - 1, 256 * SS - 1], 52 * SS, fill=rgb("#151b33"))
    im = p.done()
    g = Image.open(os.path.join(ROOT, "glow.png")); im.alpha_composite(Image.merge("RGBA", [Image.new("L", g.size, v) for v in (255, 160, 70)] + [g.getchannel("A")]))
    im.alpha_composite(Image.open(os.path.join(ROOT, "lantern.png")).resize((168, 224), Image.LANCZOS), (44, 14))
    save(im, "icon.png")


if __name__ == "__main__":
    os.makedirs(ROOT, exist_ok=True)
    for f in (make_hero, make_lantern, make_shade, make_moth, make_husk, make_tiles, make_props, make_backdrops, make_morning, make_icon): f()
