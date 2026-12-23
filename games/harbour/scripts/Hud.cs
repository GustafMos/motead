using System;
using System.Collections.Generic;
using System.Linq;
using Mote;

/// <summary>What lies around the edges: the round town seal, stores as slanting labels, ten days as bunting on a
/// sagging rope, two quarter circles of buttons in the corners, and slips with news.</summary>
public partial class Hud : Ui0
{
    class Slip { public int Id, Age, Person = -1; public string Text = "", Tone = ""; public float Y; }
    List<Slip> _slips = new(); int _slip, _seenLog; float _people, _gauge; double[] _shown = new double[7]; bool _dirty = true;
    Vector2[] _rope = Array.Empty<Vector2>(); Vector2[] _flags = new Vector2[10];
    static readonly string[] Docks = { "People", "Stores", "build", "Web", "Ledger", "Chronicle" };
    protected override float U => MathF.Min(G.U, G.Portrait ? G.W / 31 : G.H / 38.5f);
    CanvasLayer Lines => GetNode<CanvasLayer>("../HudInk");
    public override string FirstFocus => "dock-People";
    Vector2 Seal => new(4.7f * U, 4.7f * U);

    public override void _Ready() { SetData("inert", ""); Clicked += OnClicked; }
    public override void Dress()
    {
        base.Dress(); _dirty = true;
        // the rope of days: a circle that hangs down
        float wide = G.Portrait ? G.W - 12.2f * U : Math.Min(G.W * .52f, 46 * U), sag = (G.Portrait ? 1.1f : 2.1f) * U, mid = G.Portrait ? G.W / 2 + 4.6f * U : G.W / 2; int n = 40; _rope = new Vector2[n + 1];
        for (int i = 0; i <= n; i++) { float t = i / (float)n; _rope[i] = new Vector2(mid - wide / 2 + wide * t, 1.1f * U + sag * 4 * t * (1 - t)); }
        var docks = new List<Variant>(); float r1 = 5.2f * U, r2 = 9.6f * U;
        for (int i = 0; i < 6; i++) { bool inner = i < 2; float a = (inner ? 23 + i * 44 : 12.5f + (i - 2) * 21.7f) * Mathf.Pi / 180; var p = new Vector2(Mathf.Cos(a), -Mathf.Sin(a)) * (inner ? r1 : r2) + new Vector2(0, G.H); docks.Add(Map(("id", Docks[i]), ("icon", Docks[i].ToLowerInvariant()), ("x", Px(p.X - 1.75f * U)), ("y", Px(p.Y - 1.75f * U)), ("n", Lang.T(Docks[i].ToLowerInvariant())))); }
        SetData("docks", docks); var speeds = new List<Variant>();
        for (int i = 0; i < 4; i++) { float a = (13 + i * 21.3f) * Mathf.Pi / 180; var p = new Vector2(G.W - Mathf.Cos(a) * 6.9f * U, G.H - Mathf.Sin(a) * 6.9f * U); speeds.Add(Map(("id", new[] { 0, 1, 2, 4 }[i]), ("icon", new[] { "pause", "play", "fast", "faster" }[i]), ("x", Px(p.X - 1.35f * U)), ("y", Px(p.Y - 1.35f * U)))); }
        SetData("speeds", speeds); SetData("arc1", Px(12 * U)); SetData("arc2", Px(9 * U)); SetData("H", Px(G.H)); SetData("W", Px(G.W));
    }
    public override void Refresh() => _dirty = true;
    public void Clear() { _slips.Clear(); _seenLog = T.NextEntry; _people = T.People.Count; }
    public void Say(string text, string tone, int person = -1) { if (_slips.Count > 0 && _slips[^1].Text == text) { _slips[^1].Age = 0; return; } _slips.Add(new Slip { Id = ++_slip, Text = text, Tone = tone, Person = person }); if (_slips.Count > (G.Portrait ? 3 : 5)) _slips.RemoveAt(0); _dirty = true; }

    public override void Every()
    {
        bool open = G.Mode == "play"; if (Visible != open) { Visible = open; _dirty = true; } if (Lines.Visible != open) Lines.Visible = open; if (!open) return;
        if (T.NextEntry > _seenLog)
        {
            foreach (var e in T.Log.Where(e => e.Serial > _seenLog && !(e.Key == "log.sick" && T.People.Count(p => p.Sick) > 6)).TakeLast(3)) { Say(Lang.Text(e), e.Tone, e.Person); if (e.Tone == "bad") Audio.PlayOnce(Snd.Bad, -13, 1, "UI"); else if (e.Tone == "good") Audio.PlayOnce(Snd.Good, -13, 1, "UI"); }
            _seenLog = T.NextEntry;
        }
        int gone = _slips.RemoveAll(s => ++s.Age > 420); if (gone > 0) _dirty = true;
        // numbers run to their value
        bool run = false; float step = G.Calm ? 1 : .14f; float want = T.People.Count; if (MathF.Abs(_people - want) > .3f) { _people = Mathf.Lerp(_people, want, step); run = true; } else _people = want;
        for (int i = 0; i < 7; i++) { double v = i < 6 ? T.Stock[i] : T.Coin; if (Math.Abs(_shown[i] - v) > .6) { _shown[i] += (v - _shown[i]) * step; run = true; } else _shown[i] = v; }
        if (_dirty || G.Tick % 3 == 0) Rope();
        if (!_dirty && !(run && G.Tick % 3 == 0)) return; _dirty = false;

        SetData("people", (int)MathF.Round(_people)); SetData("goal", Town.Goal); float mood = T.AverageMood; SetData("mood", (int)MathF.Round(mood)); SetData("mtone", Tone(mood)); SetData("clock", Lang.T("clock", T.Day + 1, T.Clock.ToString("00"))); SetData("sky", T.Now.ToString().ToLowerInvariant()); SetData("skyname", Lang.Of(T.Now)); SetData("speed", G.Speed);
        SetData("beds", Lang.T("beds.free", T.Beds - T.People.Count)); SetData("full", T.Beds <= T.People.Count);
        var tags = new List<Variant>(); double eat = T.Need * 12;
        for (int i = 0; i < 7; i++) { int k = i == 6 ? 0 : i + 1; double v = i == 6 ? _shown[6] : _shown[i]; string g = i == 6 ? "coin" : ((Good)i).ToString().ToLowerInvariant(); float t = k / 6f; tags.Add(Map(("g", g), ("i", i), ("v", (int)Math.Round(v)), ("k", k), ("x", Px((.5f + 1.7f * Mathf.Sin(t * Mathf.Pi)) * U)), ("y", Px((10.4f + k * 2.12f) * U)), ("a", Px(-5 * Mathf.Cos(t * Mathf.Pi))), ("low", i < 2 && v < eat * .4 || i == 3 && v < 10))); }
        tags = tags.OrderBy(t => t["k"].AsInt32()).ToList(); SetData("tags", tags);
        SetData("slips", _slips.Select((s, i) => Map(("id", s.Id), ("text", s.Text), ("tone", s.Tone), ("y", Px(G.H - (G.Portrait ? 14.5f : 13.2f) * U - (_slips.Count - 1 - i) * 3.6f * U)), ("a", s.Id % 2 == 0 ? "-1.2" : "0.9"), ("old", s.Age > 395))).ToList());
        Flags();
    }
    Vector2 On(float t) { float f = Math.Clamp(t, 0, 1) * (_rope.Length - 1); int i = Math.Min(_rope.Length - 2, (int)f); return _rope[i].Lerp(_rope[i + 1], f - i); }
    void Flags()
    {
        var l = new List<Variant>();
        for (int d = 0; d < 10; d++)
        {
            var p = _flags[d] = On((d + .5f) / 10); var q = On((d + .6f) / 10); float a = Mathf.RadToDeg(Mathf.Atan2(q.Y - p.Y, q.X - p.X)); var sky = T.Weather.Skip(d * 4 + 1).Take(3).OrderByDescending(s => s switch { Sky.Storm => 9, Sky.Cold => 7, Sky.Rain => 5, Sky.Fog => 4, Sky.Breeze => 1, _ => 0 }).First();
            l.Add(Map(("d", d + 1), ("x", Px(p.X - 1.35f * U)), ("y", Px(p.Y)), ("a", Px(a)), ("sky", sky.ToString().ToLowerInvariant()), ("when", d < T.Day ? "past" : d == T.Day ? "today" : "next")));
        }
        SetData("flags", l);
    }
    void Rope()
    {
        float now = (T.Hour + (T.Event == null && G.Mode == "play" ? G.Acc / G.HourTicks : 0)) / Town.Hours; var back = Lines.GetNode<Line2D>("Rope"); if (back.Points.Count != _rope.Length || back.Points[0] != _rope[0] || back.Points[^1] != _rope[^1]) { back.Points = _rope.ToList(); back.Width = .3f * U; }
        var done = new List<Vector2>(); for (int i = 0; i < _rope.Length && i < now * (_rope.Length - 1); i++) done.Add(_rope[i]); done.Add(On(now)); if (done.Count < 2) done.Add(done[0] + new Vector2(1, 0)); var front = Lines.GetNode<Line2D>("Done"); front.Points = done; front.Width = .3f * U;
        var sun = Lines.GetNode<DrawShape2D>("Sun"); sun.Position = On(now); sun.Size = new Vector2(1.25f, 1.25f) * U; bool night = T.Clock is < 6 or > 20; sun.Color = night ? "#dfe6ea" : "#ffc857";
        // the ring around the seal fills up to the goal
        _gauge = Mathf.Lerp(_gauge, Math.Min(1, T.People.Count / (float)Town.Goal), .1f); var arc = new List<Vector2>(); int n = Math.Max(2, (int)(_gauge * 60)); for (int i = 0; i <= n; i++) arc.Add(Seal + Vector2.FromAngle(-Mathf.Pi * 1.25f + _gauge * Mathf.Pi * 1.5f * i / n) * 4.25f * U);
        var g = Lines.GetNode<Line2D>("Gauge"); g.Points = arc; g.Width = .55f * U; var full = Lines.GetNode<Line2D>("Track"); arc = new List<Vector2>(); for (int i = 0; i <= 60; i++) arc.Add(Seal + Vector2.FromAngle(-Mathf.Pi * 1.25f + Mathf.Pi * 1.5f * i / 60) * 4.25f * U); full.Points = arc; full.Width = .8f * U;
    }

    void OnClicked(string id)
    {
        if (Pick(id, "dock-") is { Length: > 0 } d) { if (d == "build") { if (G.Hand.Open) G.Hand.Close(); else G.Hand.Deal(); } else G.Toggle(d); }
        else if (Pick(id, "speed-") is { Length: > 0 } s) G.SetSpeed(int.Parse(s));
        else if (Pick(id, "slip-") is { Length: > 0 } n) { var slip = _slips.FirstOrDefault(x => x.Id == int.Parse(n)); if (slip != null) { if (slip.Person >= 0) G.OpenCard(slip.Person); _slips.Remove(slip); _dirty = true; Audio.PlayOnce(Snd.Paper, -14, 1.3, "UI"); } }
        else if (id == "seal") G.Toggle("Ledger"); else if (id.StartsWith("tag-")) G.Toggle("Stores"); else if (id == "pausebtn") G.Open("pause");
    }
    public override Tip? TipFor(string id, bool keys)
    {
        if (id == "seal") return new Tip { At = new Vector2(Seal.X + 4.4f * U, Seal.Y), Gap = .6f * U, Key = "side", Title = Lang.T("tip.seal"), Lines = { Line(Lang.T("tip.goal"), T.People.Count + " / " + Town.Goal), Line(Lang.T("tip.beds2"), T.Beds.ToString()), Line(Lang.T("tip.came"), "+" + T.Arrived, "good"), Line(Lang.T("tip.born"), "+" + T.Born, "good"), Line(Lang.T("tip.left"), "−" + (T.Left + T.Died), T.Left + T.Died > 0 ? "bad" : "") } };
        if (Pick(id, "flag-") is { Length: > 0 } f)
        {
            int d = int.Parse(f) - 1; var t = new Tip { At = _flags[d] + new Vector2(0, 1.8f * U), Gap = 1.7f * U, Title = Lang.T("day", d + 1) };
            for (int i = 0; i < 4; i++) t.Lines.Add(Line(Lang.T("part." + i), Lang.Of(T.Weather[d * 4 + i]), T.Weather[d * 4 + i] is Sky.Storm or Sky.Cold ? "bad" : "")); return t;
        }
        if (Pick(id, "tag-") is { Length: > 0 } g)
        {
            int i = int.Parse(g), k = i == 6 ? 0 : i + 1; float y = (10.4f + k * 2.12f + .9f) * U, x = (.5f + 1.7f * Mathf.Sin(k / 6f * Mathf.Pi) + 5.6f) * U; var t = new Tip { At = new Vector2(x, y), Gap = .5f * U, Key = "side", Title = i == 6 ? Lang.T("coin") : Lang.Of((Good)i) };
            if (i < 6) { t.Lines.Add(Line(Lang.T("tip.in"), "+" + (int)(T.In[i] + .5), "good")); t.Lines.Add(Line(Lang.T("tip.out"), "−" + (int)(T.Out[i] + .5), T.Out[i] > T.In[i] ? "bad" : "")); } t.Lines.Add(Line(Lang.T("use." + (i == 6 ? "coin" : ((Good)i).ToString())))); return t;
        }
        return null;
    }
}
