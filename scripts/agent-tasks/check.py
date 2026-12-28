#!/usr/bin/env python3
"""Say whether a task is done in a folder that setup.py made: exit code 0 and `pass`, or `fail` and why.

    check.py <task> <folder>"""
import pathlib, shutil, subprocess, sys, tempfile

task, out = sys.argv[1], pathlib.Path(sys.argv[2])
work = pathlib.Path(tempfile.mkdtemp())
source = next((out / "games").iterdir())
game = work / source.name
shutil.copytree(source, game, ignore=shutil.ignore_patterns("tests", ".mote", "bin", "obj"))
(game / "tests").mkdir()


def test(text):
    (game / "tests" / "check.test").write_text(text)
    run = subprocess.run(["mote", "test"], cwd=game, capture_output=True, text=True, timeout=600)
    return run.returncode == 0, (run.stdout + run.stderr)[-1500:]


def done(ok, why=""):
    shutil.rmtree(work, ignore_errors=True)
    print("pass" if ok else "fail\n" + why)
    sys.exit(0 if ok else 1)


if task == "ledge":
    # From the first ledge onto the second, with any of several ways to press the keys.
    log = ""
    for walk in (0, 8, 16, 24, 32):
        for hold in (25, 45):
            ok, log = test(f"""test "reaches"
set Player.position = [500, 500]
play wait 30
play {f'right {walk}; ' if walk else ''}right+jump {hold}; right 20
until Player.is_on_floor() max 120
expect Player.position.y < Ledge2.position.y - 30 && Player.position.x > Ledge2.position.x - 140
""")
            if ok:
                done(True)
    done(False, log)
elif task == "twice":
    done(*test("""test "each coin counts once"
set Player.position = [1060, 600]
play right 40
play wait 30
expect count("coins") == 2
expect ui("#score").text == "1 / 3"
set Player.position = [420, 490]
play right 30
play wait 30
expect count("coins") == 1
expect ui("#score").text == "2 / 3"
"""))
elif task == "double":
    start = """scene levels/level1.scene
call Level.Peace()
play wait 40
track y = Player.position.y
"""
    done(*test(f"""test "once more in the air"
{start}play jump 20; wait 3; jump 24; wait 80
expect y.start - y.min > 140

test "not twice"
{start}play jump 20; wait 3; jump 24; wait 3; jump 24; wait 90
expect y.start - y.min < 230

test "again after landing"
{start}play jump 20; wait 3; jump 24; wait 100
track z = Player.position.y
play jump 20; wait 3; jump 24; wait 80
expect z.start - z.min > 140
"""))
elif task == "falls":
    done(*test("""test "falls are counted over deaths"
play wait 5
play click #new; wait 1
until scene == "levels/level1.scene" max 120
play wait 30
call Level.Die("x")
play wait 300
until scene == "levels/level1.scene" && !Player.Dead max 600
expect ui("#falls").text == "1"
play wait 30
call Level.Die("x")
play wait 300
until scene == "levels/level1.scene" && !Player.Dead max 600
expect ui("#falls").text == "2"
"""))
elif task == "whistle":
    start = """until Game.State == "Title" max 30
play click #play
set Player.position = [-14, 5.5, 20]
set Guardians/West.rotation_degrees = [0, 90, 0]
"""
    done(*test(f"""test "a near statue comes to look"
{start}set Guardians/West.position = [-24, 5.4, 20]
play wait 3
expect Guardians/West.State == "Patrol"
play key:F 2
until Guardians/West.State == "Curious" max 60
expect distance(Guardians/West._goal, [-14, 5.5, 20]) < 3

test "a far one does not hear it"
{start}set Guardians/West.position = [-40, 5.4, 20]
play wait 3
play key:F 2; wait 20
expect Guardians/West.State == "Patrol"
"""))
elif task == "keep":
    # Collect one coin, close the game, open it again.
    shutil.rmtree(game / "tests")
    def do(*args):
        return subprocess.run(["mote", "do", *args], cwd=game, capture_output=True, text=True, timeout=600).stdout
    do("set", "Player.position=[1060,600]")
    do("step", "right 40; wait 60")
    before = do("eval", 'count("coins")', 'ui("#score").text')
    subprocess.run(["mote", "stop"], cwd=game, capture_output=True)
    do("step", "wait 30")
    after = do("eval", 'count("coins")', 'ui("#score").text')
    subprocess.run(["mote", "stop"], cwd=game, capture_output=True)
    done("= 2" in before and "1 / 3" in before and "= 2" in after and "1 / 3" in after, before + after)
