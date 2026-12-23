using System.Collections.Generic;
using Mote;

/// <summary>The lamplighter. Oil is life: it burns down, foes knock it out of the lantern, a flare spends it.</summary>
public partial class Player : CharacterBody2D
{
    [Export] public float Speed = 200;
    [Export] public float Acceleration = 1900;
    [Export] public float AirAcceleration = 1350;
    [Export] public float JumpSpeed = 590;
    [Export] public float Gravity = 1650;
    [Export] public float MaxFall = 620;
    [Export] public float Coyote = 0.1f;
    [Export] public float Buffer = 0.12f;
    [Export] public float WallSlide = 85;
    [Export] public Vector2 WallJump = new(235, 545);
    [Export] public float WallLock = 0.15f;
    [Export] public float BurnRate = 1.9f;
    [Export] public float FlareCost = 12;

    [Export(Min = 0, Max = 100)] public float Oil = 100;
    public float Cold;                 // 0..1: how far the dark has come after the flame died
    public bool Dead, Locked, Shut;
    public int Facing = 1;
    public float Radius => _light.Radius;

    float _sinceFloor = 1, _sinceJump = 1, _sinceWall = 1, _lock, _stun, _safe, _cool, _step, _time, _land, _swing, _swingSpeed, _fallSpeed;
    int _wallSide;
    bool _wasOnFloor = true, _rising;
    Level _level = null!;
    Node2D _body = null!, _hand = null!;
    AnimatedSprite2D _sprite = null!;
    PointLight2D _light = null!;
    Sprite2D _halo = null!;
    Particles2D _slide = null!, _dust = null!;

    public override void _Ready()
    {
        _level = Level.Of(this);
        _body = GetNode<Node2D>("Body");
        _hand = GetNode<Node2D>("Hand");
        _sprite = GetNode<AnimatedSprite2D>("Body/Sprite");
        _light = GetNode<PointLight2D>("Hand/Light");
        _halo = GetNode<Sprite2D>("Hand/Halo");
        _slide = GetNode<Particles2D>("Slide");
        _dust = GetNode<Particles2D>("Dust");
    }

    public override void _PhysicsProcess(double delta)
    {
        var dt = (float)delta;
        _time += dt;
        if (Dead) { Glow(dt, true); return; }
        _lock -= dt; _stun -= dt; _safe -= dt; _cool -= dt; _land -= dt;

        var free = !Locked && _stun <= 0;
        var axis = free ? Input.GetAxis("left", "right") : 0;
        if (Mathf.Abs(axis) > 0.25f) axis = Mathf.Sign(axis) * Mathf.Min(1, Mathf.Abs(axis) * 1.15f); else axis = 0;
        var v = Velocity;

        // Running. Just after a wall jump the wall must not win the player back.
        if (_lock <= 0 && _stun <= 0) v.X = Mathf.MoveToward(v.X, axis * Speed, (IsOnFloor() ? Acceleration : AirAcceleration) * dt);
        if (axis != 0 && _lock <= 0) Facing = axis > 0 ? 1 : -1;

        // Falling, a little faster than rising; slow along a wall.
        v.Y += Gravity * (v.Y > 0 ? 1.12f : 1) * dt;
        var side = IsOnFloor() ? 0 : WallAt();
        var sliding = side != 0 && v.Y > 0 && axis * side > 0;
        v.Y = Mathf.Min(v.Y, sliding ? WallSlide : MaxFall);
        if (side != 0) { _wallSide = side; _sinceWall = 0; } else _sinceWall += dt;

        _sinceFloor = IsOnFloor() ? 0 : _sinceFloor + dt;
        _sinceJump = free && Input.IsActionJustPressed("jump") ? 0 : _sinceJump + dt;
        if (_sinceJump < Buffer && _sinceFloor < Coyote)
        {
            v.Y = -JumpSpeed;
            Leap(new Vector2(0.42f, 0.6f), 1);
        }
        else if (_sinceJump < Buffer && _sinceWall < Coyote && _sinceFloor > 0.05f)
        {
            v = new Vector2(-_wallSide * WallJump.X, -WallJump.Y);
            Facing = -_wallSide;
            _lock = WallLock;
            _sinceWall = 1;
            Leap(new Vector2(0.44f, 0.58f), 1.18f);
            _level.Shake(1.5f);
        }
        if (_rising && v.Y >= 0) _rising = false;
        if (_rising && !Input.IsActionPressed("jump")) { v.Y *= 0.45f; _rising = false; }

        _fallSpeed = v.Y;
        Velocity = v;
        MoveAndSlide();
        if (IsOnFloor() && !_wasOnFloor) Land();
        _wasOnFloor = IsOnFloor();

        Burn(dt, free);
        if (Dead) return;
        Glow(dt, false);
        Animate(dt, axis, sliding);

        foreach (var p in new[] { new Vector2(-6, 15), new Vector2(6, 15), new Vector2(-6, -12), new Vector2(6, -12) })
            if (_level.Thorny(Position + p)) { _level.Die("Thorns."); return; }
        if (Position.Y > _level.Size.Y + 40) _level.Die("Lost in the deep.");
    }

    /// <summary>-1 or 1 when a wall that can be leapt off is within reach on that side.</summary>
    int WallAt()
    {
        foreach (var s in new[] { Facing, -Facing })
            foreach (var y in new[] { -10f, 12f })
                if (Physics2D.Raycast(Position + new Vector2(0, y), Position + new Vector2(s * 13, y), 1) is { } hit
                    && Mathf.Abs(hit.Normal.X) > 0.7f && !_level.Slick(hit.Position + new Vector2(s * 3, 0))) return s;
        return 0;
    }

    void Leap(Vector2 stretch, float pitch)
    {
        _sinceFloor = _sinceJump = 1;
        _rising = true;
        Squash(stretch);
        _dust.Restart();
        Audio.PlayOnce(new Dictionary<string, Variant> { ["wave"] = "triangle", ["freq"] = 210, ["freq_end"] = 430, ["freq_time"] = 0.1, ["hold"] = 0.02, ["decay"] = 0.12, ["noise"] = 0.12, ["volume"] = 0.4 }, -5, pitch * GD.RandRange(0.96, 1.04), "SFX");
    }

    void Land()
    {
        if (_fallSpeed < 160) return;
        _land = 0.09f;
        Squash(new Vector2(0.6f, 0.4f));
        _dust.Restart();
        Audio.PlayOnce("footstep", _fallSpeed > 480 ? -3 : -9, 0.8, "SFX");
        if (_fallSpeed > 560) _level.Shake(2.5f);
    }

    void Squash(Vector2 to)
    {
        _sprite.StopTweens("scale");
        _sprite.Scale = to;
        _sprite.Tween("scale", new Vector2(0.5f, 0.5f), 0.22, Ease.OutBack);
    }

    // ---------------------------------------------------------------- oil and light

    void Burn(float dt, bool free)
    {
        var shut = free && Input.IsActionPressed("shutter");
        if (shut != Shut) { Shut = shut; Audio.PlayOnce("ui_click", -6, shut ? 0.7 : 1.1, "SFX"); }
        if (!Locked) Oil = Mathf.Max(0, Oil - BurnRate * (Shut ? 0.2f : 1) * dt);
        foreach (var l in GetTree().GetNodesInGroup<Lamp>("lamps"))
            if (l.Lit && l.GlobalPosition.DistanceTo(Position) < 70) Oil = Mathf.Min(100, Oil + 45 * dt);

        if (free && Input.IsActionJustPressed("flare") && _cool <= 0) Flare();

        var dark = Oil <= 0 && _level.LightAt(Position) < 0.45f;
        Cold = Mathf.Clamp(Cold + (dark ? dt / 4 : -dt), 0, 1);
        if (Cold >= 1) _level.Die("The flame burned out.");
    }

    void Flare()
    {
        if (Oil < FlareCost) { Audio.PlayOnce("ui_error", -8, 1, "SFX"); _level.Hud.Pulse("#oil"); return; }
        Oil -= FlareCost;
        _cool = 0.45f;
        var at = _hand.GlobalPosition;
        var f = GD.Load<PackedScene>("things/flare.scene").Instantiate<Flare>();
        f.Position = at;
        GetParent().AddChild(f);
        f.Go(Mathf.Max(190, Radius * 0.95f));
        _level.Shake(5);
    }

    /// <summary>A foe strikes: oil spills. With an empty lantern it is the end.</summary>
    public void Hit(float oil, Vector2 from)
    {
        if (_safe > 0 || Dead || Locked) return;
        if (Oil <= 0) { _level.Die("The dark took you."); return; }
        Oil = Mathf.Max(0, Oil - oil);
        _safe = 1.2f;
        _stun = 0.2f;
        _rising = false;
        Velocity = new Vector2(Position.X < from.X ? -210 : 210, -250);
        _level.Shake(7);
        _level.Hud.Pulse("#oil");
        GetNode<Particles2D>("Burst").Restart();
        Audio.PlayOnce("hurt", -4, 0.9, "SFX");
    }

    public void Fall()
    {
        Dead = true;
        _body.Visible = false;
        _hand.GetNode<Sprite2D>("Lantern").Visible = false;
        _slide.Emitting = false;
        GetNode<Particles2D>("Burst").Restart();
        GetNode<Particles2D>("Hand/Sparks").Emitting = false;
    }

    void Glow(float dt, bool dying)
    {
        var part = Oil / 100;
        var radius = dying ? 0 : Oil <= 0 ? 60 : Shut ? 84 : Mathf.Lerp(120, 300, Mathf.Sqrt(part));
        var energy = Oil <= 0 ? 0.35f : Shut ? 0.62f : Mathf.Lerp(1.05f, 1.75f, part);
        var nervous = part < 0.25f ? 0.07f : 0.022f;
        var flicker = 1 + nervous * (Mathf.Sin(_time * 11) * 0.6f + Mathf.Sin(_time * 23.7f) * 0.4f);
        _light.Radius = Mathf.MoveToward(_light.Radius, Mathf.Max(1, radius * flicker), 1100 * dt);
        _light.Energy = energy * flicker;
        var size = Mathf.Max(0.01f, _light.Radius / 256);
        _halo.Scale = new Vector2(size, size);
        _halo.Modulate = new Color(1, 0.62f, 0.26f, Shut ? 0.16f : 0.22f);
    }

    // ---------------------------------------------------------------- looks

    void Animate(float dt, float axis, bool sliding)
    {
        var name = _stun > 0 ? "hurt" : sliding ? "wall" : !IsOnFloor() ? (Velocity.Y < 60 ? "rise" : "fall")
            : _land > 0 ? "land" : Mathf.Abs(Velocity.X) > 20 ? "run" : "idle";
        if (_sprite.Animation != name) _sprite.Play(name);
        var face = sliding ? -Facing : Facing;
        _body.Scale = new Vector2(face, 1);
        _hand.Position = new Vector2(11 * face, name == "run" ? Mathf.Sin(_time * 24) * 1.2f : 0);
        _body.Modulate = _safe > 0 && Mathf.PosMod(_time, 0.14f) < 0.07f ? new Color(1, 0.5f, 0.4f, 0.55f) : Colors.White;

        // The lantern hangs from a hook and lags behind.
        _swingSpeed += (-_swing * 90 - _swingSpeed * 5 - Velocity.X * 0.11f + (Velocity.X == 0 ? 0 : Mathf.Sin(_time * 12) * 4)) * dt;
        _swing = Mathf.Clamp(_swing + _swingSpeed * dt, -0.9f, 0.9f);
        _hand.Rotation = -_swing;

        _slide.Emitting = sliding;
        _slide.Position = new Vector2(Facing * 9, 6);

        if (name == "run")
        {
            _step += dt * Mathf.Abs(Velocity.X) / Speed;
            if (_step > 0.27f) { _step = 0; Audio.PlayOnce("footstep", -15, GD.RandRange(0.85, 1.15), "SFX"); }
        }
        else _step = 0.2f;
    }
}
