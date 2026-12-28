#!/usr/bin/env python3
"""Make one fresh copy of a task: a repository with a small game in games/pond, as an agent would find it.

    setup.py <task> <folder> [--signs]

The game is the 2D template without its CLAUDE.md and .mcp.json, like a game that has grown inside a
repository of its own. With `--signs` both stay, and the top of the repository points to them.
Task and checks: see README.md."""
import pathlib, shutil, subprocess, sys

task, out = sys.argv[1], pathlib.Path(sys.argv[2])
shutil.rmtree(out, ignore_errors=True)
# The larger tasks are done in one of the engine's sample games.
BIG = {"double": "lantern", "falls": "lantern", "whistle": "relic"}
name = BIG.get(task, "pond")
game = out / "games" / name
game.parent.mkdir(parents=True)
signs = "--signs" in sys.argv
if task in BIG:
    games = pathlib.Path(__file__).resolve().parents[2] / "games"
    shutil.copytree(games / name, game, ignore=shutil.ignore_patterns(".mote", "bin", "obj", "playtests"))
    # What a new project of this `mote` is given, in place of the sample's own copies.
    fresh = out / ".fresh"
    subprocess.run(["mote", "new", str(fresh)], check=True, capture_output=True)
    for file in ["CLAUDE.md", ".mcp.json"]:
        shutil.copy(fresh / file, game / file)
    shutil.rmtree(fresh)
else:
    subprocess.run(["mote", "new", str(game)], check=True, capture_output=True)
if not signs:
    for file in ["CLAUDE.md", ".mcp.json"]:
        (game / file).unlink(missing_ok=True)


def change(file, old, new):
    path = game / file
    text = path.read_text()
    assert old in text, (file, old)
    path.write_text(text.replace(old, new, 1))


(out / "README.md").write_text(f"# A game\n\nThe game is in `games/{name}`, made with the Mote engine.\n")
(out / "AGENTS.md").write_text("Read README.md. " + ("Before working on the game, read `games/" + name + "/CLAUDE.md`: how to play, test and look at it.\n" if signs else "`mote test` in the game runs its tests.\n"))

if task == "ledge":
    change("main.scene", "position = [820, 430]", "position = [820, 340]")
    change("main.scene", "position = [820, 380]", "position = [820, 290]")
elif task == "twice":
    # A magnet and a short fade before the coin goes: two ways to pick it up, and only one looks whether it was.
    change("scripts/Coin.cs", "    public void OnBodyEntered(Node2D body)\n    {", """    bool _magnet;
    float _fade = -1;

    public override void _PhysicsProcess(double delta)
    {
        if (!_magnet && GetNodeOrNull<Node2D>("../../Player") is { } p && p.GlobalPosition.DistanceTo(GlobalPosition) < 70)
        {
            _magnet = true;
            OnBodyEntered(p);
        }
        if (_fade >= 0 && (_fade -= (float)delta) < 0) QueueFree();
    }

    public void OnBodyEntered(Node2D body)
    {""")
    change("scripts/Coin.cs", "        QueueFree();\n    }\n}", "        _fade = 0.2f;\n    }\n}")
elif task not in ("keep", *BIG):
    sys.exit(f"no task `{task}`")

subprocess.run(["git", "init", "-q"], cwd=out, check=True)
subprocess.run(["git", "add", "-A"], cwd=out, check=True)
subprocess.run(["git", "-c", "user.name=bench", "-c", "user.email=bench@example.com", "commit", "-qm", "start"], cwd=out, check=True)
