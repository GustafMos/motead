#!/usr/bin/env python3
"""compare.py <dir>: recordings of one game made on different systems must have equal fingerprints."""
import json
import pathlib
import sys

games = {}
for f in sorted(pathlib.Path(sys.argv[1]).rglob("*-*.json")):
    game, _, system = f.stem.partition("-")
    games.setdefault(game, {})[system] = json.loads(f.read_text())

bad = not games
for game, runs in games.items():
    if len(runs) < 2:
        print(f"{game}: only {', '.join(runs)}, nothing to compare")
        bad = True
        continue
    base = "linux" if "linux" in runs else next(iter(runs))
    for system, run in runs.items():
        if system == base:
            continue
        if run["inputs"] != runs[base]["inputs"]:
            print(f"{game}: {system} and {base} did not play the same input")
            bad = True
            continue
        want = runs[base]["hashes"]
        different = [t for t in sorted(want, key=int) if run["hashes"].get(t) != want[t]]
        if different:
            print(f"{game}: {system} differs from {base} from tick {different[0]} on")
            bad = True
        else:
            print(f"{game}: {system} equals {base} at {len(want)} fingerprints over {run['ticks']} ticks")
sys.exit(bad)
