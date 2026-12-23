using System.Collections.Generic;
using Mote;

/// <summary>Drawn to the lantern, drinks its oil. Leaves a closed lantern alone and loves lit lamps.</summary>
public partial class Moth : Node2D
{
    [Export] public float Speed = 115;
    [Export] public float Drink = 7;
    Vector2 _home, _velocity;
    float _time, _away, _sound;
    public string State = "rest";
    bool _dead;

    public override void _Ready() { _home = Position; _time = Position.X * 0.03f; }

    public override void _PhysicsProcess(double delta)
    {
        if (_dead) return;
        var dt = (float)delta;
        _time += dt; _away -= dt; _sound -= dt;
        var level = Level.Of(this);
        var player = level.Player;
        var flame = player.Position + new Vector2(player.Facing * 11, 10);
        var goal = _home;
        var speed = 60f;
        State = "rest";

        Lamp? lamp = null;
        foreach (var l in GetTree().GetNodesInGroup<Lamp>("lamps"))
            if (l.Lit && l.GlobalPosition.DistanceTo(Position) < 190) lamp = l;
        var d = Position.DistanceTo(flame);
        if (_away > 0) { goal = Position + _velocity * 2; speed = 110; State = "away"; }
        else if (lamp != null) { goal = lamp.GlobalPosition + new Vector2(0, -73); State = "lamp"; }
        else if (!player.Dead && !player.Shut && player.Oil > 0 && d < player.Radius * 0.95f && Level.Sees(Position, flame, this))
        {
            goal = flame; speed = Speed; State = "hunt";
            level.Danger = Mathf.Max(level.Danger, 0.5f);
        }

        var way = goal - Position;
        var want = way.LimitLength(1) * speed + new Vector2(Mathf.Sin(_time * 5.3f), Mathf.Cos(_time * 7.1f)) * 46;
        _velocity = _velocity.Lerp(want, Mathf.Damp(4, delta));
        Position += _velocity * dt;
        GetNode<AnimatedSprite2D>("Sprite").Rotation = Mathf.Clamp(_velocity.X * 0.004f, -0.5f, 0.5f);

        if (_sound <= 0 && State != "rest") { _sound = 0.11f; GetNode<AudioStreamPlayer2D>("Flutter").Play(); }
        if (State == "hunt" && d < 20)
        {
            player.Oil = Mathf.Max(0, player.Oil - Drink);
            _away = 1.3f;
            _velocity = (Position - flame + new Vector2(0, -12)).Normalized() * 150;
            level.Hud.Pulse("#oil");
            Audio.PlayOnce(new Dictionary<string, Variant> { ["wave"] = "sine", ["freq"] = 700, ["freq_end"] = 240, ["decay"] = 0.18, ["vibrato"] = new Vector2(30, 0.2f), ["volume"] = 0.4 }, -5, 1, "SFX");
        }
    }

    public void Burn()
    {
        if (_dead) return;
        _dead = true;
        RemoveFromGroup("foes");
        var s = GetNode<AnimatedSprite2D>("Sprite");
        s.Modulate = new Color("#ff9a4c");
        s.Tween("modulate", new Color("#30101000"), 0.5);
        Tween("position", Position + new Vector2(0, 46), 0.6, Ease.InQuad);
        GetNode<Sprite2D>("Halo").Visible = false;
        Audio.PlayOnce(new Dictionary<string, Variant> { ["wave"] = "noise", ["decay"] = 0.35, ["low_pass"] = 3800, ["low_pass_end"] = 500, ["volume"] = 0.35 }, -4, 1.2, "SFX");
        After(0.7, QueueFree);
    }
}

/// <summary>Keeps out of the light and closes in when it gets weak. Cornered in the light it burns. A bold one needs a flare.</summary>
public partial class Shade : CharacterBody2D
{
    [Export] public bool Bold;
    [Export] public float Speed = 105;
    [Export] public float Tolerance = 0.36f;
    [Export] public float Spill = 22;
    public float Life = 1.5f;
    public string State = "lurk";
    public float Lit;
    float _time, _recoil, _voice;
    bool _dead;
    Node2D _body = null!;

    public override void _Ready()
    {
        _body = GetNode<Node2D>("Body");
        Position -= new Vector2(0, 21);
        _time = Position.X * 0.1f;
        if (!Bold) return;
        GetNode<Sprite2D>("Body/Eyes").Modulate = new Color("#ff7a5c");
        _body.Scale = new Vector2(1.18f, 1.18f);
    }

    public override void _PhysicsProcess(double delta)
    {
        if (_dead) return;
        var dt = (float)delta;
        _time += dt; _recoil -= dt; _voice -= dt;
        var level = Level.Of(this);
        var player = level.Player;
        var d = player.Position - Position;
        var dir = d.X < 0 ? -1 : 1;
        Lit = level.LightAt(Position, this);
        var near = !player.Dead && Mathf.Abs(d.X) < 380 && Mathf.Abs(d.Y) < 100;
        var before = State;

        float want = 0;
        if (_recoil > 0) { State = "recoil"; want = -dir * 120; }
        else if (!Bold && Lit > Tolerance) { State = "flee"; want = -dir * Speed * 1.35f; }
        else if (near && (Bold || Lit < Tolerance * 0.8f)) { State = "hunt"; want = dir * (Bold ? (Lit > 0.3f ? 62 : 80) : Speed); }
        else if (near) State = "watch";
        else State = "lurk";
        if (near) level.Danger = Mathf.Max(level.Danger, State == "hunt" ? 1 : 0.6f);
        if (State != before && State is "hunt" or "flee" && _voice <= 0) { _voice = 1.6f; var v = GetNode<AudioStreamPlayer2D>("Voice"); v.PitchScale = State == "flee" ? 1.5f : Bold ? 0.7f : 1; v.Play(); }

        var ledge = want != 0 && Physics2D.Raycast(Position + new Vector2(Mathf.Sign(want) * 20, 10), Position + new Vector2(Mathf.Sign(want) * 20, 40), 1) == null;
        if (ledge && IsOnFloor()) want = 0;
        Velocity = new Vector2(Mathf.MoveToward(Velocity.X, want, 700 * dt), Velocity.Y + 1500 * dt);
        MoveAndSlide();

        // Light burns what cannot get away from it.
        var burning = !Bold && Lit > Tolerance * 1.7f;
        GetNode<Particles2D>("Burn").Emitting = burning;
        if (burning) { Life -= dt * (Lit > 0.9f ? 1.6f : 1); if (Life <= 0) { Burn(); return; } }

        _body.Position = new Vector2(burning ? Mathf.Sin(_time * 60) * 1.5f : 0, Mathf.Sin(_time * 3) * 1.6f);
        _body.Rotation = Mathf.Clamp(Velocity.X * 0.0012f, -0.2f, 0.2f);
        var eyes = GetNode<Sprite2D>("Body/Eyes");
        eyes.FlipH = dir < 0;
        eyes.Visible = Mathf.PosMod(_time, 3.1f) > 0.12f;

        if (_recoil <= 0 && Mathf.Abs(d.X) < 25 && Mathf.Abs(d.Y) < 38) { player.Hit(Spill, Position); _recoil = 0.7f; }
    }

    public void Burn()
    {
        if (_dead) return;
        _dead = true;
        RemoveFromGroup("foes");
        GetNode<Particles2D>("Smoke").Emitting = false;
        var b = GetNode<Particles2D>("Burn"); b.Amount = 60; b.Emitting = true;
        _body.Tween("scale", new Vector2(0.3f, 1.5f), 0.5, Ease.InQuad);
        _body.Tween("modulate", new Color("#ff8a4c00"), 0.5, Ease.InQuad);
        Audio.PlayOnce(new Dictionary<string, Variant> { ["wave"] = "saw", ["freq"] = 330, ["freq_end"] = 60, ["decay"] = 0.55, ["noise"] = 0.4, ["low_pass"] = 2600, ["low_pass_end"] = 200, ["volume"] = 0.45 }, -3, Bold ? 0.75 : 1, "SFX");
        Level.Of(this).Shake(3);
        if (Bold) After(0.35, Drop);
        After(0.45, Quench);
        After(1.2, QueueFree);
    }

    void Quench() => GetNode<Particles2D>("Burn").Emitting = false;

    void Drop()
    {
        var e = GD.Load<PackedScene>("things/ember.scene").Instantiate<Ember>();
        e.Position = Position;
        e.AddToGroup("dropped");
        e.RemoveFromGroup("embers");
        GetParent().AddChild(e);
    }
}

/// <summary>Walks towards the player in the dark. In light it is stone: harmless, solid, a step to stand on.</summary>
public partial class Husk : CharacterBody2D
{
    [Export] public float Speed = 78;
    [Export] public float Spill = 26;
    public bool Stone;
    public float Lit;
    float _held, _step;

    public override void _PhysicsProcess(double delta)
    {
        var dt = (float)delta;
        _held -= dt;
        var level = Level.Of(this);
        var player = level.Player;
        var d = player.Position - Position;
        Lit = level.LightAt(Position, this);
        var stone = Lit > 0.13f || _held > 0;
        if (stone != Stone) Turn(stone);
        float want = 0;
        var near = !player.Dead && Mathf.Abs(d.X) < 480 && Mathf.Abs(d.Y) < 150;
        if (!Stone && near && Mathf.Abs(d.X) > 6)
        {
            want = Mathf.Sign(d.X) * Speed;
            level.Danger = Mathf.Max(level.Danger, 0.8f);
            GetNode<AnimatedSprite2D>("Sprite").FlipH = d.X < 0;
            _step += dt;
            if (_step > 0.42f) { _step = 0; GetNode<AudioStreamPlayer2D>("Voice").Play(); }
        }
        // Stone is solid, but it never closes around the player.
        var inside = Mathf.Abs(d.X) < 24.5f && Mathf.Abs(d.Y) < 39.5f;
        CollisionLayer = Stone && !inside ? 1u : 0u;
        Velocity = new Vector2(want, Velocity.Y + 1500 * dt);
        MoveAndSlide();
        if (!Stone && Mathf.Abs(d.X) < 27 && Mathf.Abs(d.Y) < 40) { player.Hit(Spill, Position); _held = 1; }
    }

    void Turn(bool stone)
    {
        Stone = stone;
        GetNode<AnimatedSprite2D>("Sprite").Play(stone ? "stone" : "walk");
        GetNode<Node2D>("Eyes").Visible = !stone;
        if (stone) { GetNode<Particles2D>("Chips").Restart(); GetNode<AudioStreamPlayer2D>("Voice").Play(); }
    }

    public void Burn() => _held = 3;
}

/// <summary>The chase: a wall of darkness. Lamps hold it, flares make it flinch, the beacon ends it.</summary>
public partial class Dark : Node2D
{
    [Export] public float WakeX = 800;
    [Export] public float Speed = 162;
    public bool Awake, Gone;
    public float Gap;
    float _hold, _flinch, _time;
    readonly List<Sprite2D> _eyes = new();

    public override void _Ready()
    {
        Visible = false;
        for (int i = 0; i < 12; i++)
        {
            var e = new Sprite2D { Texture = "art/shade_eyes.png", Unshaded = true, Modulate = new Color("#d79bff") };
            var s = 0.45f + (i * 37 % 10) * 0.07f;
            e.Scale = new Vector2(s, s);
            e.Position = new Vector2(-34 - (i * 53 % 110), 60 + i * 137 % 700);
            GetNode("Eyes").AddChild(e);
            _eyes.Add(e);
        }
    }

    public void Hold(float seconds) { if (Awake) _hold = seconds; }
    public void Flinch() { if (Awake) _flinch = 1.1f; }

    public void Perish()
    {
        Gone = true;
        Tween("position", Position - new Vector2(900, 0), 2.6, Ease.InQuad, 0.7);
        Tween("modulate", new Color("#ffffff00"), 2.0, Ease.InQuad, 0.9);
        GetNode<AudioStreamPlayer2D>("Roar").Stop(2.5f);
    }

    public override void _PhysicsProcess(double delta)
    {
        var dt = (float)delta;
        _time += dt;
        var level = Level.Of(this);
        var player = level.Player;
        for (int i = 0; i < _eyes.Count; i++) _eyes[i].Visible = Mathf.PosMod(_time + i * 0.83f, 2.9f + i * 0.21f) > 0.16f;
        if (Gone) { level.Chase = Mathf.MoveToward(level.Chase, 0, dt); return; }
        if (!Awake)
        {
            if (player.Position.X < WakeX) return;
            Awake = true;
            Visible = true;
            Position = new Vector2(player.Position.X - 640, 0);
            GetNode<AudioStreamPlayer2D>("Roar").Play();
            level.Shake(9, 2);
            level.Hud.Toast("RUN");
        }
        level.Chase = 1;
        if (player.Dead) return;
        _hold -= dt; _flinch -= dt;
        Gap = player.Position.X - Position.X;
        var speed = _hold > 0 ? -30 : _flinch > 0 ? -45 : Gap > 700 ? 420 : Gap > 370 ? 250 : Gap < 150 ? Speed * 0.8f : Speed;
        Position += new Vector2(speed * dt, 0);
        if (Gap < 4) level.Die("The Dark caught you.");
        else if (Gap < 190 && Mathf.PosMod(_time, 0.4f) < dt) level.Shake(3);
    }
}
