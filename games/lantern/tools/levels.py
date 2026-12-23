"""Builds levels/*.scene and tests/gaps.test from the designs below.
Run: python3 tools/levels.py. Units are tiles of 32 pixels; y grows downwards. Edit here, not in the scenes."""
import json, os, random
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.join(HERE, "..")
T = 32
LOOK = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!$&*+-/:;<>?@_~|"


class Level:
    def __init__(self, number, title, w, h, nxt):
        self.number, self.title, self.w, self.h, self.next = number, title, w, h, nxt
        self.g = [["#"] * w for _ in range(h)]
        self.nodes, self.gaps, self.names = [], [], {}
        self.start = (3, 3)

    # --- rock
    def put(self, x, y, w, h, c):
        for j in range(y, y + h):
            for i in range(x, x + w):
                if 0 <= i < self.w and 0 <= j < self.h: self.g[j][i] = c
    def carve(self, x, y, w, h): self.put(x, y, w, h, ".")
    def fill(self, x, y, w, h): self.put(x, y, w, h, "#")
    def slick(self, x, y, w, h): self.put(x, y, w, h, "%")
    def plank(self, x, y, w): self.put(x, y, w, 1, "=")
    def thorns(self, x, y, w): self.put(x, y, w, 1, "^")
    def teeth(self, x, y, w): self.put(x, y, w, 1, "v")
    def gap(self, x, floor, w, depth=4, rise=0):
        """A pit in the floor, with thorns; tests/gaps.test proves that it can be crossed."""
        self.carve(x, floor, w, depth); self.thorns(x, floor + depth - 1, w)
        self.gaps.append((x, floor, w, rise))
    def span(self, x, floor, w, rise=0): self.gaps.append((x, floor, w, rise))

    # --- things; `y` is the floor they stand on
    def add(self, scene, name, x, y, **props):
        n = self.names[name] = self.names.get(name, 0) + 1
        self.nodes.append((scene, f"{name}{n}", [round(x * T, 1), round(y * T, 1)], props))
    def lamp(self, x, y, **p): self.add("things/lamp.scene", "Lamp", x + .5, y, **p)
    def ember(self, x, y): self.add("things/ember.scene", "Ember", x + .5, y + .5)
    def moth(self, x, y): self.add("things/moth.scene", "Moth", x + .5, y + .5)
    def shade(self, x, y, bold=False): self.add("things/shade.scene", "Shade", x + .5, y, **({"bold": True} if bold else {}))
    def husk(self, x, y): self.add("things/husk.scene", "Husk", x + .5, y - .7)
    def mover(self, x, y, to, w=3, period=5.0, phase=0.0):
        self.add("things/mover.scene", "Mover", x + w / 2, y, travel=[(to[0] - x) * T, (to[1] - y) * T], period=period, phase=phase, tiles=w)
    def water(self, x, y, w, h): self.add("things/water.scene", "Water", x, y + .35, size=[w * T, int((h - .35) * T)])
    def hint(self, x0, x1, y, text): self.add("things/hint.scene", "Hint", (x0 + x1) / 2, y - 2, text=text, extents=[(x1 - x0) / 2 * T, 160])
    def door(self, x, y): self.add("things/door.scene", "Door", x + .5, y)

    # --- output
    def at(self, x, y): return self.g[min(max(y, 0), self.h - 1)][min(max(x, 0), self.w - 1)]
    def write(self):
        rnd = random.Random(self.number)
        W, H = self.w * T, self.h * T
        solid = lambda x, y: self.at(x, y) in "#%"
        legend, tiles, look = {}, {}, []
        for y in range(self.h):
            row = ""
            for x in range(self.w):
                if not solid(x, y): row += "."; continue
                m = (0 if solid(x, y - 1) else 1) | (0 if solid(x + 1, y) else 2) | (0 if solid(x, y + 1) else 4) | (0 if solid(x - 1, y) else 8)
                v = 4 if self.at(x, y) == "%" else rnd.randrange(4)
                name = f"t{m}_{v}"
                if name not in tiles: tiles[name] = {"atlas": [m, v], "occluder": True}; legend[LOOK[len(legend)]] = name
                row += next(k for k, n in legend.items() if n == name)
            look.append(row)
        decor = []
        for y in range(1, self.h):
            for x in range(1, self.w - 1):
                if solid(x, y) and self.at(x, y - 1) == "." and rnd.random() < .16:
                    f = rnd.random() < .5
                    decor.append(("fern", [x * T + 16, y * T - 18], f, .7 + rnd.random() * .5))
                if solid(x, y - 1) and self.at(x, y) == "." and self.at(x, y + 1) == "." and self.at(x, y + 2) == "." and rnd.random() < .13:
                    decor.append(("vine", [x * T + 16, y * T + 44], rnd.random() < .5, .9 + rnd.random() * .3))
        o = []
        J = json.dumps
        o.append(f"# Made by tools/levels.py; change the design there.\n[Node2D] Level\n  script = \"Level\"\n  number = {self.number}\n  title = {J(self.title)}\n  next = {J(self.next)}\n  size = [{W}, {H}]")
        o.append(f"  [CanvasModulate] Ambient\n    color = \"#2f3f70\"\n  [backdrop.scene] Backdrop")
        o.append("  [Node2D] Decor")
        for i, (t, p, f, s) in enumerate(decor):
            o.append(f"    [Sprite2D] {t.title()}{i}\n      texture = \"art/{t}.png\"\n      position = {J(p)}\n      scale = [{.5 * s:.2f}, {.5 * s:.2f}]" + ("\n      flip_h = true" if f else ""))
        for s in ("water", "door", "lamp", "hint"): pass
        o.append("  [Node2D] Things")
        for scene, name, pos, props in self.nodes:
            o.append(f"    [{scene}] {name}\n      position = {J(pos)}" + "".join(f"\n      {k} = {J(v)}" for k, v in props.items()))
        ground = ["".join(c if c in "#%=" else "." for c in r) for r in self.g]
        spikes = ["".join(c if c in "^v=" else "." for c in r) for r in self.g]
        o.append("  [TileMapLayer] Thorns\n    scale = [0.5, 0.5]\n    collision_enabled = false\n    tile_set = " + J({"texture": "art/bits.png", "tile_size": [64, 64], "tiles": {"up": {"atlas": [0, 0]}, "down": {"atlas": [1, 0]}, "plank": {"atlas": [2, 0]}}, "legend": {"^": "up", "v": "down", "=": "plank"}}))
        o.append("    rows = [\n      " + ",\n      ".join(J(r) for r in spikes) + "\n    ]")
        o.append("  [player.scene] Player\n    position = " + J([self.start[0] * T + 16, self.start[1] * T - 20]))
        o.append("  [TileMapLayer] Look\n    scale = [0.5, 0.5]\n    collision_enabled = false\n    tile_set = " + J({"texture": "art/tiles.png", "tile_size": [64, 64], "light_depth": 90, "tiles": tiles, "legend": legend}))
        o.append("    rows = [\n      " + ",\n      ".join(J(r) for r in look) + "\n    ]")
        o.append("  [TileMapLayer] Ground\n    doc = \"The design of the level, and its collision. `Look` draws it.\"\n    visible = false\n    tile_set = " + J({"tile_size": [T, T], "tiles": {"rock": {"color": "#445", "solid": True}, "slick": {"color": "#465", "solid": True}, "plank": {"color": "#a86", "solid": True, "one_way": True}}, "legend": {"#": "rock", "%": "slick", "=": "plank"}}))
        o.append("    rows = [\n      " + ",\n      ".join(J(r) for r in ground) + "\n    ]")
        o.append(f"  [DrawShape2D] Fog\n    position = [{W // 2}, {H // 2}]\n    size = [{W}, {H}]\n    z_index = 45\n    shader = {{\"shader\": \"shaders/fog.wgsl\", \"params\": {{\"tint\": \"#8fb0e0\", \"amount\": 0.16}}}}")
        o.append(f"  [Camera2D] Camera\n    zoom = [1.6, 1.6]\n    position_smoothing_enabled = true\n    position_smoothing_speed = 6\n    limits = [0, 0, {W}, {H}]")
        o.append("  [music.scene] Music\n  [ui/hud.scene] Hud")
        open(os.path.join(ROOT, f"levels/level{self.number}.scene"), "w").write("\n".join(o) + "\n")


def level1():
    L = Level(1, "Kindling", 128, 25, "levels/level2.scene")
    L.start = (4, 17); F = 17
    L.carve(2, 7, 95, 10); L.carve(98, 3, 28, 14); L.carve(97, 7, 1, 10)
    L.fill(9, 7, 7, 2); L.fill(24, 7, 5, 3); L.fill(29, 7, 6, 1); L.fill(60, 7, 5, 2); L.fill(70, 7, 8, 1)
    L.hint(2, 11, F, "{move}  walk"); L.lamp(9, F)
    L.fill(15, 16, 3, 1); L.fill(18, 15, 3, 2); L.hint(12, 21, F, "{jump}  jump"); L.ember(19, 13)
    L.gap(25, F, 2)
    L.gap(32, F, 3); L.ember(33, 13); L.hint(27, 36, F, "Hold {jump} to go higher and further")
    L.fill(39, 7, 12, 5); L.teeth(43, 12, 5); L.thorns(45, 16, 1); L.hint(38, 47, F, "Tap {jump} for a small hop")
    L.lamp(54, F)
    L.hint(57, 68, F, "Shades fear your light. Walk at them."); L.shade(67, F); L.ember(71, 14)
    L.fill(74, 16, 3, 1); L.fill(77, 15, 20, 2)
    L.fill(84, 7, 13, 4); L.hint(77, 87, 15, "The bold ones need {flare}  a flare. It costs oil.")
    L.shade(90, 15, True); L.ember(86, 13); L.ember(94, 13)
    L.lamp(99, F)
    L.hint(98, 111, F, "Moths drink light. Hold {shutter} to close the lantern.")
    L.plank(102, 15, 3); L.plank(106, 13, 3); L.plank(110, 11, 2); L.fill(113, 9, 13, 8)
    L.moth(105, 8); L.moth(110, 6); L.ember(107, 11); L.ember(116, 7)
    L.door(122, 9)
    return L


def level2():
    L = Level(2, "The Cistern", 142, 40, "levels/level3.scene")
    L.start = (3, 18)
    L.carve(2, 10, 20, 8); L.fill(8, 10, 5, 2); L.lamp(6, 18); L.moth(13, 13); L.moth(17, 12); L.ember(12, 16)
    L.carve(22, 8, 30, 18); L.water(22, 20, 30, 6); L.fill(36, 18, 3, 8)
    L.mover(23, 18, (31, 18), 3, 5.0); L.mover(40, 18, (47, 16), 3, 5.0, .5); L.fill(51, 16, 1, 10)
    L.hint(17, 24, 18, "Water puts out the flame. Mind your step."); L.ember(29, 15); L.ember(37, 15); L.moth(44, 11)
    L.carve(52, 9, 8, 7); L.lamp(54, 16)
    L.carve(60, 3, 3, 13); L.fill(58, 3, 2, 10); L.hint(55, 63, 16, "Press {jump} against a wall to leap off it"); L.ember(61, 9)
    L.carve(63, 3, 18, 4); L.shade(72, 7); L.ember(68, 5)
    L.carve(77, 3, 4, 25)
    for y in (11, 16, 21): L.ember(78, y)
    L.carve(77, 20, 24, 8); L.lamp(82, 28); L.husk(92, 28)
    L.hint(84, 93, 28, "Husks creep in the dark. Light turns them to stone.")
    L.hint(93.1, 101, 28, "Close the lantern {shutter} to lure it here. Stone is a good step.")
    L.carve(95, 15, 18, 9); L.slick(101, 24, 1, 4); L.fill(95, 15, 5, 2)
    L.lamp(104, 24); L.ember(108, 22)
    L.carve(113, 11, 18, 19); L.water(113, 26, 18, 4)
    L.mover(114, 24, (114, 17), 3, 5.0); L.mover(119.4, 17, (127, 17), 3, 5.0, .5)
    L.moth(121, 13); L.ember(118, 19); L.ember(124, 14)
    L.carve(131, 9, 9, 7); L.shade(135, 16); L.door(137, 16)
    return L


def level3():
    L = Level(3, "The Throat", 190, 27, "win.scene")
    F = 18; L.start = (4, F)
    L.carve(2, 9, 30, 9); L.lamp(7, F); L.ember(13, 15); L.fill(16, 17, 3, 1); L.fill(19, 9, 4, 2)
    L.carve(32, 8, 60, 10); L.gap(36, F, 3); L.gap(42, F, 3); L.fill(47, 16, 3, 2); L.ember(48, 13); L.thorns(55, 17, 2); L.fill(56, 8, 8, 3)
    L.shade(62, F, True); L.fill(65, 16, 2, 2); L.fill(67, 14, 5, 4); L.fill(75, 14, 5, 4); L.thorns(72, 17, 3); L.span(72, 14, 3); L.ember(73, 11)
    L.lamp(86, F)
    L.carve(92, 5, 60, 13); L.carve(94, 18, 10, 6); L.thorns(94, 23, 10)
    L.fill(97, 18, 2, 6); L.fill(101, 17, 2, 7); L.span(94, F, 3); L.span(99, F, 2, 1); L.span(103, 17, 1)
    L.ember(98, 15); L.fill(108, 5, 2, 9); L.fill(113, 12, 20, 6); L.ember(111, 12)
    L.ember(115, 10); L.thorns(119, 11, 1); L.thorns(124, 11, 2); L.gap(129, 12, 3, 3)
    L.lamp(136, F); L.gap(140, F, 3); L.ember(141, 14); L.gap(146, F, 3)
    L.carve(150, 1, 38, 17); L.fill(152, 16, 3, 2); L.fill(155, 14, 33, 4); L.ember(156, 11)
    L.hint(3, 12, F, "It has been following your light.")
    L.add("things/dark.scene", "Dark", -6, 0, wake_x=25 * T)
    L.add("things/beacon.scene", "Beacon", 170, 14)
    return L


def bits():
    """Thorns, thorns from above and planks as one tile sheet; art.py drew the parts."""
    if not os.path.exists(os.path.join(ROOT, "art/thorns.png")): return
    s = Image.new("RGBA", (192, 64)); t = Image.open(os.path.join(ROOT, "art/thorns.png")); p = Image.open(os.path.join(ROOT, "art/plank.png"))
    os.remove(os.path.join(ROOT, 'art/thorns.png')); os.remove(os.path.join(ROOT, 'art/plank.png'))
    s.paste(t, (0, 0)); s.paste(t.transpose(Image.FLIP_TOP_BOTTOM), (64, 0)); s.paste(p, (128, 0)); s.save(os.path.join(ROOT, "art/bits.png"))


def gap_tests(levels):
    """Every pit is jumped three times: early, on the edge, and four ticks too late."""
    o = ["// Made by tools/levels.py: every pit of every level, jumped 22 px early, at the edge, and 4 ticks after leaving it.\n"]
    for L in levels:
        for x, floor, w, rise in L.gaps:
            for name, play in (("early", f"right until Player.position.x > {x * T - 22}; right+jump 24"), ("edge", f"right until Player.position.x > {x * T + 2}; right+jump 24"),
                               ("late", f"right until !Player.is_on_floor(); right 4; right+jump 24")):
                far = (x + w) * T
                o.append(f'test "level {L.number}: pit at {x}, {w} wide, {name}"\nscene levels/level{L.number}.scene\ncall Level.Peace()\nset Player.position = [{x * T - 62}, {floor * T - 20}]\nplay wait 2'
                         f'\nnever Player.Dead\nplay {play}; right until Player.is_on_floor() || Player.position.x > {far + 26}\nexpect Player.position.x > {far - 12} && Player.position.y < {(floor - rise) * T - 18}\n')
    open(os.path.join(ROOT, "tests/gaps.test"), "w").write("\n".join(o))


if __name__ == "__main__":
    bits()
    levels = [level1(), level2(), level3()]
    for L in levels: L.write()
    gap_tests(levels)
    print({L.number: (L.w, L.h, len(L.nodes), len(L.gaps)) for L in levels})
