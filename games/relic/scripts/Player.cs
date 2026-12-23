using Mote;
using System.Collections.Generic;

/// <summary>Runs, jumps, pushes and drags stones, throws pebbles, and finds what can be used nearby.</summary>
public partial class Player : CharacterBody3D
{
    [Signal] public delegate void HealthChangedEventHandler(int hearts);
    [Signal] public delegate void DiedEventHandler();
    [Export] public float WalkSpeed = 5;
    [Export] public float SprintSpeed = 7.6f;
    [Export] public float Acceleration = 38;
    [Export] public float JumpSpeed = 6.6f;
    [Export] public float Gravity = 18;
    [Export] public float PushSpeed = 2.4f;
    [Export] public float ThrowSpeed = 13;
    [Export] public PackedScene? Pebble;

    public bool Active;                       // off in menus and conversations
    public int Hearts = 3;
    public float Stamina = 1;
    public bool Hidden { get; private set; }
    /// <summary>In a court, where guardians do not go.</summary>
    public bool Sheltered { get; private set; }
    public bool Sprinting { get; private set; }
    public IInteract? Target { get; private set; }
    public string TargetPrompt = "";
    public Stone? Held { get; private set; }

    Vector3 _safe, _knock;
    float _coyote, _buffer, _invulnerable, _fall, _safeTime, _stun, _washed, _tired;
    bool _wasOnFloor = true;
    Figure _figure = null!;
    CameraRig _rig = null!;
    DayNight? _sky;

    public override void _Ready()
    {
        _figure = GetNode<Figure>("Figure");
        _rig = GetTree().GetFirstNodeInGroup<CameraRig>("camera_rig")!;
        _sky = GetTree().GetFirstNodeInGroup<DayNight>("sky");
        _safe = GlobalPosition;
    }

    public override void _PhysicsProcess(double delta)
    {
        var dt = (float)delta;
        var stick = Active && _stun <= 0 && _washed <= 0 ? Input.GetVector("left", "right", "forward", "back") : Vector2.Zero;
        var dir = new Vector3(stick.X, 0, stick.Y).Rotated(Vector3.Up, _rig.Yaw);
        _stun -= dt; _invulnerable -= dt; _buffer -= dt; _tired -= dt;

        Sprinting = Active && Held == null && stick.Length() > 0.3f && _tired <= 0 && Input.IsActionPressed("sprint") && Stamina > 0;
        Stamina = Mathf.Clamp(Stamina + (Sprinting ? -dt / 4.5f : dt / 3), 0, 1);
        if (Sprinting && Stamina <= 0) _tired = 1.2f;

        var onFloor = IsOnFloor();
        _coyote = onFloor ? 0.12f : _coyote - dt;
        if (Active && Input.IsActionJustPressed("jump")) _buffer = 0.12f;

        var top = Held != null ? PushSpeed : Sprinting ? SprintSpeed : WalkSpeed;
        var v = Velocity;
        var flat = v.With(y: 0).MoveToward(dir * top + _knock, (onFloor ? Acceleration : Acceleration * 0.45f) * dt);
        _knock = _knock.MoveToward(Vector3.Zero, 22 * dt);
        v = flat.With(y: v.Y - Gravity * (v.Y < 0 ? 1.25f : 1) * dt);
        if (v.Y > 0 && Active && !Input.IsActionPressed("jump") && _knock == Vector3.Zero) v.Y -= Gravity * 0.9f * dt;   // short press, low jump
        if (_buffer > 0 && _coyote > 0 && Held == null)
        {
            v.Y = JumpSpeed; _buffer = 0; _coyote = 0;
            Audio.PlayOnce(new Dictionary<string, Variant> { ["preset"] = "jump", ["volume"] = 0.25f, ["wave"] = "sine" }, -6, GD.RandRange(0.95, 1.05), "SFX");
        }
        _fall = Mathf.Min(_fall, v.Y);
        Velocity = v;
        MoveAndSlide();

        onFloor = IsOnFloor();
        if (onFloor && !_wasOnFloor && _fall < -4)
        {
            _figure.Land(-_fall / 14);
            GetNode<Particles3D>("Land").Restart();
            Audio.PlayOnce("footstep", -4, 0.75, "SFX");
        }
        if (onFloor) _fall = 0;
        _wasOnFloor = onFloor;

        DragStone(dir);
        var pushing = Held != null || PushStones(dir);
        Water(dt);
        if (dir.Length() > 0.1f && Held == null) Face(dir, 14 * dt);

        _figure.Speed = Velocity.With(y: 0).Length();
        _figure.Grounded = onFloor || _coyote > 0;
        _figure.Rise = Velocity.Y;
        _figure.Pushing = pushing;
        GetNode<Particles3D>("Dust").Emitting = onFloor && Sprinting && GlobalPosition.Y > 0.1f;
        if (_figure.Stepped) Audio.PlayOnce("footstep", GlobalPosition.Y < 0.15f ? -6 : -13, GD.RandRange(0.9, 1.15), "SFX");
        _figure.Visible = _invulnerable <= 0 || Mathf.PosMod(_invulnerable, 0.16f) < 0.1f;

        GetNode<OmniLight3D>("Lantern").LightEnergy = (_sky?.Night ?? 0) * 2.2f;
        Hidden = false;
        foreach (var t in GetTree().GetNodesInGroup<Thicket>("cover")) if (t.Covers(GlobalPosition)) { Hidden = true; break; }
        Sheltered = false;
        foreach (var c in GetTree().GetNodesInGroup<Shelter>("shelter")) if (c.Covers(GlobalPosition)) { Sheltered = true; break; }
        FindTarget();
        if (Active) Act();
    }

    void Face(Vector3 dir, float k) => _figure.Rotation = new(0, Mathf.LerpAngle(_figure.Rotation.Y, Mathf.Atan2(-dir.X, -dir.Z), Mathf.Min(k, 1)), 0);
    public Vector3 Facing => new Vector3(0, 0, -1).Rotated(Vector3.Up, _figure.Rotation.Y);

    void Act()
    {
        if (Input.IsActionJustPressed("interact") && Held == null && Target != null)
        {
            if (Target is Stone stone) { Held = stone; stone.Hold(true); }
            else { var t = Target; Face(t.Spot - GlobalPosition, 1); t.Use(this); }
        }
        if (Input.IsActionJustPressed("throw") && Held == null) Throw();
    }

    void Throw()
    {
        if (GetTree().GetNodeCountInGroup("pebbles") > 3) return;
        var p = Pebble!.Instantiate<Pebble>();
        var aim = new Vector3(0, 0, -1).Rotated(Vector3.Up, _rig.Yaw);
        p.Position = GlobalPosition + Vector3.Up * 1.3f + aim * 0.6f;
        p.LinearVelocity = aim * ThrowSpeed + Vector3.Up * (4.5f + 6 * Mathf.Clamp(_rig.Pitch + 0.24f, -0.5f, 0.8f));
        GetTree().CurrentScene.AddChild(p);
        Face(aim, 1);
        Audio.PlayOnce(new Dictionary<string, Variant> { ["wave"] = "noise", ["attack"] = 0.02f, ["decay"] = 0.16f, ["low_pass"] = 2500, ["low_pass_end"] = 500, ["volume"] = 0.35f }, 0, 1, "SFX");
    }

    void FindTarget()
    {
        if (Held != null) { TargetPrompt = "Let go"; return; }
        Target = null; TargetPrompt = "";
        var best = float.MaxValue;
        foreach (var n in GetTree().GetNodesInGroup("interact"))
        {
            if (n is not IInteract it) continue;
            var to = it.Spot - GlobalPosition;
            if (Mathf.Abs(to.Y) > 2.5f) continue;
            var d = to.With(y: 0).Length();
            if (d > it.Reach) continue;
            d -= Facing.Dot(to.With(y: 0).Normalized()) * 0.6f;
            if (d >= best) continue;
            var text = it.Prompt(this);
            if (text == "") continue;
            best = d; Target = it; TargetPrompt = text;
        }
    }

    /// <summary>The held stone moves with the player, forwards and backwards, as long as the key is down.</summary>
    void DragStone(Vector3 dir)
    {
        if (Held == null) return;
        var to = (Held.GlobalPosition - GlobalPosition).With(y: 0);
        if (!Active || !Input.IsActionPressed("interact") || to.Length() > Held.Reach + 0.5f) { Held.Hold(false); Held = null; return; }
        Face(to, 0.3f);
        Held.LinearVelocity = (dir * PushSpeed).With(y: Held.LinearVelocity.Y);
    }

    bool PushStones(Vector3 dir)
    {
        if (dir.Length() < 0.2f) return false;
        foreach (var c in GetSlideCollisions())
        {
            if (c.GetCollider() is not Stone s || c.GetNormal().Y > 0.5f || dir.Dot(-c.GetNormal()) < 0.4f) continue;
            // along the stone's own axes, so that it stays straight
            var n = -c.GetNormal();
            var axis = Mathf.Abs(n.X) > Mathf.Abs(n.Z) ? new Vector3(Mathf.Sign(n.X), 0, 0) : new Vector3(0, 0, Mathf.Sign(n.Z));
            s.LinearVelocity = (axis * PushSpeed * 0.8f).With(y: s.LinearVelocity.Y);
            return true;
        }
        return false;
    }

    void Water(float dt)
    {
        if (_washed > 0)
        {
            _washed -= dt;
            if (_washed <= 0) { GlobalPosition = _safe + Vector3.Up * 0.1f; Velocity = Vector3.Zero; }
            return;
        }
        _safeTime += dt;
        if (IsOnFloor() && GlobalPosition.Y > 0.35f && _safeTime > 0.5f) { _safeTime = 0; _safe = GlobalPosition; }
        if (GlobalPosition.Y < -0.95f)
        {
            _washed = 0.45f;
            Game.Of(this).WashedAshore();
        }
    }

    public void Hit(Vector3 from)
    {
        if (_invulnerable > 0 || Hearts <= 0) return;
        if (Held != null) { Held.Hold(false); Held = null; }
        Hearts--; _invulnerable = 1.6f; _stun = 0.35f;
        _knock = (GlobalPosition - from).With(y: 0).Normalized() * 9;
        Velocity = _knock + Vector3.Up * 4;
        GetNode<Particles3D>("Hurt").Restart();
        _rig.Camera.Shake(0.35f);
        Audio.PlayOnce("hurt", -3, 1, "SFX");
        EmitSignalHealthChanged(Hearts);
        if (Hearts <= 0) EmitSignalDied();
    }

    public void Revive(Vector3 at)
    {
        Hearts = 3; Stamina = 1; _invulnerable = 2; _knock = Velocity = Vector3.Zero; _safe = at;
        GlobalPosition = at;
        EmitSignalHealthChanged(Hearts);
    }
}
