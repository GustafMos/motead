using System.Collections.Generic;
using Mote;

/// <summary>One level: light, camera, checkpoints, dying and leaving.</summary>
public partial class Level : Node2D
{
    /// <summary>The one saved game: written by lamps, loaded after dying and by Continue.</summary>
    public const string Slot = "checkpoint";

    [Export] public int Number = 1;
    [Export] public string Title = "";
    [Export] public string Next = "";
    [Export] public Vector2 Size;

    public Player Player = null!;
    public Hud Hud = null!;
    public int Embers, EmberTotal;
    public float Seconds_;
    /// <summary>0..1, for the music: something hunts the player; the Dark is awake.</summary>
    public float Danger, Chase;
    public bool Ending;
    /// <summary>When set, the camera looks here instead of at the player.</summary>
    public Vector2 LookAtPoint;

    public struct Glow { public Vector2 At; public float Radius, Energy; }
    List<Glow> _glows = new();
    List<string> _ground = new(), _thorns = new();
    Camera2D _camera = null!;
    float _ahead;
    string _hint = "";
    bool _first = true;

    public static Level Of(Node n) => (Level)n.GetTree().CurrentScene;

    public override void _Ready()
    {
        Player = GetNode<Player>("Player");
        Hud = GetNode<Hud>("Hud");
        _camera = GetNode<Camera2D>("Camera");
        foreach (var r in GetNode<TileMapLayer>("Ground").Rows) _ground.Add(r);
        foreach (var r in GetNode<TileMapLayer>("Thorns").Rows) _thorns.Add(r);
        EmberTotal = GetTree().GetNodeCountInGroup("embers");
        _camera.Position = Player.Position;
        Hud.Show("title", Number + "   " + Title);
        Hud.Show("embers", 0);
        Hud.Show("ember_total", EmberTotal);
        Hud.Veil(false);
        CollectGlows();
    }

    /// <summary>Tests of jumps: nothing hunts, nothing burns down.</summary>
    public void Peace()
    {
        foreach (var f in GetTree().GetNodesInGroup("foes")) f.QueueFree();
        GetNodeOrNull("Things/Dark1")?.QueueFree();
    }

    // ---------------------------------------------------------------- the map

    static char Cell(List<string> rows, Vector2 p)
    {
        int x = Mathf.FloorToInt(p.X / 32), y = Mathf.FloorToInt(p.Y / 32);
        return y < 0 || y >= rows.Count || x < 0 || x >= rows[y].Length ? '#' : rows[y][x];
    }

    public bool Slick(Vector2 p) => Cell(_ground, p) == '%';

    public bool Thorny(Vector2 p)
    {
        var y = Mathf.PosMod(p.Y, 32);
        return Cell(_thorns, p) switch { '^' => y > 13, 'v' => y < 19, _ => false };
    }

    // ---------------------------------------------------------------- light

    void CollectGlows()
    {
        _glows.Clear();
        foreach (var l in GetTree().GetNodesInGroup<PointLight2D>("glow"))
            if (l.Enabled && l.Radius > 2) _glows.Add(new Glow { At = l.GlobalPosition, Radius = l.Radius, Energy = l.Energy });
    }

    /// <summary>How much light falls on a point: 0 is dark, 1 is near a full lantern. Walls hold light back.</summary>
    public float LightAt(Vector2 p, Node? self = null)
    {
        float sum = 0;
        foreach (var g in _glows)
        {
            var share = 0.95f * g.Energy * (1 - p.DistanceTo(g.At) / g.Radius);
            if (share > 0.02f && Sees(g.At, p, self)) sum += share;
        }
        return sum;
    }

    public static bool Sees(Vector2 from, Vector2 to, Node? self = null) =>
        Physics2D.Raycast(from, to, 1, self == null ? null : [self]) == null;

    // ---------------------------------------------------------------- each tick

    public override void _PhysicsProcess(double delta)
    {
        CollectGlows();
        Danger = Mathf.MoveToward(Danger, 0, (float)delta * 0.6f);
    }

    public override void _Process(double delta)
    {
        if (_first) { _first = false; Checkpoint(); }
        var dt = (float)delta;
        if (!Ending) Seconds_ += dt;
        CollectGlows();

        var want = Player.Facing * 55 + Mathf.Clamp(Player.Velocity.X * 0.22f, -45, 45);
        if (Chase > 0) want = 60;
        _ahead = Mathf.MoveToward(_ahead, want, dt * 170);
        _camera.Position = Player.Position + new Vector2(_ahead, -52 + Mathf.Clamp(Player.Velocity.Y * 0.1f, -10, 60));

        if (LookAtPoint != Vector2.Zero) _camera.Position = LookAtPoint;

        var hint = "";
        foreach (var h in GetTree().GetNodesInGroup<Hint>("hints"))
        {
            var d = (Player.Position - h.GlobalPosition).Abs();
            if (d.X < h.Extents.X && d.Y < h.Extents.Y) hint = h.Text;
        }
        if (hint != _hint) { _hint = hint; Hud.Hint(hint); }
    }

    public void Shake(float strength, float decay = 6)
    {
        if (Settings.Shake) _camera.Shake(strength, decay);
    }

    // ---------------------------------------------------------------- embers, checkpoints, dying, leaving

    public void TookEmber()
    {
        Embers++;
        Hud.Show("embers", Embers);
        Hud.Pulse("#embers");
    }

    public void Checkpoint() => Save.Write(Slot, Title, new() { ["level"] = Number });

    public void Die(string cause)
    {
        if (Player.Dead || Ending) return;
        Player.Fall();
        UserData.Set("deaths", UserData.Get("deaths", 0).AsInt32() + 1);
        Shake(12, 5);
        Audio.PlayOnce(new Dictionary<string, Variant> { ["preset"] = "power_down", ["freq"] = 420, ["freq_end"] = 50, ["volume"] = 0.55 }, 0, 1, "SFX");
        Hud.Lost(cause);
        After(0.55, CloseVeil);
        After(1.7, Back);
    }

    void CloseVeil() => Hud.Veil(true);
    public void Back() => GetTree().ChangeSceneToFile("again.scene");

    /// <summary>Runs after the checkpoint was loaded.</summary>
    public void _SaveLoaded(string version)
    {
        Hud.Veil(false);
        Hud.RefreshHint(_hint);
    }

    public void Leave()
    {
        if (Ending || Player.Dead) return;
        Ending = true;
        Player.Locked = true;
        UserData.Set("unlocked", Mathf.Max(UserData.Get("unlocked", 1).AsInt32(), Number + 1));
        UserData.Set("embers" + Number, Embers);
        UserData.Set("of" + Number, EmberTotal);
        UserData.Set("time" + Number, Seconds_);
        Audio.PlayOnce("power_up", -6, 0.8, "SFX");
        Hud.Veil(true);
        After(0.9, Go);
    }

    void Go() => GetTree().ChangeSceneToFile(Next);
}
