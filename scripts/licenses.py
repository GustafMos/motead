#!/usr/bin/env python3
"""licenses.py [--check]: writes crates/mote-player/licenses.txt, the notices that go into every
release: which packages the player is made of, on all systems, and their licences. --check only
compares the packages with the file."""
import json
import pathlib
import re
import subprocess
import sys

ENGINE = pathlib.Path(__file__).resolve().parent.parent
OUT = ENGINE / "crates/mote-player/licenses.txt"
TARGETS = [
    ("window", "x86_64-unknown-linux-gnu"), ("window", "x86_64-pc-windows-gnu"), ("window", "x86_64-pc-windows-msvc"),
    ("window", "aarch64-apple-darwin"), ("window", "x86_64-apple-darwin"), ("", "wasm32-unknown-unknown"),
]
RULE = "=" * 80 + "\n"
# For packages that name this licence and forgot its text.
MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
associated documentation files (the "Software"), to deal in the Software without restriction, including
without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the
following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial
portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT
LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO
EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER
IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR
THE USE OR OTHER DEALINGS IN THE SOFTWARE.
"""


def cargo(*args):
    return subprocess.run(["cargo", *args], cwd=ENGINE, check=True, capture_output=True, text=True).stdout


def packages():
    """What is compiled into a player: name, version."""
    found = set()
    for features, target in TARGETS:
        tree = cargo("tree", "--locked", "-p", "mote-player", "--no-default-features", "--features", features, "-e", "normal,no-proc-macro", "--target", target, "--prefix", "none", "-f", "{p}")
        for line in tree.splitlines():
            m = re.match(r"(\S+) v(\S+)", line)
            if m and "(/" not in line and ":\\" not in line:
                found.add(m.groups())
    return found


def texts(folder, licence):
    """The licence that we choose where there are several, and what must go with it."""
    names = re.compile(r"(licen[cs]e|copying|notice|unlicense|copyright)", re.I)
    files = sorted(f for f in folder.iterdir() if f.is_file() and names.match(f.name) and f.suffix not in (".rs", ".toml", ".json"))
    choice = re.split(r" OR |/", licence)
    if "MIT" in [c.strip("() ") for c in choice]:
        mit = [f for f in files if "MIT" in f.name.upper()]
        one = [f for f in files if re.fullmatch(r"(licen[cs]e|copying)(\.(md|txt))?", f.name, re.I)]
        files = (mit or one or files) + [f for f in files if f.name.upper().startswith("NOTICE")]
    out = []
    for f in files:
        t = f.read_text("utf-8", "replace").replace("\r\n", "\n").strip() + "\n"
        out.append("\n".join(l.rstrip() for l in t.split("\n")))
    return out


def write(found):
    meta = json.loads(cargo("metadata", "--locked", "--format-version", "1"))
    by = {(p["name"], p["version"]): p for p in meta["packages"]}
    groups, bare = {}, []
    for key in sorted(found):
        p = by[key]
        licence = p["license"] or "see its text"
        row = f"{key[0]} {key[1]} ({licence})\n  https://crates.io/crates/{key[0]}/{key[1]}\n"
        t = texts(pathlib.Path(p["manifest_path"]).parent, licence)
        if t:
            groups.setdefault("\n".join(t), []).append(row)
        else:
            bare.append(row + "".join(f"  by {a}\n" for a in p["authors"][:4]))
    fonts = [("Inter, a typeface", "Inter-LICENSE.txt"), ("JetBrains Mono, a typeface", "JetBrainsMono-LICENSE.txt"), ("Symbols of Mote, a typeface", "MoteSymbols-LICENSE.txt")]
    out = "This game is made with Mote and contains the software below. Thank you to everyone who wrote it.\n"
    out += "The source of each Rust package, those under MPL-2.0 included, is at the address under its name.\n"
    for name, f in fonts:
        out += RULE + name + "\n\n" + (ENGINE / "crates/mote-text/fonts" / f).read_text("utf-8").strip() + "\n"
    out += RULE + "RSMPS, whose film stocks and lens the camera follows (MIT)\n  https://github.com/GustafMos/rsmps\n\nCopyright (c) 2026 RSMPS contributors\n\n" + MIT
    if bare:
        out += RULE + "".join(bare) + "\nThese packages came without the text of their licence. MPL-2.0: https://mozilla.org/MPL/2.0/. Apache-2.0:\nsee below at other packages, or https://www.apache.org/licenses/LICENSE-2.0. MIT:\n\n" + MIT
    for t, rows in sorted(groups.items(), key=lambda g: g[1]):
        out += RULE + "".join(rows) + "\n" + t
    out += RULE + "The Rust standard library (MIT OR Apache-2.0)\n  https://github.com/rust-lang/rust\n"
    OUT.write_text(out, "utf-8", newline="\n")
    print(f"{OUT.relative_to(ENGINE)}: {len(found)} packages, {len(out) // 1024} KB, without a text: {', '.join(b.split(' (')[0] for b in bare)}")


found = packages()
if "--check" in sys.argv:
    have = set(re.findall(r"^  https://crates\.io/crates/(\S+)/(\S+)$", OUT.read_text("utf-8"), re.M))
    if have != found:
        sys.exit(f"licenses.txt is not up to date, run python3 scripts/licenses.py: missing {sorted(found - have)}, too many {sorted(have - found)}")
    print(f"licenses.txt has all {len(found)} packages")
else:
    write(found)
