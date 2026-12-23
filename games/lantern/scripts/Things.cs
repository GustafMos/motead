using System.Collections.Generic;
using Mote;

/// <summary>A street lamp. Touching it lights it, fills the lantern and saves the game.</summary>
public partial class Lamp : Area2D
{
    public bool Lit;
    float _time;

    public void OnBodyEntered(Node body)
    {
        if (Lit || body is not Player { Dead: false } player) return;
        Lit = true;
        var light = GetNode<PointLight2D>("Light");
        light.Enabled = true;
        light.Tween("radius", 210, 0.7, Ease.OutBack);
        GetNode<Sprite2D>("Fire").Tween("modulate", new Color("#ffffff"), 0.25);
        GetNode<Sprite2D>("Halo").Tween("modulate", new Color("#ffb45c88"), 0.6);
        GetNode<Particles2D>("Sparks").Restart();
        GetNode<AudioStreamPlayer2D>("Hum").Play();
        Audio.PlayOnce(new Dictionary<string, Variant> { ["preset"] = "bell", ["freq"] = 587, ["volume"] = 0.4 }, -4, 1, "SFX");
        Audio.PlayOnce(new Dictionary<string, Variant> { ["preset"] = "bell", ["freq"] = 880, ["delay"] = 0.12, ["volume"] = 0.35 }, -6, 1, "SFX");
        player.Oil = 100;
        var level = Level.Of(this);
        (level.GetNodeOrNull("Things/Dark1") as Dark)?.Hold(1.6f);
        level.Hud.Toast("Saved");
        level.Checkpoint();
    }

    public override void _Process(double delta)
    {
        if (!Lit) return;
        _time += (float)delta;
        GetNode<PointLight2D>("Light").Energy = 1.35f + 0.06f * Mathf.Sin(_time * 7) + 0.04f * Mathf.Sin(_time * 17);
    }
}

/// <summary>A drop of living fire: oil for the lantern.</summary>
public partial class Ember : Area2D
{
    [Export] public float Oil = 24;
    float _time;
    bool _taken;

    public override void _Ready() => _time = GlobalPosition.X * 0.01f;

    public override void _Process(double delta)
    {
        _time += (float)delta;
        if (_taken) return;
        GetNode<Sprite2D>("Flame").Position = new Vector2(0, Mathf.Sin(_time * 2.6f) * 3);
        GetNode<Sprite2D>("Halo").Position = new Vector2(0, Mathf.Sin(_time * 2.6f) * 3);
    }

    public void OnBodyEntered(Node body)
    {
        if (_taken || body is not Player { Dead: false } player) return;
        _taken = true;
        player.Oil = Mathf.Min(100, player.Oil + Oil);
        var level = Level.Of(this);
        if (!IsInGroup("dropped")) level.TookEmber();
        Audio.PlayOnce(new Dictionary<string, Variant> { ["preset"] = "coin", ["freq"] = 660, ["volume"] = 0.4 }, -5, 1 + 0.06 * (level.Embers % 5), "SFX");
        GetNode<Particles2D>("Burst").Restart();
        GetNode<Particles2D>("Sparks").Emitting = false;
        GetNode<Sprite2D>("Flame").Tween("scale", Vector2.Zero, 0.16, Ease.InBack);
        GetNode<Sprite2D>("Halo").Tween("scale", new Vector2(1.1f, 1.1f), 0.3, Ease.OutQuad);
        GetNode<Sprite2D>("Halo").Tween("modulate", new Color("#ff9a4c00"), 0.3);
        After(0.8, QueueFree);
    }
}

/// <summary>A platform that swings between two places.</summary>
public partial class Mover : AnimatableBody2D
{
    [Export] public Vector2 Travel;
    [Export] public float Period = 5;
    [Export] public float Phase;
    [Export] public int Tiles = 3;
    Vector2 _home;
    float _time;

    public override void _Ready()
    {
        _home = Position;
        GetNode<CollisionShape2D>("Shape").Size = new Vector2(Tiles * 32 - 4, 14);
    }

    public override void _PhysicsProcess(double delta)
    {
        _time += (float)delta;
        Position = _home + Travel * (0.5f - 0.5f * Mathf.Cos((_time / Period + Phase) * Mathf.Tau));
    }
}

/// <summary>Black water. It puts out the flame.</summary>
public partial class Water : Area2D
{
    [Export] public Vector2 Size;

    public override void _Ready()
    {
        var shape = GetNode<CollisionShape2D>("Shape");
        shape.Size = Size - new Vector2(0, 14);
        shape.Position = Size / 2 + new Vector2(0, 7);
        var look = GetNode<DrawShape2D>("Look");
        look.Size = Size;
        look.Position = Size / 2;
    }

    public void OnBodyEntered(Node body)
    {
        if (body is not Player { Dead: false }) return;
        Audio.PlayOnce("splash", -2, 0.9, "SFX");
        Level.Of(this).Die("The water put out the flame.");
    }
}

/// <summary>Words that show while the player is near.</summary>
public partial class Hint : Marker2D
{
    [Export] public string Text = "";
    [Export] public Vector2 Extents = new(100, 100);
}

/// <summary>The stair to the next level.</summary>
public partial class Door : Area2D
{
    public void OnBodyEntered(Node body)
    {
        if (body is Player { Dead: false }) Level.Of(this).Leave();
    }
}

/// <summary>A burst of light: burns shades and moths that it can see, turns husks to stone.</summary>
public partial class Flare : Node2D
{
    public void Go(float reach)
    {
        var ring = GetNode<DrawShape2D>("Ring");
        ring.Tween("size", new Vector2(reach * 2, reach * 2), 0.32, Ease.OutCubic);
        ring.Tween("modulate", new Color("#ffffff00"), 0.36, Ease.InQuad);
        var flash = GetNode<Sprite2D>("Flash");
        flash.Tween("scale", new Vector2(reach / 90, reach / 90), 0.18, Ease.OutCubic);
        flash.Tween("modulate", new Color("#ffb45c00"), 0.4, Ease.OutQuad);
        var light = GetNode<PointLight2D>("Light");
        light.Radius = reach * 1.7f;
        light.Tween("energy", 0, 0.5, Ease.OutQuad);
        light.Tween("radius", reach, 0.5);
        Audio.PlayOnce(new Dictionary<string, Variant> { ["wave"] = "noise", ["attack"] = 0.004, ["hold"] = 0.05, ["decay"] = 0.45, ["low_pass"] = 5000, ["low_pass_end"] = 300, ["volume"] = 0.5,
            ["layers"] = Variant.FromList(new Variant[] { new Dictionary<string, Variant> { ["wave"] = "sine", ["freq"] = 520, ["freq_end"] = 90, ["freq_time"] = 0.22, ["decay"] = 0.3, ["volume"] = 0.5 } }) }, -2, 1, "SFX");
        foreach (var n in GetTree().GetNodesInGroup("foes"))
            if (n is Node2D foe && foe.GlobalPosition.DistanceTo(GlobalPosition) < reach + 16 && Level.Sees(GlobalPosition, foe.GlobalPosition, foe)) foe.Call("Burn");
        (Level.Of(this).GetNodeOrNull("Things/Dark1") as Dark)?.Flinch();
        After(0.9, QueueFree);
    }
}

/// <summary>The great beacon at the end of the way.</summary>
public partial class Beacon : Area2D
{
    public bool Lit;

    public void OnBodyEntered(Node body)
    {
        if (Lit || body is not Player { Dead: false } player) return;
        Lit = true;
        player.Locked = true;
        var level = Level.Of(this);
        level.Hud.Hint("");
        level.LookAtPoint = GlobalPosition + new Vector2(-30, -190);
        level.GetNode<Camera2D>("Camera").PositionSmoothingSpeed = 2.2f;
        level.GetNode<Camera2D>("Camera").Tween("zoom", new Vector2(1.3f, 1.3f), 3, Ease.InOutSine);
        GetNode<Sprite2D>("Fire").Tween("scale", new Vector2(1.9f, 1.9f), 0.9, Ease.OutBack, 0.5);
        var light = GetNode<PointLight2D>("Light");
        light.Enabled = true;
        light.Tween("radius", 1500, 2.4, Ease.OutCubic, 0.6);
        var halo = GetNode<Sprite2D>("Halo");
        halo.Tween("modulate", new Color("#ffb45c78"), 1.2, Ease.OutQuad, 0.6);
        halo.Tween("scale", new Vector2(5, 5), 2.6, Ease.OutCubic, 0.6);
        GetNode<Particles2D>("Sparks").Emitting = true;
        (level.GetNodeOrNull("Things/Dark1") as Dark)?.Perish();
        Audio.PlayOnce(new Dictionary<string, Variant> { ["preset"] = "power_up", ["freq"] = 150, ["volume"] = 0.5 }, -4, 0.6, "SFX");
        After(0.6, Boom);
        After(4.2, level.Leave);
    }

    void Boom()
    {
        Level.Of(this).Shake(14, 2.5f);
        Audio.PlayOnce(new Dictionary<string, Variant> { ["preset"] = "explosion", ["volume"] = 0.55 }, -4, 0.7, "SFX");
        var freqs = new[] { 293.7, 370.0, 440.0, 587.3, 740.0 };
        for (int i = 0; i < freqs.Length; i++)
            Audio.PlayOnce(new Dictionary<string, Variant> { ["preset"] = "bell", ["freq"] = freqs[i], ["delay"] = 0.15 * i, ["decay"] = 2.0, ["volume"] = 0.4 }, -5, 1, "SFX");
    }
}
