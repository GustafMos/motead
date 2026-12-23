using Mote;
using System.Collections.Generic;

/// <summary>Hearts, compass, map, markers in the world, prompt, messages. Reads the game, never changes it.</summary>
public partial class Hud : UILayer
{
    const float MapScale = 2.2f, MapHalf = 92, CompassHalf = 250, CompassAngle = 75;
    Player _player = null!;
    CameraRig _rig = null!;
    float _toast, _banner, _fade;
    static readonly (string Court, string Id, string Label, Vector3 At)[] Places =
    {
        ("weights", "tide", "Court of Weights", new(-46, 8.2f, 12)),
        ("mirrors", "sun", "Court of Mirrors", new(-30, 11.5f, -50)),
        ("boulder", "thunder", "Boulder Run", new(50, 16, -31)),
    };

    public override void _Ready()
    {
        _player = GetTree().GetFirstNodeInGroup<Player>("player")!;
        _rig = GetTree().GetFirstNodeInGroup<CameraRig>("camera_rig")!;
    }

    public void Toast(string text) { _toast = 3; SetData("toast", text); }
    public void Banner(string title, string sub) { _banner = 4; SetData("banner", new Dictionary<string, Variant> { ["title"] = title, ["sub"] = sub }); }
    public void Fade() { _fade = 0.9f; SetData("fade", true); }

    public override void _Process(double delta)
    {
        var dt = (float)delta;
        if (_toast > 0 && (_toast -= dt) <= 0) SetData("toast", "");
        if (_banner > 0 && (_banner -= dt) <= 0) SetData("banner", false);
        if (_fade > 0 && (_fade -= dt) <= 0) SetData("fade", false);
        var game = Game.Of(this);
        var play = game.State is Game.Mode.Play or Game.Mode.Talk or Game.Mode.Paused;
        SetData("play", play);
        if (!play) return;

        SetData("stamina", Mathf.Round(_player.Stamina * 100));
        SetData("hidden", _player.Hidden);
        SetData("prompt", game.State == Game.Mode.Play ? _player.TargetPrompt : "");
        SetData("holding", _player.Held != null);

        // goals: position, colour, text
        var goals = new List<(Vector3 At, string Color, string Label)>();
        if (!game.Met) goals.Add((new(5, 4.2f, 53.4f), "#ffe2a8", "Fire"));
        else foreach (var p in Places) if (!game.Relics.Contains(p.Id)) goals.Add((p.At, Relic.ColorOf(p.Id), p.Label));
        if (game.Relics.Count == 3) goals.Add((new(0, 17.5f, -14), "#bff8ff", "Temple"));

        var me = _player.GlobalPosition;
        var cam = _rig.Camera;
        var marks = new List<Variant>();
        var compass = new List<Variant>();
        var dots = new List<Variant>();
        var bearing = -Mathf.RadToDeg(_rig.Yaw);
        void Tick(float angle, string text, string color, string kind)
        {
            var d = Mathf.Wrap(angle - bearing, -180, 180);
            if (Mathf.Abs(d) > CompassAngle) return;
            compass.Add(new Dictionary<string, Variant> { ["x"] = Mathf.Round(CompassHalf + d / CompassAngle * CompassHalf), ["text"] = text, ["color"] = color, ["kind"] = kind, ["fade"] = Mathf.Snapped(1 - Mathf.Pow(Mathf.Abs(d) / CompassAngle, 3), 0.05f) });
        }
        var names = new[] { "N", "", "NE", "", "E", "", "SE", "", "S", "", "SW", "", "W", "", "NW", "" };
        for (var i = 0; i < 16; i++) Tick(i * 22.5f, names[i], "#fff4dc", names[i] == "" ? "tick" : names[i].Length == 1 ? "main" : "half");
        foreach (var g in goals)
        {
            var to = g.At - me;
            Tick(Mathf.RadToDeg(Mathf.Atan2(to.X, -to.Z)), "", g.Color, "goal");
            var s = cam.UnprojectPosition(g.At);
            var far = to.With(y: 0).Length();
            if (s.Z > 0 && far > 14 && s.X is > 30 and < 1250 && s.Y is > 90 and < 640 && !(s.X > 960 && s.Y < 330) && !(s.X < 400 && s.Y < 190))
                marks.Add(new Dictionary<string, Variant> { ["x"] = Mathf.Round(s.X), ["y"] = Mathf.Round(s.Y), ["color"] = g.Color, ["label"] = g.Label, ["far"] = Mathf.Round(far) + " m" });
            AddDot(dots, g.At, me, g.Color, "goal", true);
        }
        foreach (var g in GetTree().GetNodesInGroup<Guardian>("guardians"))
        {
            var hot = g.State is Guardian.Mood.Chase or Guardian.Mood.Strike;
            AddDot(dots, g.GlobalPosition, me, hot ? "#ff5a3c" : "#7ff4ff", "enemy", false);
        }
        SetData("marks", marks);
        SetData("compass", compass);
        SetData("dots", dots);
        SetData("map", new Dictionary<string, Variant> { ["x"] = Mathf.Round(MapHalf - (me.X + 100) * MapScale), ["y"] = Mathf.Round(MapHalf - (me.Z + 100) * MapScale), ["turn"] = Mathf.Round(bearing) });
        if (_player.TargetPrompt != "" && (_player.Held ?? _player.Target) is { } t)
        {
            var s = cam.UnprojectPosition(t.Spot + Vector3.Up * 1.5f);
            SetData("prompt_x", Mathf.Clamp(Mathf.Round(s.X), 160, 1120)); SetData("prompt_y", Mathf.Clamp(Mathf.Round(s.Y), 110, 600));
        }
    }

    static void AddDot(List<Variant> dots, Vector3 at, Vector3 me, string color, string kind, bool clamp)
    {
        var d = new Vector2(at.X - me.X, at.Z - me.Z) * MapScale;
        var r = MapHalf - 8;
        if (d.Length() > r) { if (!clamp) return; d = d.Normalized() * r; }
        dots.Add(new Dictionary<string, Variant> { ["x"] = Mathf.Round(MapHalf + d.X), ["y"] = Mathf.Round(MapHalf + d.Y), ["color"] = color, ["kind"] = kind });
    }
}
