"""Writes a small example of every layer's data into main.scene, so that `mote check` knows the names used in the
markup. Run it while `mote do` shows a town with all windows open."""
import json, re, subprocess
def run(*a): return subprocess.run(["mote", *a], capture_output=True, text=True).stdout
def value(expr):
    out = run("do", "eval", expr).strip()
    try: return json.loads(re.sub(r'([{,]\s*)([A-Za-z_]\w*):', r'\1"\2":', out))
    except ValueError: return None
scene = open("main.scene").read()
scene = re.sub(r"\n    data = \{.*\}", "", scene)
langs = json.load(open("ui/lang/en.json"))["ui"]
for name, doc in re.findall(r"\[UILayer\] (\w+)\n(?:    .*\n)*?    document = \"(.*?)\"", scene):
    text = open(doc).read() + (open("ui/win.part").read() if "win.part" in open(doc).read() else "")
    own = set(re.findall(r'data-for="(\w+)', text)); names = set()
    for e in re.findall(r'\{\{(.*?)\}\}', text) + re.findall(r'data-if="(.*?)"', text) + re.findall(r'data-for="\w+ in (.*?)"', text):
        names |= set(re.findall(r"(?<![\w.])([A-Za-z_]\w*)(?!\w*\()", re.sub(r"'[^']*'", "", e)))
    data = {}
    if "win.part" in open(doc).read(): own -= {"h"}
    for n in sorted(names - own - {"t"}):
        v = value(f"{name}.data.{n}")
        if isinstance(v, list) or v is None: v = [x for x in [value(f"{name}.data.{n}[0]")] if x is not None] or ([] if isinstance(v, list) else "")
        data[n] = v
    data["t"] = {k: langs[k] for k in sorted(set(re.findall(r"\bt\.(\w+)", text)))}
    scene = scene.replace(f"[UILayer] {name}\n", f"[UILayer] {name}\n    data = {json.dumps(data, ensure_ascii=False)}\n")
open("main.scene", "w").write(scene)
# pictures that markup and scripts name only in part
import glob
json.dump(sorted(f for f in glob.glob("art/**/*.*", recursive=True) if f.endswith((".png", ".svg"))), open("art/pictures.json", "w"), indent=0)
