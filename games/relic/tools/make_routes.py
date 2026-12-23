"""Writes the tests that walk the island: way points become camera turns and key presses. Run: python3 tools/make_routes.py"""
import math, os
os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "tests"))
SENS = 0.0025                           # radians per pixel at the default look speed

class Walk:
    def __init__(s, x, z, yaw=0.0): s.x, s.z, s.yaw, s.out = x, z, yaw, []
    def turn(s, yaw):
        d = (yaw - s.yaw + math.pi) % math.tau - math.pi; s.yaw = yaw
        if abs(d) > 1e-4: s.out.append(f"play aim {-d / SENS:.1f},0 {max(4, int(abs(d) * 10))}")
    def to(s, *pts, keys="forward", early=.25):
        for x, z in pts:
            dx, dz = x - s.x, z - s.z; l = math.hypot(dx, dz); ux, uz = dx / l, dz / l
            s.turn(math.atan2(-dx, -dz)); s.x, s.z = x, z
            s.out.append(f"play {keys} until Player.position.x * {ux:.4f} + Player.position.z * {uz:.4f} > {x * ux + z * uz - early:.2f}")
        s.out[-1] += "; wait 10"; return s
    def drag(s, x, z):                   # keeps the key down over the turn as well
        s.out.append("play press interact; wait 3"); s.to((x, z), early=.05); s.out.append("play release interact; wait 6"); return s
    def do(s, *lines): s.out += lines; return s
def test(name, head, w): return f'test "{name}"\n' + "\n".join(head + w.out) + "\n"
START = ["until Game.State == \"Title\" max 30", "play click #play", "until Player.is_on_floor() max 120"]
def at(x, y, z): return START + [f"set Player.position = [{x}, {y}, {z}]", "play wait 20"]

def talk(w):
    return w.to((0, 51.6), (4.4, 51.8)).do("expect Player.TargetPrompt == \"Talk to Ona\"", "play interact 2", "until Game.State == \"Talk\" max 10", "play (wait 12; interact 2; wait 4) x6", "until ui(\"#choice-2\").visible max 400",
        "play click #choice-2; wait 5", "expect Game.State == \"Play\" && Game.Met")
def weights(w):                          # west court: two dots on the left plate, three on the right one
    w.to((-50.5, 19), (-50.5, 12)).do("expect Weights/PlateTwo.Weight == 2")
    w.to((-50.5, 14), (-46, 19), (-41, 19), (-41, 12)).do("expect Weights/PlateThree.Weight == 2")
    w.to((-41, 14.5), (-46, 17.6)).do("expect Player.TargetPrompt == \"Hold to drag\"").drag(-42.6, 12.6)
    w.do("expect Weights/PlateThree.Weight == 3", "until Weights.Solved max 60", "play wait 130")
    return w.to((-46, 14), (-46, 6)).do("until count(\"relics\") == 2 && Game.Relics.length > 0 max 120")
def mirrors(w):                          # north-west court
    w.to((-26, -42.4)).do("expect Player.TargetPrompt == \"Turn the mirror\"", "play (interact 2; wait 24) x2", "expect Mirrors.Bounces >= 2")
    w.to((-24.4, -46), (-24.4, -51.6)).do("play (interact 2; wait 24) x3")
    w.to((-25, -54.2), (-34.4, -54), (-34.6, -52.6)).do("play (interact 2; wait 24) x2", "until Mirrors.Solved max 120", "play wait 130")
    return w.to((-33.6, -49), (-31.2, -48.1)).do("play wait 30")
def boulder(w, *way):                    # east: both vanes, then up and push
    w.to(*way, (60, -19.4), (59.6, -19.4)).do("expect Player.TargetPrompt == \"Turn the upper vane\"", "play interact 2; wait 50")
    w.to((60, -20), (60, -33), (57, -37), (43, -37), (40.8, -33), (40.8, -4.6)).do("expect Player.TargetPrompt == \"Turn the lower vane\"", "play interact 2; wait 50")
    w.to((40.8, -33), (43, -37), (50, -37), (50, -32.6)).do("expect Player.TargetPrompt == \"Shove the boulder\"", "play interact 2", "until BoulderCourt.Solved max 900")
    return w

files = {}
files["weights"] = test("the weights court opens for the right stones", at(-42, 5.2, 20), weights(Walk(-42, 20)))
files["mirrors"] = test("the light finds the eye", at(-24, 8.2, -40), mirrors(Walk(-24, -40)))
files["boulder"] = test("the boulder breaks the wall", at(56, 4.2, 8), boulder(Walk(56, 8), (60, 6)).to((50, -36), (43, -36), (41, -33), (41, 4), (48.4, 7), (48.4, 13)).do("play wait 40", "expect Game.Relics.length == 1"))
RUN = "forward+sprint"
w = talk(Walk(0, 61)).to((0, 50), (5, 40), (0, 24), keys=RUN).to((-22, 20), (-42, 20), keys=RUN)
w = weights(w).to((-46, 14), (-35.6, 14), (-35.6, 0.5), (-46, -2)).to((-52, -14), (-46, -36), (-30, -39.4), (-24, -40), keys=RUN)
w = mirrors(w).to((-33.5, -46), (-24, -42)).to((-14, -34), (0, -30), (24, -32), (38, -41), (50, -41), keys=RUN)
w = boulder(w, (57, -37), (60, -33)).to((50, -36), (43, -36), (41, -33), (41, 4), (48.4, 7), (48.4, 13)).do("play wait 40", "expect Game.Relics.length == 3")
w = w.to((48.4, 7), (40, 8)).to((38, 17), (24, 21), (0, 24), (0, 10), (0, -6), keys=RUN).to((0, -11.6))
w.do('expect Player.TargetPrompt == "Set the relics into the door"', "play interact 2; wait 280", "expect Temple.Open").to((0, -17.6)).do('until Game.State == "Won" max 60', 'until ui("#again").visible max 200', "expect Player.Hearts > 0", 'play click #again; wait 5', 'expect Game.State == "Title"')
files["journey"] = test("the whole journey, from the title to the temple", START, w)
for n, t in files.items(): open(n + ".test", "w").write("// Made by tools/make_routes.py\n" + t)
