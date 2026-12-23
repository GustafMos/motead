using System;
using System.Collections.Generic;
using System.Linq;
using Mote;

/// <summary>One inhabitant: needs, what the mood is made of, relations, work. The portrait can be dragged to a building.</summary>
public partial class CardWin : Win
{
    public int Who = -1; int _seen = -1;
    public override string FirstFocus => "job";
    protected override string Heading => T.Who(Who)?.Name ?? "";

    public void Show(Person p) { Who = p.Id; if (!Open) { Placed = false; Home = new Vector2(.62f - .09f * (Name[^1] - '1'), .2f + .14f * (Name[^1] - '1')); } Show2(); Refresh(); SetData("heading", Heading); }

    public override void Refresh()
    {
        _seen = T.Hour; if (T.Who(Who) is not { } p) { Close(); return; }
        SetData("face", p.Face); SetData("sick", p.Sick);
        SetData("about", Lang.T("card.about", p.Age, p.Home < 0 ? Lang.T("homeless") : Lang.T("card.home"), Lang.T("since" + (p.Since == 0 ? "0" : ""), p.Since / 24 + 1)));
        SetData("likes", Lang.T("card.likes", Lang.T("trade." + p.Likes), Lang.T("trade." + p.Dislikes)));
        SetData("mood", (int)MathF.Round(p.Mood)); SetData("tone", Tone(p.Mood)); SetData("leaving", p.UnhappyHours > 4);
        var needs = new List<Variant>();
        foreach (var (k, v) in new[] { ("food", p.Food), ("warmth", p.Warmth), ("rest", p.Rest), ("company", p.Company), ("health", p.Health) }) needs.Add(Map(("n", Lang.T("need." + k)), ("v", (int)v), ("c", v < 30 ? "bad" : v < 60 ? "mid" : "good")));
        SetData("needs", needs);
        var sum = new List<Variant>();
        foreach (var i in Enumerable.Range(0, 10).Where(i => MathF.Abs(p.F[i]) >= .5f).OrderByDescending(i => MathF.Abs(p.F[i])).Take(7))
        {
            string why = i == (int)Factor.Memory && p.Memories.Count > 0 ? Lang.T(p.Memories.MaxBy(m => MathF.Abs(m.Now))!.Key) : i == (int)Factor.Work ? Lang.T(p.Job < 0 ? "why.Idle" : p.F[i] > 5 ? "why.Loves" : p.F[i] < -5 ? "why.Hates" : "why.Work") : Lang.T((p.F[i] < 0 ? "why." : "fine.") + (Factor)i);
            sum.Add(Map(("n", why), ("v", Signed(p.F[i])), ("w", Px(Math.Min(50, MathF.Abs(p.F[i]) * 2.4f))), ("l", Px(p.F[i] < 0 ? 50 - Math.Min(50, MathF.Abs(p.F[i]) * 2.4f) : 50)), ("c", p.F[i] < 0 ? "bad" : "good")));
        }
        SetData("sum", sum);
        SetData("ties", p.Ties.Select(t => (t, q: T.Who(t.Other))).Where(x => x.q != null).OrderByDescending(x => MathF.Abs(x.t.Value)).Take(6).Select(x => Map(("id", x.q!.Id), ("face", x.q.Face), ("name", x.q.First), ("bond", Lang.T("bond." + x.t.Kind)), ("c", x.t.Kind.ToString().ToLowerInvariant()))).ToList());
        var jobs = new List<Variant> { Map(("v", "-1"), ("n", Lang.T(p.Adult ? "idle" : p.Age < 15 ? "child" : "elder"))) };
        if (p.Adult) foreach (var b in T.Buildings) if (Town.Slots(b.Kind) > 0 && b.Done) jobs.Add(Map(("v", b.Id.ToString()), ("n", Lang.T("job." + b.Kind) + (T.Buildings.Count(x => x.Kind == b.Kind) > 1 ? " " + (1 + T.Buildings.Where(x => x.Kind == b.Kind).ToList().IndexOf(b)) : ""))));
        SetData("jobs", jobs); SetData("job", p.Job.ToString()); SetData("adult", p.Adult);
    }
    public override void Every() { base.Every(); if (Open && Fade == 0 && T.Hour != _seen) Refresh(); }
    protected override void Act(string id)
    {
        if (Pick(id, "tie-") is { Length: > 0 } t && T.Who(int.Parse(t)) is { } q) Show(q);
        else if (id == "web") G.OpenWeb(Who);
    }
    protected override void OnChanged(string id, Variant v) { if (id == "job" && T.Who(Who) is { } p && T.At(int.Parse(v.AsString())) is { } b) { T.Assign(p, b); Audio.PlayOnce(Snd.Drop, -4, 1, "UI"); G.Changed(); } }
    public override bool Grab(Vector2 p)
    {
        if (base.Grab(p)) return true;
        var at = p - new Vector2(X, Y + Bar); 
        if (Folded || at.X < .8f * U || at.X > 7.4f * U || at.Y < .4f * U || at.Y > 7.4f * U || T.Who(Who) is not { Adult: true } who) return false;
        G.Lift("person", who.Id, p); return true;
    }
    public override Tip? TipFor(string id, bool keys) => id == "photo" ? new Tip { At = new Vector2(X + 4 * U, Y + Bar + 1 * U), Title = Lang.T("tip.photo"), Lines = { Line(Lang.T("tip.photo2")) } } : null;
}
