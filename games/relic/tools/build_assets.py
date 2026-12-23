"""Makes the island: terrain mesh, height image for the water, mini map, plants, icons. Run: python3 tools/build_assets.py"""
import json, math, os, random
import numpy as np
from PIL import Image, ImageDraw, ImageFilter
os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
S = 200.0; N = 100                       # size in metres, cells
rng = np.random.default_rng(5)

def smooth(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1); return t * t * (3 - 2 * t)
_perm = rng.random((64, 64))
def vnoise(x, z):
    xi, zi = np.floor(x).astype(int), np.floor(z).astype(int); fx, fz = x - xi, z - zi
    fx, fz = fx * fx * (3 - 2 * fx), fz * fz * (3 - 2 * fz)
    p = lambda i, j: _perm[i % 64, j % 64]
    return (p(xi, zi) * (1 - fx) + p(xi + 1, zi) * fx) * (1 - fz) + (p(xi, zi + 1) * (1 - fx) + p(xi + 1, zi + 1) * fx) * fz
def fbm(x, z, o=4):
    s = 0; a = .5
    for _ in range(o): s = s + a * vnoise(x, z); x = x * 2.03 + 11; z = z * 2.03 + 5; a *= .5
    return s

# name: x, z, height, flat radius
PLACES = {"camp": (0, 56, 1.8, 7, 17), "cross": (0, 24, 5, 5), "temple": (0, -14, 12, 15), "weights": (-46, 12, 5, 13),
          "boulder": (50, 11, 4, 10), "summit": (50, -42, 12.9, 9, 3), "ledge": (58.5, -36, 12.5, 4.5, 5), "mirrors": (-30, -50, 8, 13)}
PATHS = [["camp", (5, 40, 3.6), "cross"], ["cross", (0, 10, 8), "temple"], ["cross", (-22, 20, 5.2), "weights"], ["cross", (24, 21, 4.6), "boulder"],
         ["temple", (-14, -34, 10.5), "mirrors"], ["weights", (-52, -14, 6.2), (-46, -36, 7.4), "mirrors"], ["temple", (24, -32, 12.6), "summit"]]
RAMP = (38, 66, -33, 3, 12.6, 3.6)       # x0 x1 z0 z1, height at z0 and z1

def height(x, z):
    r = np.hypot(x, z * 1.02); ang = np.arctan2(z, x)
    edge = 80 + 5 * np.sin(ang * 3 + 1) + 4 * np.sin(ang * 5 + 2.2) + 2.5 * np.sin(ang * 9)
    m = smooth(0, 1, (edge - r) / 26)
    h = -5 + m * (6.5 + 9 * (fbm(x / 26 + 3, z / 26 + 9) - .3) * m + 8 * np.exp(-((x) ** 2 + (z + 18) ** 2) / 1500))
    # cliffs around the north
    h = h + 6 * smooth(.45, .75, vnoise(x / 19 + 40, z / 19 + 7)) * smooth(0, 1, (edge - 10 - r) / 14) * smooth(20, -20, z)
    road = np.zeros_like(h)
    for p in PATHS:
        pts = [(PLACES[q][0], PLACES[q][1], PLACES[q][2]) if isinstance(q, str) else q for q in p]
        # a rounded line through the points
        fine = []
        for i in range(len(pts) - 1):
            p0, p1, p2, p3 = pts[max(i - 1, 0)], pts[i], pts[i + 1], pts[min(i + 2, len(pts) - 1)]
            for t in np.linspace(0, 1, 13)[:-1]:
                fine.append([.5 * (2 * p1[k] + (p2[k] - p0[k]) * t + (2 * p0[k] - 5 * p1[k] + 4 * p2[k] - p3[k]) * t * t + (3 * p1[k] - p0[k] - 3 * p2[k] + p3[k]) * t ** 3) for k in range(3)])
        fine.append(list(pts[-1]))
        best = np.full_like(h, 1e9); bh = np.zeros_like(h)
        for a, b in zip(fine, fine[1:]):
            dx, dz = b[0] - a[0], b[1] - a[1]
            t = np.clip(((x - a[0]) * dx + (z - a[1]) * dz) / (dx * dx + dz * dz), 0, 1)
            d = np.hypot(x - a[0] - dx * t, z - a[1] - dz * t)
            c = d < best; best = np.where(c, d, best); bh = np.where(c, a[2] + (b[2] - a[2]) * t, bh)
        k = smooth(9, 3.2, best); h = h * (1 - k) + bh * k
        road = np.maximum(road, smooth(3.0, 1.6, best + 1.2 * (vnoise(x / 2.3, z / 2.3) - .5)))
    x0, x1, z0, z1, h0, h1 = RAMP
    t = np.clip((z - z0) / (z1 - z0), 0, 1); rh = h0 + (h1 - h0) * t
    d = np.maximum(np.maximum(x0 - x, x - x1), np.maximum(z0 - z, z - z1))
    k = smooth(7, 0, d); h = h * (1 - k) + rh * k
    for n, (px, pz, ph, pr, *soft) in PLACES.items():
        d = np.hypot(x - px, z - pz); k = smooth(pr + (soft[0] if soft else 6), pr, d); h = h * (1 - k) + ph * k
    return h, road

xs = np.linspace(-S / 2, S / 2, N + 1); X, Z = np.meshgrid(xs, xs); H, ROAD = height(X, Z)
def sample(a, x, z):
    u, v = (x + S / 2) / S * N, (z + S / 2) / S * N; i, j = min(max(int(u), 0), N - 1), min(max(int(v), 0), N - 1); u -= i; v -= j
    return float((a[j, i] * (1 - u) + a[j, i + 1] * u) * (1 - v) + (a[j + 1, i] * (1 - u) + a[j + 1, i + 1] * u) * v)
def ground(x, z): return sample(H, x, z)
gz, gx = np.gradient(H, S / N); SLOPE = np.hypot(gx, gz)

def hexc(s): return np.array([int(s[i:i + 2], 16) for i in (1, 3, 5)]) / 255
SAND, GRASS, GRASS2, ROCK, ROAD_C, DEEP = map(hexc, ["#e6cf9a", "#86a04c", "#5f8446", "#8d7a6c", "#cdb083", "#5b8f86"])
def paint(X, Z, H, SL, RD):
    n = fbm(X / 9 + 2, Z / 9 + 4)[..., None]; col = GRASS * (1 - n) + GRASS2 * n
    s = smooth(2.3, 1.1, H + 1.4 * (vnoise(X / 5, Z / 5) - .5))[..., None]; col = col * (1 - s) + SAND * s
    r = smooth(.75, 1.05, SL)[..., None]; col = col * (1 - r) + ROCK * r
    col = col * (1 - RD[..., None] * .85) + ROAD_C * RD[..., None] * .85
    d = smooth(0, -3, H)[..., None]; return col * (1 - d) + DEEP * d
COL = paint(X, Z, H, SLOPE, ROAD)
def tohex(c): return "#%02x%02x%02x" % tuple(int(round(np.clip(v, 0, 1) * 255)) for v in c)

idx = []
for j in range(N):
    for i in range(N):
        a = j * (N + 1) + i; b = a + 1; c = a + N + 1; d = c + 1
        if max(H[j, i], H[j, i + 1], H[j + 1, i], H[j + 1, i + 1]) < -4.9: continue
        idx += [a, c, b, b, c, d] if (i + j) % 2 else [a, c, d, a, d, b]
pos = [[round(float(X[j, i]), 2), round(float(H[j, i]), 3), round(float(Z[j, i]), 2)] for j in range(N + 1) for i in range(N + 1)]
json.dump({"positions": pos, "colors": [tohex(COL[j, i]) for j in range(N + 1) for i in range(N + 1)], "indices": idx}, open("models/terrain.json", "w"), separators=(",", ":"))

# height for the water shader: grey 0..255 is -5..+1.4 m
fx = np.linspace(-S / 2, S / 2, 512); FX, FZ = np.meshgrid(fx, fx); FH, FR = height(FX, FZ)
Image.fromarray((np.clip((FH + 5) / 6.4, 0, 1) * 255).astype(np.uint8)).save("art/seabed.png")
Image.new("L", (8, 8), 0).save("art/deep.png")
# mini map
fx = np.linspace(-S / 2, S / 2, 512); g = np.gradient(FH, S / 511); c = paint(FX, FZ, FH, np.hypot(*g), FR)
c = c * (1 + np.clip((g[1] + g[0]) * -.45, -.35, .3))[..., None]
for lv in range(2, 18, 3): c = np.where((np.abs(((FH - lv))) < .10 + .10 * np.hypot(*g))[..., None], c * .82, c)
sea = hexc("#2f7f8c") * (1 - .35 * smooth(-1, -5, FH))[..., None]; k = smooth(-.1, .15, FH)[..., None]
c = sea * (1 - k) + c * k; ring = (np.abs(FH) < .22)[..., None]; c = np.where(ring, hexc("#f4e8c8"), c)
Image.fromarray((np.clip(c, 0, 1) * 255).astype(np.uint8)).save("art/map.png")

# low poly plants: vertex colours, flat faces
class M:
    def __init__(s): s.p = []; s.c = []
    def tri(s, a, b, c, col): s.p += [a, b, c]; s.c += [col] * 3
    def cone(s, y0, y1, r0, r1, n, col, cx=0, cz=0, tw=0, jit=0, col2=None):
        r = random.Random(n + int(y0 * 10))
        ring = lambda y, rad, t: [(cx + math.cos(i / n * math.tau + t) * rad * (1 + jit * r.uniform(-1, 1)), y + jit * r.uniform(-.3, .3), cz + math.sin(i / n * math.tau + t) * rad * (1 + jit * r.uniform(-1, 1))) for i in range(n)]
        a, b = ring(y0, r0, 0), ring(y1, r1, tw)
        for i in range(n):
            j = (i + 1) % n; q = col if i % 2 or not col2 else col2
            s.tri(a[i], b[i], a[j], q); s.tri(a[j], b[i], b[j], q)
            s.tri((cx, y0, cz), a[i], a[j], col)
            if r1 > .02: s.tri((cx, y1, cz), b[j], b[i], q)
    def save(s, name): json.dump({"positions": [[round(v, 3) for v in p] for p in s.p], "colors": s.c}, open(f"models/{name}.json", "w"), separators=(",", ":"))
m = M(); m.cone(0, 1.6, .28, .2, 6, "#6b4a35")
for k, (y, r, h) in enumerate([(1.1, 1.75, 1.9), (2.3, 1.4, 1.7), (3.4, 1.0, 1.7)]): m.cone(y, y + h, r, .0, 8, ["#5d9160", "#6ba364", "#7fb56c"][k], jit=.1, col2=["#548558", "#61965d", "#74a865"][k])
m.save("pine")
m = M(); prev = (0, 0)
for k in range(6):                       # palm: a bent trunk
    a = k * .75; bx = lambda y: .055 * y * y; m.cone(a, a + .8, .24 - .018 * k, .2 - .018 * k, 6, "#94704c" if k % 2 else "#a57f58", cx=bx(a + .4))
top = (.055 * 4.5 ** 2 + .05, 4.5, 0)
for k in range(8):
    t = k / 8 * math.tau; d = (math.cos(t), math.sin(t)); s = (-d[1], d[0]); g1, g2 = ("#6f9c45", "#5d8a3e") if k % 2 else ("#7fae4e", "#689645")
    P = [(0, 0, .12), (.9, .32, .42), (1.8, .02, .36), (2.5, -.75, .03)]
    for (r0, y0, w0), (r1, y1, w1) in zip(P, P[1:]):
        f = lambda r, y, w: (top[0] + d[0] * r + s[0] * w, top[1] + y - abs(w) * .45, d[1] * r + s[1] * w); mid = lambda r, y: (top[0] + d[0] * r, top[1] + y, d[1] * r)
        for sg, g in ((1, g1), (-1, g2)):
            q = [f(r0, y0, w0 * sg), mid(r0, y0), mid(r1, y1), f(r1, y1, w1 * sg)]
            for o in ([0, 1, 2], [0, 2, 3]): m.tri(*[q[i] for i in o], g)
m.save("palm")
m = M(); r = random.Random(3)
for k in range(7):
    t = k * 2.4; b = (math.cos(t) * .16, math.sin(t) * .16); w = (math.sin(t) * .055, -math.cos(t) * .055); h = r.uniform(.3, .55); l = r.uniform(.12, .3)
    m.tri((b[0] - w[0], 0, b[1] - w[1]), (b[0] + w[0], 0, b[1] + w[1]), (b[0] * (1 + l * 6), h, b[1] * (1 + l * 6)), r.choice(["#a8be62", "#93ad55", "#bccb74"]))
m.save("grass")
m = M(); r = random.Random(4)
for k in range(6):
    t = k * 2.4; b = (math.cos(t) * .22, math.sin(t) * .22); w = (math.sin(t) * .05, -math.cos(t) * .05); h = r.uniform(1.3, 1.9); l = r.uniform(.02, .1); c = r.choice(["#c2b45c", "#a9a852", "#d0c274"]); q = (b[0] * (1 + l * 6), h, b[1] * (1 + l * 6))
    m.tri((b[0] - w[0], 0, b[1] - w[1]), (b[0] + w[0], 0, b[1] + w[1]), q, c)
    if k % 2: m.cone(h - .32, h, .05, .04, 5, "#8a5a35", cx=q[0], cz=q[2])
m.save("reeds")
m = M(); r = random.Random(8)
for k in range(5):
    t = k * 1.3; b = (math.cos(t) * .2, math.sin(t) * .2); h = r.uniform(.4, .6); c = r.choice(["#f2c14e", "#f4f1de", "#e07a5f"])
    m.tri((b[0] - .015, 0, b[1]), (b[0] + .015, 0, b[1]), (b[0], h, b[1]), "#6d8f45")
    for q in range(5):
        a, e = q / 5 * math.tau, (q + .8) / 5 * math.tau; m.tri((b[0], h, b[1]), (b[0] + math.cos(e) * .09, h + .03, b[1] + math.sin(e) * .09), (b[0] + math.cos(a) * .09, h + .03, b[1] + math.sin(a) * .09), c)
m.save("flowers")
def ico(name, seed, squash, cols):
    r = random.Random(seed); g = (1 + 5 ** .5) / 2
    v = [(-1, g, 0), (1, g, 0), (-1, -g, 0), (1, -g, 0), (0, -1, g), (0, 1, g), (0, -1, -g), (0, 1, -g), (g, 0, -1), (g, 0, 1), (-g, 0, -1), (-g, 0, 1)]
    f = [(0, 11, 5), (0, 5, 1), (0, 1, 7), (0, 7, 10), (0, 10, 11), (1, 5, 9), (5, 11, 4), (11, 10, 2), (10, 7, 6), (7, 1, 8), (3, 9, 4), (3, 4, 2), (3, 2, 6), (3, 6, 8), (3, 8, 9), (4, 9, 5), (2, 4, 11), (6, 2, 10), (8, 6, 7), (9, 8, 1)]
    mm = M(); cache = {}
    def pt(p):
        l = math.sqrt(sum(q * q for q in p)); k = tuple(round(q / l, 3) for q in p)
        if k not in cache: cache[k] = r.uniform(.84, 1.12)
        return (k[0] * cache[k], k[1] * cache[k] * squash, k[2] * cache[k])
    for a, b, c in f:
        A, B, C = v[a], v[b], v[c]; h = lambda p, q: tuple((i + j) / 2 for i, j in zip(p, q)); ab, bc, ca = h(A, B), h(B, C), h(C, A)
        for t in ((A, ab, ca), (B, bc, ab), (C, ca, bc), (ab, bc, ca)): mm.tri(*[pt(p) for p in t], r.choice(cols))
    mm.save(name)
ico("rock", 1, .72, ["#94857a", "#8b7c71", "#9c8e82"]); ico("boulder", 4, 1, ["#a4886a", "#96795c", "#b0957a", "#8a6f55"])

# where plants stand
R = random.Random(11); KEEP = [(p[0], p[1], p[3] + 1.5) for p in PLACES.values()] + [(-33, 24, 4), (-57, 2, 4), (-36, -34, 4), (-13, -39, 4), (17, -7, 4), (-17, -8, 4), (36, 20, 4), (10, 14, 4), (0, 47, 5), (0, 64, 5)]
def free(x, z, extra=0, road=.05):
    if any(math.hypot(x - a, z - b) < r + extra for a, b, r in KEEP): return False
    if RAMP[0] - 1 - extra < x < RAMP[1] + extra and RAMP[2] - 6 < z < RAMP[3] + 6: return False
    return sample(ROAD, x, z) < road
def slope(x, z): return math.hypot(ground(x + 1, z) - ground(x - 1, z), ground(x, z + 1) - ground(x, z - 1)) / 2
trees = {"pine": [], "palm": [], "rock": []}; solid = []
def far(x, z, d): return all(math.hypot(x - a[0], z - a[1]) > d for a in solid)
for _ in range(4000):
    x, z = R.uniform(-80, 80), R.uniform(-80, 80); h = ground(x, z)
    if h < .5 or not free(x, z, 1.5, .01) or slope(x, z) > .7: continue
    if h < 2.6: kind, d = "palm", 6
    elif vnoise(np.array(x / 17.), np.array(z / 17.)) > .47: kind, d = "pine", 3.3
    else: continue
    if len(trees[kind]) >= (34 if kind == "palm" else 110) or not far(x, z, d): continue
    s = R.uniform(.85, 1.35); trees[kind].append([round(x, 2), round(h - .1, 2), round(z, 2), R.randrange(360), round(s, 2)]); solid.append((x, z, .32 * s, 4, h))
for _ in range(900):
    x, z = R.uniform(-84, 84), R.uniform(-84, 84); h = ground(x, z)
    if h < -1.2 or not free(x, z, 1.5, .01) or len(trees["rock"]) >= 60 or not far(x, z, 3.5): continue
    s = R.choice([.5, .7, .9, 1.4, 2.0]); trees["rock"].append([round(x, 2), round(h + s * .1, 2), round(z, 2), R.randrange(360), s]); solid.append((x, z, .9 * s, 1.2 * s, h))
grass, flowers = [], []
for _ in range(40000):
    x, z = R.uniform(-78, 78), R.uniform(-78, 78); h = ground(x, z)
    if h < 2 or slope(x, z) > .75: continue
    if not free(x, z, -4, .25): continue
    if vnoise(np.array(x / 6. + 9), np.array(z / 6.)) < .42: continue
    if len(grass) < 5200: grass.append([round(x, 2), round(h - .04, 2), round(z, 2), R.randrange(360), round(R.uniform(.8, 1.5), 2)])
    if R.random() < .05 and len(flowers) < 260: flowers.append([round(x + .3, 2), round(ground(x + .3, z) - .03, 2), round(z, 2), R.randrange(360), round(R.uniform(.9, 1.5), 2)])
J = lambda v: json.dumps(v, separators=(",", ":"))
veg = '{"roughness":0.95,"double_sided":true,"transparency":"mask","shader":"shaders/sway.wgsl","params":{"bend":%s}}'
out = ["# Made by tools/build_assets.py", "[Node3D] Foliage"]
def multi(name, mesh, inst, mat, shadow=True, rng_=0):
    out.extend([f"  [MultiMeshInstance3D] {name}", '    mesh = "custom"', f'    custom = "models/{mesh}.json"', f"    material = {mat}", f"    cast_shadow = {str(shadow).lower()}", f"    instances = {J(inst)}"])
def split(name, mesh, inst, mat, shadow, n):   # squares, so that what is out of sight is not drawn
    cells = {}
    for i in inst: cells.setdefault((int((i[0] + 100) // n), int((i[2] + 100) // n)), []).append(i)
    for k in sorted(cells): multi(f"{name}{k[0]}_{k[1]}", mesh, cells[k], mat, shadow)
split("Pines", "pine", trees["pine"], veg % "0.05", True, 50); split("Palms", "palm", trees["palm"], veg % "0.09", True, 100)
split("Rocks", "rock", trees["rock"], '{"roughness":0.9}', True, 100)
split("Grass", "grass", grass, veg % "0.35", False, 25); split("Flowers", "flowers", flowers, veg % "0.3", False, 50)
# thickets of tall reeds: whoever stands in one is not seen
THICKETS = [(-33, 24, 3.2), (-57, 2, 3), (-36, -34, 3), (-13, -39, 3), (17, -7, 3), (-17, -8, 3), (36, 20, 3), (10, 14, 2.8)]
reeds = []
for tx, tz, tr in THICKETS:
    n = 0
    while n < 95:
        a, d = R.uniform(0, math.tau), tr * math.sqrt(R.random()); x, z = tx + d * math.cos(a), tz + d * math.sin(a); n += 1
        reeds.append([round(x, 2), round(ground(x, z) - .05, 2), round(z, 2), R.randrange(360), round(R.uniform(.85, 1.25), 2)])
split("Reeds", "reeds", reeds, veg % "0.06", False, 50)
for i, (tx, tz, tr) in enumerate(THICKETS): out += [f"  [Node3D] Thicket{i}", '    script = "Thicket"', '    groups = ["cover"]', f"    position = [{tx}, {ground(tx, tz):.2f}, {tz}]", f"    radius = {tr}"]
out += ["  [StaticBody3D] Solid", '    collision_layer = ["world"]']
for i, (x, z, r, h, y) in enumerate(solid): out += [f"    [CollisionShape3D] S{i}", '      shape = "cylinder"', f"      position = [{x:.2f}, {y + h / 2 - .3:.2f}, {z:.2f}]", f"      radius = {r:.2f}", f"      height = {h:.2f}"]
open("scenes/foliage.scene", "w").write("\n".join(out) + "\n")
print({k: len(v) for k, v in trees.items()}, "grass", len(grass), "flowers", len(flowers), "solid", len(solid), "tris", len(idx) // 3)
print("heights", {n: round(ground(p[0], p[1]), 2) for n, p in PLACES.items()}, "max", H.max())
if __name__ == "__main__":
    import sys
    for a in sys.argv[1:]: x, z = map(float, a.split(",")); print(a, round(ground(x, z), 2))
