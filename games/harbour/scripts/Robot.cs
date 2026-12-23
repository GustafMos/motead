using System.Linq;
using Mote;

/// <summary>A scripted player for the tests. It presses the same buttons as a person does, one step every few ticks.
/// It counts its own time, so that it goes on in the same way after a saved game is loaded.</summary>
public partial class Robot : Node
{
    /// <summary>`win` builds, repairs and hires; `starve` locks the stores.</summary>
    [Export] public string Plan = "win";
    [Export] public int EndOfDay = 0;                      // 0: play to the end
    int _t, _repair = -1, _step; Kind _want; public int Pressed;
    Game G => GetParent<Game>();
    Town T => G.Town;
    bool Press(Ui0 ui, string id) { Pressed++; return ui.Click("#" + id); }

    public override void _Process(double delta)
    {
        if (G.Mode != "play" || ++_t % 4 != 0) return;
        if (T.Event is { } e) { if (!G.Window("Event").Open) return; for (int i = 0; i < e.Options; i++) if (T.CanChoose(i)) { Press(G.Window("Event"), "choose-" + i); return; } return; }
        if (G.Speed != 4) { Press(G.Hud, "speed-4"); return; }
        if (Plan == "starve")
        {
            if (T.Ration == 0) return;
            if (!G.Window("Stores").Open) Press(G.Hud, "dock-Stores"); else Press(G.Window("Stores"), "ration-0"); return;
        }
        // a building site: hand of plans, card, a free place
        if (G.Carry == "build") { G.ByMouse = false; if (Spot(_want) is { } p) { G.Ghost = p; G.Place(); } else G.Drop(); return; }
        if (G.Hand.Open) { Press(G.Hand, "plan-" + (int)_want); return; }
        if (_repair >= 0 && T.At(_repair) is { } b)
        {
            if (_step == 0) { if (G.Selected != b.Id) Press(G.MapUi, "b-" + b.Id); _step = 1; }
            else if (_step == 1) { if (b.Kind == Kind.Sawmill && b.Target < 24 || b.Kind == Kind.Bakery && b.Target < 16) { Press(G.MapUi, "do-more"); return; } if (b.Condition < 55) Press(G.MapUi, "do-repair"); _step = 2; }
            else { Press(G.MapUi, "hub"); _repair = -1; _step = 0; }
            return;
        }
        var worst = T.Buildings.FirstOrDefault(x => x.Done && (x.Condition < 50 && T.Stock[3] >= 12 || x.Kind == Kind.Sawmill && x.Target < 24 || x.Kind == Kind.Bakery && x.Target < 16)); if (worst != null) { _repair = worst.Id; _step = 0; return; }
        int Count(Kind k) => T.Buildings.Count(x => x.Kind == k);
        if (T.Beds - T.People.Count < 40 && !T.Buildings.Any(x => !x.Done && x.Kind == Kind.House)) _want = Kind.House;
        else if (T.People.Count > 290 && Count(Kind.Fishery) < 2) _want = Kind.Fishery; else if (T.People.Count > 290 && Count(Kind.Farm) < 2) _want = Kind.Farm; else if (T.People.Count > 290 && Count(Kind.Bakery) < 2) _want = Kind.Bakery; else return;
        if (T.CanBuild(_want)) Press(G.Hud, "dock-build");
    }
    Vector2? Spot(Kind k) { for (int r = 0; r < 14; r++) for (int i = 0; i < 24; i++) { var p = new Vector2(1000, 640) + Vector2.FromAngle(i * Mathf.Tau / 24) * (r * 70); if (G.Forbids(k, p) == "") return p; } return null; }
}
