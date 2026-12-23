using System;
using System.Collections.Generic;
using System.Linq;
using Mote;

/// <summary>Charts of the ten days, drawn from the hourly record of the town.</summary>
public partial class LedgerWin : Win
{
    string _of = "People"; int _seen = -1;
    public override string FirstFocus => "of-" + _of;
    Rect2 Plot => new(new Vector2(3.4f * U, Bar + 3.6f * U), new Vector2(Wd - 5f * U, 9.4f * U));
    int Value(Sample s) => _of switch { "People" => s.People, "Mood" => s.Mood, "Food" => s.Food, _ => s.Coin };
    float Top => _of switch { "People" => Town.Goal * 1.1f, "Mood" => 100, _ => Math.Max(100, T.History.Max(Value) * 1.15f) };
    Vector2 At(int i) { var p = Plot; return p.Position + new Vector2(p.Size.X * i / Town.Hours, p.Size.Y * (1 - Math.Min(1, Value(T.History[i]) / Top))); }

    public override void Refresh()
    {
        _seen = T.Hour; foreach (var s in new[] { "People", "Mood", "Food", "Coin" }) SetData("on" + s, _of == s);
        var p = Plot; SetData("px", N(p.Position.X)); SetData("py", N(p.Position.Y - Bar)); SetData("pw", N(p.Size.X)); SetData("ph", N(p.Size.Y));
        SetData("top", ((int)Top).ToString()); SetData("half", ((int)(Top / 2)).ToString()); SetData("last", Value(T.History[^1])); SetData("days", Enumerable.Range(1, 10).Select(d => (Variant)d).ToList());
        double most = 30; for (int g = 0; g < 6; g++) most = Math.Max(most, Math.Max(T.In[g] + T.InBefore[g], T.Out[g] + T.OutBefore[g]));
        var flow = new List<Variant>();
        foreach (var g in Enum.GetValues<Good>()) { double i = T.In[(int)g] + T.InBefore[(int)g], o = T.Out[(int)g] + T.OutBefore[(int)g]; flow.Add(Map(("n", Lang.Of(g)), ("g", g.ToString().ToLowerInvariant()), ("in", Px((float)(i / most * 100))), ("out", Px((float)(o / most * 100))), ("i", i < 1 ? "–" : "+" + (int)i), ("o", o < 1 ? "–" : "−" + (int)o))); }
        SetData("flow", flow);
        var bins = new int[10]; foreach (var q in T.People) bins[Math.Clamp((int)(q.Mood / 10), 0, 9)]++; int max = Math.Max(1, bins.Max());
        SetData("bins", bins.Select((n, i) => Map(("h", Px(n * 100f / max)), ("n", n), ("i", i), ("c", Tone(i * 10 + 5)))).ToList());
        double eat = T.Need * 24 * T.Ration / 2; SetData("lasts", eat < 1 ? Lang.T("lasts.none") : Lang.T("lasts", Lang.Num(T.FoodStock / eat, "0.0")));
        Draw();
    }
    void Draw()
    {
        if (!IsInstanceValid(Ink)) return; var p = Plot; var c = new Color(_of switch { "People" => "#b5482f", "Mood" => "#3b8a90", "Food" => "#b07a1e", _ => "#6d5a8c" }); var faint = new Color(G.Theme == "paper" ? "#3a2a1e40" : "#f3e6c840");
        for (int i = 0; i < 3; i++) Stroke(i, new[] { p.Position + new Vector2(0, p.Size.Y * i / 2), p.Position + new Vector2(p.Size.X, p.Size.Y * i / 2) }, faint, i == 2 ? 2 : 1);
        float gy = p.Position.Y + p.Size.Y * (1 - Town.Goal / Top); int n = 3;
        for (int i = 0; i < 24; i++) { var l = Stroke(n++, new[] { new Vector2(p.Position.X + p.Size.X * i / 24, gy), new Vector2(p.Position.X + p.Size.X * (i + .55f) / 24, gy) }, new Color("#c08a2e"), 2); l.Visible = _of == "People"; }
        var pts = new List<Vector2>(); for (int i = 0; i < T.History.Count; i++) if (i % 2 == 0 || i == T.History.Count - 1) pts.Add(At(i));
        if (pts.Count < 2) pts.Add(pts[0] + new Vector2(1, 0));
        var f = Ink.GetNodeOrNull<Polygon2D>("Fill"); if (f == null) { f = new Polygon2D { Name = "Fill" }; Ink.AddChild(f); Ink.MoveChild(f, 0); }
        var poly = new List<Vector2>(pts) { new(pts[^1].X, p.Position.Y + p.Size.Y), new(pts[0].X, p.Position.Y + p.Size.Y) }; f.Polygon = poly; f.Color = new Color(c, .2f);
        Stroke(n++, pts.ToArray(), c, .17f * U); var e = pts[^1]; Stroke(n++, new[] { e, e + new Vector2(.1f, 0) }, c, .6f * U);
    }
    public override void Every() { base.Every(); if (Open && !Folded && Fade == 0 && T.Hour != _seen) Refresh(); }
    protected override void Act(string id) { if (Pick(id, "of-") is { Length: > 0 } s) { _of = s; Audio.PlayOnce(Snd.Tick, bus: "UI"); Refresh(); } }
    public override Tip? TipFor(string id, bool keys)
    {
        if (id != "plot" || T.History.Count == 0) return null;
        int i = keys ? T.History.Count - 1 : Math.Clamp((int)((G.Mouse.X - X - Plot.Position.X) / Plot.Size.X * Town.Hours), 0, T.History.Count - 1); var s = T.History[i];
        return new Tip { At = new Vector2(X, Y) + At(i), Title = Lang.When(i + 6), Lines = { Line(Lang.T("people"), s.People.ToString()), Line(Lang.T("mood"), s.Mood.ToString(), Tone(s.Mood)), Line(Lang.T("food"), s.Food.ToString()), Line(Lang.T("coin"), s.Coin.ToString()) } };
    }
}
