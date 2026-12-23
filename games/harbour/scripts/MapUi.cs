using System;
using System.Collections.Generic;
using System.Linq;
using Mote;

/// <summary>Name tags at the buildings and the ring of actions around the chosen one. The ring looks for the free
/// part of the circle, so that it stays on the screen in every corner and every window shape.</summary>
public partial class MapUi : Ui0
{
    Vector2 _look; float _zoom; int _hour = -1, _under = -1; Vector2 _hub; bool _dirty = true;
    List<(string id, string icon, Vector2 at)> _ring = new();
    public string FirstAction => T.At(G.Selected) is { } b && _ring.FirstOrDefault(r => !Off(r.id, b)) is { id: not null } a ? "do-" + a.id : G.Selected >= 0 && _ring.Count > 0 ? "hub" : FirstFocus;
    public override string FirstFocus => T.Buildings.Count > 0 ? "b-" + T.Buildings[0].Id : "";
    public override void _Ready() { SetData("inert", ""); Clicked += OnClicked; FocusChanged += OnFocus; }
    public override void Dress() { base.Dress(); _dirty = true; }
    public override void Refresh() => _dirty = true;

    public override void Every()
    {
        bool open = G.Mode == "play"; if (Visible != open) { Visible = open; _dirty = true; } if (!open) return;
        if (_look == G.Look && _zoom == G.Zoom && _hour == T.Hour && _under == G.Under && !_dirty) return;
        _look = G.Look; _zoom = G.Zoom; _hour = T.Hour; _under = G.Under; _dirty = false;
        var l = new List<Variant>();
        foreach (var b in T.Buildings)
        {
            var at = G.ToScreen(new Vector2(b.X, b.Y + 56)); int slots = Town.Slots(b.Kind); string use = G.Carry is "good" or "person" ? G.UseOf(b) : "";
            string note = !b.Done ? Lang.T("ready.in", b.BuildHours) : b.Kind == Kind.House ? b.Residents + "/48" : b.Workers + "/" + b.Target;
            l.Add(Map(("id", b.Id), ("x", Px(at.X)), ("y", Px(at.Y)), ("n", Lang.Of(b.Kind)), ("note", note), ("cond", (int)b.Condition), ("worn", b.Done && b.Condition < 70), ("ctone", b.Condition < 50 ? "bad" : "mid"), ("few", b.Done && slots > 0 && b.Workers < b.Target), ("on", b.Id == G.Selected), ("use", use != ""), ("no", G.Carry is "good" or "person" && use == ""), ("under", b.Id == G.Under)));
        }
        SetData("tags", l); Ring();
    }

    public bool RingInside() => _ring.Count > 0 && _ring.All(r => r.at.X > 1.6f * U && r.at.X < G.W - 1.6f * U && r.at.Y > 1.6f * U && r.at.Y < G.H - 1.6f * U);
    void Ring()
    {
        _ring.Clear(); if (T.At(G.Selected) is not { } b) { SetData("ring", new List<Variant>()); SetData("open", false); return; }
        float size = 3.3f * U, hubR = 2.6f * U; _hub = G.ToScreen(new Vector2(b.X, b.Y - 6)); _hub = new Vector2(Math.Clamp(_hub.X, hubR + 6, G.W - hubR - 6), Math.Clamp(_hub.Y, hubR + 6, G.H - hubR - 6));
        var acts = new List<(string id, string icon)>();
        if (Town.Slots(b.Kind) > 0 && b.Done) { acts.Add(("less", "minus")); acts.Add(("more", "plus")); }
        if (b.Done) acts.Add(("people", "people")); if (b.Kind == Kind.House && b.Done) acts.Add(("warm", "bed"));
        acts.Add((b.Done ? "repair" : "hurry", "repair")); acts.Add(("down", "ban"));
        // which directions are free? 72 of them, the longest open run wins
        Vector2 At(int k, float r) => _hub + Vector2.FromAngle(k * Mathf.Tau / 72) * r;
        float r = 5.6f * U; int best = 0, from = 0;
        for (int grow = 0; grow < 5 && best * Mathf.Tau / 72 * r < acts.Count * size * 1.06f; grow++, r += .9f * U)
        {
            best = 0; int run = 0; float m = size / 2 + 5;
            for (int k = 0; k < 144; k++) { var p = At(k, r); bool blocked = p.X < 8.6f * U && p.Y < 27 * U || p.X < 14 * U && p.Y > G.H - 14 * U && p.X * p.X + (G.H - p.Y) * (G.H - p.Y) < 196 * U * U || p.X > G.W - 10.6f * U && p.Y > G.H - 10.6f * U; bool free = !blocked && p.X > m && p.X < G.W - m && p.Y > m && p.Y < G.H - m && !(p.Y < 5.2f * U && MathF.Abs(p.X - G.W / 2) < G.W * .28f); run = free ? run + 1 : 0; if (run > best) { best = Math.Min(run, 72); from = k - best + 1; } }
        }
        var l = new List<Variant>(); bool full = best >= 72; float step = full ? 72f / acts.Count : Math.Min(12, best / (float)acts.Count), start = full ? 54 - 18 : from + (best - step * (acts.Count - 1)) / 2;
        for (int i = 0; i < acts.Count; i++)
        {
            var p = _hub + Vector2.FromAngle((start + i * step) * Mathf.Tau / 72) * r; _ring.Add((acts[i].id, acts[i].icon, p));
            l.Add(Map(("id", acts[i].id), ("icon", acts[i].icon), ("x", Px(p.X - size / 2)), ("y", Px(p.Y - size / 2)), ("wait", i * 25), ("off", Off(acts[i].id, b))));
        }
        SetData("ring", l); SetData("open", true); SetData("hx", Px(_hub.X - hubR)); SetData("hy", Px(_hub.Y - hubR)); SetData("rr", Px(r)); SetData("rx", Px(_hub.X - r)); SetData("ry", Px(_hub.Y - r));
        SetData("big", b.Kind == Kind.House ? b.Residents.ToString() : b.Done ? b.Workers.ToString() : b.BuildHours.ToString()); SetData("small", b.Kind == Kind.House && b.Done ? "/ 48" : b.Done ? "/ " + b.Target : Lang.T("hours"));
    }
    bool Off(string id, Building b) => id switch { "less" => b.Target == 0, "more" => b.Target >= Town.Slots(b.Kind), "repair" => b.Condition >= 97 || T.Stock[3] < 10, "hurry" => T.Stock[3] < 10, "warm" => T.Stock[4] < 6 || b.Blankets > 40, "down" => b.Kind == Kind.Quay, _ => false };

    void OnClicked(string id)
    {
        if (Pick(id, "b-") is { Length: > 0 } s) { int i = int.Parse(s); if (G.Carry is "good" or "person" && T.At(i) is { } to) G.DropOn(to); else if (G.Carry == "") G.Select(G.Selected == i ? -1 : i); return; }
        if (T.At(G.Selected) is not { } b) return; if (id == "hub") { G.Select(-1); return; }
        if (Pick(id, "do-") is not { Length: > 0 } a || Off(a, b)) return;
        switch (a)
        {
            case "less": T.SetTarget(b, b.Target - 4); Audio.PlayOnce(Snd.Tick, 0, .8, "UI"); break;
            case "more": T.SetTarget(b, b.Target + 4); Audio.PlayOnce(Snd.Tick, 0, 1.2, "UI"); break;
            case "people": G.Window("People").Call("Filter", "at:" + b.Id); if (!G.ByMouse) G.Focus(G.Window("People")); break;
            case "repair" or "hurry": Use(Good.Timber, b); break;
            case "warm": Use(Good.Cloth, b); break;
            case "down": T.Demolish(b); G.Selected = -1; Audio.PlayOnce(Snd.Hammer, 0, .6, "SFX"); if (!G.ByMouse) G.Focus(this, FirstFocus); break;
        }
        G.Changed();
    }
    void Use(Good g, Building b) { if (!T.Deliver(g, b)) return; Audio.PlayOnce(Snd.Hammer, -2, 1, "SFX"); G.GetNode<World>("World").Puff(b, "use.repair"); }
    void OnFocus(string id) { if (Pick(id, "b-") is { Length: > 0 } s && T.At(int.Parse(s)) is { } b) G.LookTo = new Vector2(b.X, b.Y); if (id != "") Audio.PlayOnce(Snd.Tick, -6, 1, "UI"); }

    public override Tip? TipFor(string id, bool keys)
    {
        if (T.At(G.Selected) is { } sel)
        {
            var a = _ring.FirstOrDefault(r => "do-" + r.id == id); if (a.id == null) { if (id != "hub") return null; }
            else return new Tip { At = a.at, Gap = 2.1f * U, Title = Lang.T("do." + a.id), Lines = { Line(Lang.T("do." + a.id + "2")) } };
            return About(sel, _hub, 2.9f * U);
        }
        return Pick(id, "b-") is { Length: > 0 } s && T.At(int.Parse(s)) is { } b ? About(b, G.ToScreen(new Vector2(b.X, b.Y - 30)), 34 * G.Zoomed) : null;
    }
    /// <summary>What the building did in the last hour of work, and what it was made of.</summary>
    public Tip About(Building b, Vector2 at, float gap)
    {
        var t = new Tip { At = at, Gap = gap, Title = Lang.Of(b.Kind) };
        if (!b.Done) { t.Lines.Add(Line(Lang.T("tip.build"), Lang.T("ready.in", b.BuildHours))); return t; }
        string use = G.UseOf(b); if (use != "") { t.Lines.Add(Line(Lang.T(use), "", "good")); return t; } if (G.Carry is "good" or "person") { t.Lines.Add(Line(Lang.T("no.use"), "", "bad")); return t; }
        if (b.Kind == Kind.House) { t.Lines.Add(Line(Lang.T("tip.beds"), b.Residents + " / 48")); t.Lines.Add(Line(Lang.T("tip.blankets"), b.Blankets > 0 ? b.Blankets + " h" : "–", b.Blankets > 0 ? "good" : "")); }
        else
        {
            t.Lines.Add(Line(Lang.T("tip.hands"), b.Workers + " / " + b.Target)); t.Lines.Add(Line(Lang.T("tip.sky", Lang.Of(T.Now)), "×" + Lang.Num(b.SkyFactor, "0.0#"), b.SkyFactor < .95f ? "bad" : b.SkyFactor > 1.02f ? "good" : ""));
            t.Lines.Add(Line(Lang.T("tip.mood"), "×" + Lang.Num(b.MoodFactor, "0.0#"), b.MoodFactor < .95f ? "bad" : "good"));
            t.Lines.Add(Line(Lang.T("makes." + b.Kind), T.Working ? "+" + Lang.Num(b.LastOut, "0.#") + " / h" : Lang.T("closed"), T.Working && b.LastOut < .1f ? "bad" : ""));
        }
        t.Lines.Add(Line(Lang.T("tip.state"), (int)b.Condition + " %", b.Condition < 50 ? "bad" : b.Condition < 70 ? "mid" : "good")); return t;
    }
}
