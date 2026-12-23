using System;
using System.Collections.Generic;
using System.Linq;
using Mote;

/// <summary>The picture behind the interface: buildings, walkers, ships, weather. It only reads the town.</summary>
public partial class World : Node2D
{
    public const float Wide = 2560, High = 1600;
    Game G => GetParent<Game>();
    float _night, _fog, _wet; int _walkers = 44;
    static string Art(Kind k) => "art/" + k.ToString().ToLowerInvariant() + ".png";
    public static Vector2 SizeOf(Kind k) => k switch { Kind.Quay => new(232, 174), Kind.Farm => new(176, 164), Kind.Tavern => new(152, 152), Kind.Bakery or Kind.Infirmary => new(152, 140), Kind.Sawmill => new(176, 129), _ => new(174, 139) };

    public override void _Ready()
    {
        for (int i = 0; i < _walkers; i++)
        {
            var w = new DrawShape2D { Name = "W" + i, Shape = DrawShape2D.ShapeEnum.Capsule, Size = new Vector2(9, 17), OutlineWidth = 1.6f, OutlineColor = "#3a2a1e", Color = new[] { "#3c7c84", "#be543a", "#785c82", "#cea050", "#546a7a" }[i % 5] };
            w.AddChild(new DrawShape2D { Name = "Head", Shape = DrawShape2D.ShapeEnum.Circle, Size = new Vector2(9, 9), Position = new Vector2(0, -10), Color = i % 3 == 0 ? "#bc845c" : "#f4d0ac", OutlineWidth = 1.4f, OutlineColor = "#3a2a1e" }); AddChild(w);
        }
        for (int i = 0; i < 4; i++) AddChild(new Sprite2D { Name = "Boat" + i, Texture = "art/boat.png", Size = new Vector2(66, 62) });
        AddChild(new Sprite2D { Name = "Ship", Texture = "art/ship.png", Size = new Vector2(150, 136), Visible = false });
        AddChild(new DrawShape2D { Name = "Ghost", Shape = DrawShape2D.ShapeEnum.Circle, Size = new Vector2(200, 130), Color = "#ffffff30", Visible = false, ZIndex = 20 }); GetNode("Ghost").AddChild(new Sprite2D { Name = "Art" });
    }

    /// <summary>Make the sprites match the town.</summary>
    public void Sync()
    {
        var there = new HashSet<string>();
        foreach (var b in G.Town.Buildings)
        {
            string name = "B" + b.Id; there.Add(name); var s = GetNodeOrNull<Sprite2D>(name);
            if (s == null) { s = new Sprite2D { Name = name }; AddChild(s); if (b.Kind == Kind.Farm) s.AddChild(new Sprite2D { Name = "Sails", Texture = "art/sails.png", Size = new Vector2(120, 120), Position = new Vector2(-43, -36) }); if (b.Kind is Kind.Bakery or Kind.House or Kind.Tavern) s.AddChild(new Particles2D { Name = "Smoke", Position = b.Kind == Kind.Bakery ? new Vector2(38, -40) : b.Kind == Kind.House ? new Vector2(-25, -45) : new Vector2(22, -58), Amount = 7, Lifetime = 3.2f, Direction = new Vector2(.3f, -1), Spread = 14, InitialVelocity = new Vector2(9, 17), Gravity = Vector2.Zero, ParticleSize = new Vector2(8, 14), ScaleEnd = 2.4f, Colors = new List<Color> { "#f5efe000", "#f5efe0a0", "#f5efe000" } }); }
            s.Position = new Vector2(b.X, b.Y); s.Texture = b.Done ? Art(b.Kind) : "art/scaffold.png"; s.Size = b.Done ? SizeOf(b.Kind) : new Vector2(120, 120); s.ZIndex = 2 + (int)(b.Y / 40);
            s.Modulate = b.Condition < 50 ? new Color("#c9a893") : new Color("#ffffff");
            if (s.GetNodeOrNull<Sprite2D>("Sails") is { } sails) sails.Visible = b.Done;
            if (s.GetNodeOrNull<Particles2D>("Smoke") is { } smoke) smoke.Emitting = b.Done && (b.Kind == Kind.House ? b.Residents > 0 : b.Workers > 0 && G.Town.Clock is > 4 and < 23);
        }
        foreach (var c in GetChildren<Sprite2D>()) if (c.Name.Length > 1 && c.Name[0] == 'B' && char.IsDigit(c.Name[1]) && !there.Contains(c.Name)) c.QueueFree();
    }

    public void Puff(Building b, string use)
    {
        var p = new Particles2D { Position = new Vector2(b.X, b.Y), OneShot = true, Explosiveness = .9f, Amount = 22, Lifetime = .9f, Spread = 180, InitialVelocity = new Vector2(60, 170), Gravity = new Vector2(0, 120), Damping = 1.5f, ParticleSize = new Vector2(6, 13), ScaleEnd = .3f, ZIndex = 80, Colors = use switch { "use.repair" or "use.hurry" => new List<Color> { "#e8d8b0", "#b08a5a00" }, "use.sell" => new List<Color> { "#ffdf80", "#d8912a00" }, _ => new List<Color> { "#fff0c0", "#e0705000" } } };
        p.Finished += p.QueueFree; AddChild(p); p.Restart(); 
    }

    public override void _Process(double delta)
    {
        var t = G.Town; float hour = t.Clock + (G.Mode == "play" && t.Event == null ? G.Acc / G.HourTicks : 0), time = G.Tick / 60f; bool day = hour is > 6.5f and < 20.5f; var sky = t.Now;
        foreach (var b in t.Buildings) if (b.Kind == Kind.Farm && GetNodeOrNull<Sprite2D>("B" + b.Id + "/Sails") is { } s) s.Rotation += (sky switch { Sky.Storm => 4f, Sky.Breeze => 1.7f, Sky.Fog => .25f, _ => .8f }) * (float)delta;
        for (int i = 0; i < _walkers; i++)
        {
            var w = GetNode<DrawShape2D>("W" + i); int n = t.People.Count; bool shown = day && n > i * 3 && sky != Sky.Storm; w.Visible = shown; if (!shown) continue;
            var p = t.People[i * (n / _walkers == 0 ? 1 : n / _walkers) % n]; var a = t.At(p.Home); var b = t.At(p.Job) ?? t.Buildings.FirstOrDefault(x => x.Kind == Kind.Tavern) ?? a; if (a == null) a = b; if (a == null || b == null) { w.Visible = false; continue; }
            Vector2 from = new(a.X, a.Y + 44), to = new(b.X, b.Y + 40); float len = Math.Max(90, from.DistanceTo(to)), way = Mathf.PingPong(time * 26 * Math.Max(1, G.Mode == "play" ? G.Speed : 1) + i * 131, len) / len; Vector2 at;
            if (G.Overland(from, to)) at = from.Lerp(to, way); else { var mid = new Vector2(1420, 462); at = way < .5f ? from.Lerp(mid, way * 2) : mid.Lerp(to, way * 2 - 1); }
            var side = new Vector2(Mathf.Sin(i * 7f + way * 9) * 14, Mathf.Cos(i * 5f + way * 7) * 12); w.Position = at + side + new Vector2(0, -MathF.Abs(Mathf.Sin(time * 7 + i)) * 3); w.ZIndex = 2 + (int)(w.Position.Y / 40);
        }
        for (int i = 0; i < 4; i++)
        {
            var b = GetNode<Sprite2D>("Boat" + i); bool outside = day && sky != Sky.Storm; var home = new Vector2(1010 + i * 34, 1015 + i * 16); var sea = new Vector2(1180 + i * 190, 1090 + (i % 2) * 180) + new Vector2(Mathf.Sin(time * .13f + i * 2) * 70, Mathf.Cos(time * .1f + i) * 40);
            var want = outside ? sea : home; b.Position = G.Tick < 3 ? want : b.Position.Lerp(want, .006f); b.Rotation = Mathf.Sin(time * 1.4f + i) * .06f; b.FlipH = want.X < b.Position.X - 6; b.ZIndex = 1;
        }
        var ship = GetNode<Sprite2D>("Ship"); float h = hour >= 14 ? hour - 6 : hour; ship.Visible = h is > 8 and < 12.4f && sky != Sky.Storm && t.Hour > 6; // ties up at ten and at four
        if (ship.Visible) { float k = h < 10 ? Mathf.SmoothStep(8, 10, h) : 1 - Mathf.SmoothStep(10.8f, 12.4f, h); ship.Position = new Vector2(1560, 1700).Lerp(new Vector2(1372, 830), k) + new Vector2(130 * Mathf.Sin(k * Mathf.Pi), Mathf.Sin(time * 1.6f) * 3); ship.Rotation = Mathf.Sin(time) * .03f; ship.ZIndex = 1; }

        float dark = hour < 5 || hour > 21.5f ? 1 : hour < 7.5f ? 1 - (hour - 5) / 2.5f : hour > 18.5f ? (hour - 18.5f) / 3 : 0;
        _night = Mathf.Lerp(_night, dark, .05f); _fog = Mathf.Lerp(_fog, sky switch { Sky.Fog => .75f, Sky.Rain => .28f, Sky.Storm => .5f, Sky.Cold => .22f, _ => 0 }, .03f); _wet = Mathf.Lerp(_wet, sky is Sky.Storm ? 1 : sky is Sky.Rain ? .5f : 0, .03f);
        var veil = GetNode<DrawShape2D>("../Sky/Veil"); veil.Size = new Vector2(G.W, G.H); veil.Position = veil.Size / 2;
        var par = Ui0.Map(("night", _night), ("fog", _fog), ("wet", _wet), ("look", G.Look * .001f)); veil.Shader = new Dictionary<string, Variant> { ["shader"] = "shaders/sky.wgsl", ["params"] = par };
        Fall("Rain", sky is Sky.Rain or Sky.Storm); Fall("Snow", sky == Sky.Cold);
        GetNode<DrawShape2D>("Beacon").Modulate = new Color(1, 1, 1, _night * (.55f + .45f * Mathf.Sin(time * 2)));

        var g = GetNode<DrawShape2D>("Ghost"); g.Visible = G.Carry == "build";
        if (g.Visible) { var kind = (Kind)G.CarryId; bool ok = G.Forbids(kind, G.Ghost) == ""; g.Position = G.Ghost + new Vector2(0, 0); g.Color = ok ? "#a8e08a66" : "#e0503a66"; g.OutlineWidth = 3; g.OutlineColor = ok ? "#e8ffd8" : "#ffd0c0"; var a = g.GetNode<Sprite2D>("Art"); a.Texture = Art(kind); a.Size = SizeOf(kind); a.Modulate = new Color(1, ok ? 1 : .6f, ok ? 1 : .5f, .85f); }
    }
    void Fall(string name, bool on) { var p = GetNode<Particles2D>("../Sky/" + name); if (p.Emitting != on) p.Emitting = on; p.Position = new Vector2(G.W / 2, -30); p.EmissionExtents = new Vector2(G.W * .65f, 10); }
}
