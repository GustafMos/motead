using System;
using System.Collections.Generic;
using System.Linq;
using Mote;

/// <summary>Seeds go from the hand into pots, care comes from the ring, harvests pay for the tree.</summary>
public partial class Desk : UILayer
{
    record Seed(string Name, string Color, string[] Wants, string Line);
    record Knot(string Name, int X, int Y, int From, int Cost, int Seed);

    static readonly Seed[] Seeds =
    {
        new("Poppy", "#e2553d", new[] { "sun", "water", "sun" }, "Opens for a day and is worth the wait."),
        new("Foxglove", "#d584b4", new[] { "water", "feed", "sun" }, "Bells for bees, not for tea."),
        new("Fern", "#86b872", new[] { "water", "water", "feed" }, "Older than flowers, and says so."),
        new("Thistle", "#9a8ae0", new[] { "sun", "sun", "feed" }, "Asks for little and gives it back."),
        new("Moonwort", "#ddd3a0", new[] { "feed", "water", "water" }, "Its seed cases shine after dark."),
    };
    static readonly Knot[] Knots =
    {
        new("Common garden", 168, 548, -1, 0, -1), new("Red petals", 84, 430, 0, 1, 0), new("Long shade", 296, 446, 0, 1, 2),
        new("Purple bells", 186, 322, 1, 1, 1), new("Damp stones", 432, 384, 2, 2, 4), new("Sharp leaves", 68, 246, 1, 1, 3),
        new("Night opening", 322, 262, 2, 2, 4), new("Tall spires", 186, 152, 3, 2, 1), new("Old roots", 486, 246, 4, 2, 2),
        new("The white garden", 388, 116, 6, 3, -1),
    };
    static readonly (string Id, string Name)[] Tools = { ("water", "Water"), ("sun", "Light"), ("feed", "Feed"), ("harvest", "Harvest"), ("lift", "Lift out") };

    public int Points = 1;
    List<int> _hand = new() { 0, 1, 2, 3, 4 };
    int[] _pots = { -1, -1, -1 }, _grown = new int[3];
    List<int> _known = new() { 0 };
    /// <summary>The pot that the ring is open around.</summary>
    int _ring = -1;
    string _title = "", _line = "", _small = "";

    public override void _Ready()
    {
        Note("Keeper's note", "Put a seed into a pot, then ask the pot what it needs.", "Drag a card, or choose it");
        Refresh();
    }

    public override void _Process(double delta)
    {
        if (_ring >= 0 && Input.IsActionJustPressed("ui_cancel")) CloseRing();
    }

    bool Knows(int knot) => _known.Contains(knot);

    public void OnClicked(string id)
    {
        if (id == "away") CloseRing();
        else if (Number(id, "knot-") is >= 0 and var k) Learn(k);
        else if (Number(id, "pot-") is >= 0 and var p) { if (_ring >= 0) CloseRing(); else OpenRing(p); }
        else if (Number(id, "seed-") is >= 0 and var s) Plant(s, Array.IndexOf(_pots, -1));
        else if (id.StartsWith("tool-")) Use(id[5..]);
    }

    /// <summary>The right button opens the ring on a pot.</summary>
    public void OnPressed(string id, Dictionary<string, Variant> e)
    {
        if (e["button"].AsString() == "right" && Number(id, "pot-") is >= 0 and var p) OpenRing(p);
    }

    public void OnDropped(string id, string target, Dictionary<string, Variant> e)
    {
        if (Number(id, "seed-") is >= 0 and var s && Number(target, "pot-") is >= 0 and var p) Plant(s, p);
    }

    public void OnFocusChanged(string id)
    {
        if (Number(id, "knot-") is >= 0 and var k) About(k);
    }

    void Plant(int seed, int pot)
    {
        if (pot < 0) { Note("No room", "All pots are taken. Lift something out, or wait for a harvest.", ""); Refresh(); return; }
        if (_pots[pot] >= 0) return;
        (_pots[pot], _grown[pot]) = (seed, 0);
        _hand.Remove(seed);
        Audio.PlayOnce("ui_click");
        Tell(pot);
        if (_hand.Count > 0 && Focused.StartsWith("seed-")) GrabFocus("#seed-" + _hand[0]);
        Refresh();
    }

    void OpenRing(int pot)
    {
        if (_pots[pot] < 0) { Note("An empty pot", "Good soil, nothing in it.", "Drag a card here"); Refresh(); return; }
        _ring = pot;
        Tell(pot);
        Refresh();
        GrabFocus("#tool-water");
    }

    void CloseRing()
    {
        int pot = _ring;
        _ring = -1;
        Refresh();
        if (pot >= 0) GrabFocus("#pot-" + pot);
    }

    void Use(string tool)
    {
        int pot = _ring, seed = _pots[pot];
        var s = Seeds[seed];
        bool ripe = _grown[pot] == 3;
        if (tool == "lift" || tool == "harvest" && ripe)
        {
            _pots[pot] = -1;
            _hand.Add(seed);
            int gain = tool == "lift" ? 0 : Yield(seed);
            Points += gain;
            if (gain > 0) { Note("Harvest", $"{s.Name} brings {gain} {(gain == 1 ? "seed" : "seeds")}.", "Spend them in the tree"); Audio.PlayOnce("coin"); }
            else Note(s.Name, "Back in the hand, none the worse.", "");
        }
        else if (tool == "harvest") Note(s.Name, "Too early. There is nothing to take yet.", Needs(pot));
        else if (ripe) Note(s.Name, "It is in bloom and wants nothing.", "Ready to harvest");
        else if (s.Wants[_grown[pot]] == tool) { _grown[pot]++; Tell(pot); Audio.PlayOnce("ui_click"); }
        else { Note(s.Name, "That is not what it asked for.", Needs(pot)); Audio.PlayOnce("ui_back"); }
        CloseRing();
    }

    void Learn(int k)
    {
        if (Reached(k) && Points >= Knots[k].Cost)
        {
            Points -= Knots[k].Cost;
            _known.Add(k);
            Audio.PlayOnce("power_up");
        }
        About(k);
    }

    bool Reached(int k) => !Knows(k) && Knows(Knots[k].From);
    int Yield(int seed) => 1 + _known.Count(k => Knots[k].Seed == seed);
    string Needs(int pot) => _grown[pot] == 3 ? "Ready to harvest" : "Asks for " + Tools.First(t => t.Id == Seeds[_pots[pot]].Wants[_grown[pot]]).Name.ToLowerInvariant();
    void Tell(int pot) => Note(Seeds[_pots[pot]].Name, Seeds[_pots[pot]].Line, Needs(pot));
    void Note(string title, string line, string small) => (_title, _line, _small) = (title, line, small);

    void About(int k)
    {
        var n = Knots[k];
        string gives = n.Seed >= 0 ? $"Every {Seeds[n.Seed].Name.ToLowerInvariant()} brings one seed more." : k == 0 ? "Where everybody begins." : "What all this was for.";
        Note(n.Name, gives, Knows(k) ? "Known" : !Reached(k) ? "The branch does not reach it yet" : Points < n.Cost ? $"Costs {n.Cost}, you have {Points}" : $"Costs {n.Cost}");
        Refresh();
    }

    static int Number(string id, string prefix) => id.StartsWith(prefix) ? int.Parse(id[prefix.Length..]) : -1;
    static Variant Map(params (string, Variant)[] items) => items.ToDictionary(i => i.Item1, i => i.Item2);

    void Refresh()
    {
        SetData("points", Points);
        SetData("note", Map(("title", _title), ("line", _line), ("small", _small)));
        SetData("knots", Knots.Select((n, i) => Map(("x", n.X), ("y", n.Y), ("name", n.Name), ("cost", n.Cost), ("color", n.Seed >= 0 ? Seeds[n.Seed].Color : "#f3ead2"), ("r", n.Seed >= 0 ? 27 : 38), ("up", "#knot-" + Math.Max(0, Array.FindIndex(Knots, c => c.From == i))), ("down", "#knot-" + Math.Max(0, n.From)),
            ("state", Knows(i) ? "known" : Reached(i) ? Points >= n.Cost ? "open" : "near" : "far"))).ToArray());
        SetData("stems", Knots.Skip(1).Select((n, i) =>
        {
            var a = Knots[n.From];
            return Map(("x1", a.X), ("y1", a.Y), ("x2", n.X), ("y2", n.Y), ("w", Math.Max(2, 9 - (548 - n.Y) / 60)), ("side", i % 2 * 2 - 1), ("state", Knows(i + 1) ? "known" : Reached(i + 1) ? "near" : "far"));
        }).ToArray());
        SetData("pots", _pots.Select((s, i) => Map(("seed", s), ("grown", _grown[i]), ("color", s < 0 ? "" : Seeds[s].Color), ("ripe", s >= 0 && _grown[i] == 3))).ToArray());
        SetData("cards", _hand.Select((s, i) => Map(("seed", s), ("name", Seeds[s].Name), ("color", Seeds[s].Color), ("wants", Seeds[s].Wants.Select(w => (Variant)w).ToArray()), ("at", i - (_hand.Count - 1) / 2f))).ToArray());
        SetData("ring", _ring);
        SetData("tools", Tools.Select(t => Map(("id", t.Id), ("name", t.Name), ("wanted", _ring >= 0 && (_grown[_ring] == 3 ? "harvest" : Seeds[_pots[_ring]].Wants[_grown[_ring]]) == t.Id))).ToArray());
    }
}
