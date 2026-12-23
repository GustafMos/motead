using System;
using System.Collections.Generic;
using System.Linq;
using Mote;

/// <summary>Relations as a web: one person in the middle, ties around, their ties outside, joined by curves.</summary>
public partial class WebWin : Win
{
    class Knot { public int Id, From, Ring; public Vector2 At, To; public Bond Kind; public float Value; }
    public int Center = -1; int _seen = -1, _move;
    List<Knot> _knots = new();
    public override string FirstFocus => "knot-" + Center;

    public void Around(int id) { Center = id; Plan(); Show2(); }
    public override void Refresh() { _seen = T.Hour; if (T.Who(Center) == null) Center = T.People.Count == 0 ? -1 : T.People.OrderByDescending(p => p.Ties.Count).ThenBy(p => p.Id).First().Id; Plan(); }

    void Plan()
    {
        var old = _knots; _knots = new(); if (T.Who(Center) is not { } c) return;
        Vector2 mid = new(Wd / 2, (Ht - Bar) * .45f); float rx = Wd * .3f, ry = (Ht - Bar) * .26f;
        Knot Put(int id, Vector2 to, int ring) { var k = new Knot { Id = id, Ring = ring, To = to, At = old.FirstOrDefault(o => o.Id == id)?.At ?? mid }; _knots.Add(k); return k; }
        Put(c.Id, mid, 0);
        var ties = c.Ties.Where(t => T.Who(t.Other) != null).Take(9).ToList();
        for (int i = 0; i < ties.Count; i++)
        {
            float a = -Mathf.Pi / 2 + (i + .5f * (ties.Count % 2)) * Mathf.Tau / ties.Count + .2f; var d = Vector2.FromAngle(a);
            var k = Put(ties[i].Other, mid + new Vector2(d.X * rx, d.Y * ry), 1); k.From = c.Id; k.Kind = ties[i].Kind; k.Value = ties[i].Value;
        }
        for (int i = 0; i < ties.Count; i++)
        {
            float a = -Mathf.Pi / 2 + (i + .5f * (ties.Count % 2)) * Mathf.Tau / ties.Count + .2f; int n = 0;
            foreach (var t in T.Who(ties[i].Other)!.Ties)
            {
                if (T.Who(t.Other) == null || n == 2) continue;
                var there = _knots.FirstOrDefault(k => k.Id == t.Other); if (there != null) continue;
                var d = Vector2.FromAngle(a + (n == 0 ? -.17f : .19f)); var o = Put(t.Other, mid + new Vector2(d.X * rx * 1.52f, d.Y * ry * 1.52f), 2); o.From = ties[i].Other; o.Kind = t.Kind; o.Value = t.Value; n++;
            }
        }
        _move = G.Calm ? 1 : 40; SetData("legend", Lang.T("web.of", c.Name)); Draw();
    }

    float Radius(int ring) => (ring == 0 ? 2.5f : ring == 1 ? 1.75f : 1.15f) * U;
    public static Color Hue(Bond k) => k switch { Bond.Rival => new Color("#c2452f"), Bond.Friend => new Color("#3b8a90"), _ => new Color("#c08a2e") };
    void Draw()
    {
        var list = new List<Variant>();
        foreach (var k in _knots)
        {
            if (T.Who(k.Id) is not { } p) continue; float r = Radius(k.Ring);
            list.Add(Map(("id", k.Id), ("x", N(k.At.X - r)), ("y", N(k.At.Y - r)), ("d", N(r * 2)), ("face", p.Face), ("name", k.Ring < 2 ? p.First : ""), ("ny", N(k.To.Y < (Ht - Bar) * .4f ? k.At.Y - r - 1.5f * U : k.At.Y + r)), ("ring", k.Ring), ("c", k.Ring == 0 ? "" : k.Kind.ToString().ToLowerInvariant())));
        }
        SetData("knots", list); if (!IsInstanceValid(Ink)) return;
        int n = 0; var down = new Vector2(0, Bar);
        foreach (var k in _knots.OrderByDescending(k => k.Ring))
        {
            if (k.Ring == 0) continue; var from = _knots.First(o => o.Id == k.From); var d = k.At - from.At; float len = d.Length(); if (len < 4) continue;
            var u = d / len; var side = new Vector2(-u.Y, u.X) * len * (k.Id % 2 == 0 ? .2f : -.2f);
            var a = from.At + (u + side / len * .8f).Normalized() * (Radius(from.Ring) + 2); var b = k.At - (u - side / len * .8f).Normalized() * (Radius(k.Ring) + 2);
            Stroke(n++, Bezier(a + down, (a + b) / 2 + side + down, b + down), new Color(Hue(k.Kind), k.Ring == 1 ? .95f : .45f), (k.Ring == 1 ? .09f : .06f) * U * (1 + MathF.Abs(k.Value) / 45));
        }
        HideFrom(n);
    }
    public override void Every()
    {
        base.Every(); if (!Open || Folded) return;
        if (_move > 0) { _move--; foreach (var k in _knots) k.At = _move == 0 ? k.To : k.At.Lerp(k.To, .16f); Draw(); }
        else if (T.Hour != _seen && T.Clock == 21) Refresh();
        else if (T.Hour != _seen) { _seen = T.Hour; if (_knots.Any(k => T.Who(k.Id) == null)) Refresh(); }
    }
    protected override void Act(string id)
    {
        if (Pick(id, "knot-") is { Length: > 0 } k) { int i = int.Parse(k); if (i == Center) G.OpenCard(i); else { Center = i; Plan(); Audio.PlayOnce(Snd.Tap, -6, 1.1, "UI"); G.Focus(this, "knot-" + i); } }
    }
    public override Tip? TipFor(string id, bool keys)
    {
        if (Pick(id, "knot-") is not { Length: > 0 } s || _knots.FirstOrDefault(k => k.Id == int.Parse(s)) is not { } k || T.Who(k.Id) is not { } p) return null;
        var t = new Tip { At = new Vector2(X + k.At.X, Y + Bar + k.At.Y), Gap = Radius(k.Ring) + .5f * U, Title = p.Name };
        if (k.Ring > 0 && T.Who(k.From) is { } o) t.Lines.Add(Line(Lang.T("tip.tie", Lang.T("bond." + k.Kind), o.First), Signed((int)k.Value), k.Value < 0 ? "bad" : "good"));
        t.Lines.Add(Line(Lang.T("mood"), ((int)p.Mood).ToString(), Tone(p.Mood))); t.Lines.Add(Line(p.Job < 0 ? Lang.T(p.Age < 15 ? "child" : p.Age >= 70 ? "elder" : "idle") : Lang.T("job." + T.At(p.Job)!.Kind)));
        return t;
    }
}
