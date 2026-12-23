"""Packs the free (CC0) bodies of MakeHuman into `people.bin`, which mote-kit builds its people from.

    pip download anny==0.6.2 --no-deps && unzip anny-*.whl -d anny     # brings the CC0 data as plain files
    python3 -I pack_people.py anny/anny/data people.bin

Reads only data that its authors gave away under CC0 1.0: the base mesh, shapes, skeleton and weights of MakeHuman
(mpfb2/LICENSE.md) and the face shapes of Mika Suominen. No program code of MakeHuman, MPFB or Anny is used.

Layout after inflating, little endian: u32 length of a JSON head, the head, then the arrays in the order of `arrays`.
A shape is a run of (u8 gap, i16 x, i16 y, i16 z), where a gap of 255 only moves on, in steps of the unit that the head
names. The seven bytes of all runs lie one after the other: all gaps, all low bytes of x, all high bytes of x and so on.
"""
import gzip, json, struct, sys, zlib
from pathlib import Path

import numpy as np
from PIL import Image

data, out = Path(sys.argv[1]), Path(sys.argv[2])
mh = data / "mpfb2"
SHAPES = mh / "targets"

# The body

points, uvs, groups, group = [], [], {}, None
for line in open(mh / "3dobjs/base.obj"):
    s = line.split()
    if not s:
        continue
    if s[0] == "v":
        points.append([float(x) for x in s[1:4]])
    elif s[0] == "vt":
        uvs.append([float(x) for x in s[1:3]])
    elif s[0] == "g":
        group = s[1]
    elif s[0] == "f":
        groups.setdefault(group, []).append([tuple(int(i) - 1 for i in c.split("/")[:2]) for c in s[1:]])
points = np.array(points)

kept, faces = [], []
for name, part in [("body", 0), ("helper-l-eye", 1), ("helper-r-eye", 1), ("helper-upper-teeth", 2), ("helper-lower-teeth", 2), ("helper-tongue", 3)]:
    used = sorted({i for f in groups[name] for i, _ in f})
    kept += [([i], part) for i in used]
    faces += [([i for i, _ in f] + [f[-1][0]] * (4 - len(f))) for f in groups[name]]
number = {v[0]: k for k, (v, _) in enumerate(kept)}
faces = [[number[i] for i in f] for f in faces]
solid = len(kept)

# The joints are points as well, so that every shape moves them along. Godot's names.

rig = json.load(open(mh / "rigs/standard/rig.game_engine.json"))
rig = rig.get("bones", rig)
FINGERS = {"thumb": ("Thumb", ("Metacarpal", "Proximal", "Distal"))} | {k: (n, ("Proximal", "Intermediate", "Distal")) for k, n in [("index", "Index"), ("middle", "Middle"), ("ring", "Ring"), ("pinky", "Little")]}
NAMES = {"pelvis": "Hips", "spine_01": "Spine", "spine_02": "Chest", "spine_03": "UpperChest", "neck_01": "Neck", "head": "Head"}
for side, word in (("l", "Left"), ("r", "Right")):
    for k, n in [("clavicle", "Shoulder"), ("upperarm", "UpperArm"), ("lowerarm", "LowerArm"), ("hand", "Hand"), ("thigh", "UpperLeg"), ("calf", "LowerLeg"), ("foot", "Foot"), ("ball", "Toes")]:
        NAMES[f"{k}_{side}"] = word + n
    for k, (n, ends) in FINGERS.items():
        for i, e in enumerate(ends):
            NAMES[f"{k}_0{i + 1}_{side}"] = word + n + e
order = list(NAMES)
cube = lambda name: sorted({i for f in groups[name] for i, _ in f})
bones = []
for k in order:
    parent = rig[k]["parent"]
    bones.append({"name": NAMES[k], "parent": order.index(parent) if parent in NAMES else None})
    kept.append((cube(rig[k]["head"]["cube_name"]), 9))
for k in order:
    kept.append((cube(rig[k]["tail"]["cube_name"]), 9))
kept.append((cube("joint-ground"), 9))

mix = lambda a: np.array([a[v].mean(axis=0) for v, _ in kept])
base = mix(points)

given = json.load(open(mh / "rigs/standard/weights.game_engine.json"))["weights"]
share = np.zeros((len(points), len(order)))
for k, pairs in given.items():
    if k in NAMES:
        for i, w in pairs:
            share[i, order.index(k)] += w
head = order.index("head")
joints, weights = np.zeros((solid, 4), np.uint8), np.zeros((solid, 4), np.uint8)
for k in range(solid):
    w = share[kept[k][0][0]]
    if kept[k][1] or w.sum() < 1e-6:
        w = np.eye(len(order))[head]
    top = np.argsort(-w, kind="stable")[:4]
    v = np.round(w[top] / w[top].sum() * 255).astype(int)
    v[0] += 255 - v.sum()
    joints[k], weights[k] = np.where(v > 0, top, 0), v

# How much of every point is lip, nail and so on, from MakeHuman's painted masks.

first_uv = {}
for f in groups["body"]:
    for i, t in f:
        first_uv.setdefault(i, uvs[t])
MASKS = ["lips", "eyelids", "fingernails", "inside-mouth", "ears"]
marks = np.zeros((len(MASKS), solid), np.uint8)
for m, name in enumerate(MASKS):
    im = np.asarray(Image.open(mh / f"textures/mpfb_{name}.jpg").convert("L"))
    h, w = im.shape
    for k in range(solid):
        if kept[k][1] == 0:
            u, v = first_uv[kept[k][0][0]]
            marks[m, k] = im[min(int((1 - v) * h), h - 1), min(int(u * w), w - 1)]

# The shapes

def read(path):
    text = gzip.open(path, "rt") if path.suffix == ".gz" else open(path)
    move = np.zeros_like(points)
    for line in text:
        s = line.split()
        if len(s) == 4 and not line.startswith("#"):
            move[int(s[0])] = [float(x) for x in s[1:]]
    return mix(move)

shapes = {}
macro = SHAPES / "macrodetails"
for p in sorted(macro.glob("*.target.gz")):
    shapes[p.name.split(".")[0].removeprefix("universal-")] = read(p)
for p in sorted((macro / "proportions").glob("*-averagemuscle-averageweight-*.gz")):
    shapes[p.name.split(".")[0]] = read(p)
for folder in ["head", "nose", "mouth", "chin", "cheek", "eyes", "ears", "forehead", "eyebrows", "stomach", "neck"]:
    for p in sorted((SHAPES / folder).glob("*.target.gz")):
        name = p.name.split(".")[0]
        # Uneven faces and shapes made for measuring are left out; left and right move together.
        if name.startswith(("r-", "measure-")) or name.endswith(("-in", "-out")) and "trans" in name and folder != "eyes":
            continue
        a = read(p)
        if name.startswith("l-"):
            a = a + read(p.with_name("r-" + p.name[2:]))
            name = name[2:]
        shapes[name] = a
for p in sorted((data / "faceunits01/targets/faceunits").glob("*.target")):
    shapes["face:" + p.name.split(".")[0]] = read(p)

# Writing

UNIT = 0.0025  # decimetres: a quarter of a millimetre
where, run = {}, bytearray()
for name, a in shapes.items():
    q = np.round(a / UNIT).astype(int)
    start, last = len(run), -1
    for i in np.flatnonzero(np.abs(q).max(axis=1)):
        gap = i - last - 1
        while gap >= 255:
            run += bytes([255, 0, 0, 0, 0, 0, 0])
            gap -= 255
        run += struct.pack("<Bhhh", gap, *q[i])
        last = i
    where[name] = [start // 7, (len(run) - start) // 7]

parts = [sum(p == k for _, p in kept) for k in range(4)]
arrays = [np.round(base * 1000).astype("<i2").tobytes(), np.array(faces, "<u2").tobytes(), joints.tobytes(), weights.tobytes(), marks.tobytes()]
run = np.frombuffer(bytes(run), np.uint8).reshape(-1, 7)
arrays.append(run.T.tobytes())
top = json.dumps({"parts": parts, "faces": len(faces), "bones": bones, "marks": MASKS, "unit": UNIT / 10, "moves": len(run), "shapes": where,
                  "source": "MakeHuman base mesh, shapes, skeleton and weights; face shapes by Mika Suominen. All CC0 1.0."}, separators=(",", ":")).encode()
raw = struct.pack("<I", len(top)) + top + b"".join(arrays)
out.write_bytes(zlib.compress(raw, 9))
print(len(shapes), "shapes,", solid, "points,", len(faces), "faces,", len(raw) // 1024, "KB, packed", out.stat().st_size // 1024, "KB")
