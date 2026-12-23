using Mote;
using System.Collections.Generic;

/// <summary>A walking statue. Patrols, looks at noises, chases who it sees, and loses who breaks its line of sight.</summary>
public partial class Guardian : CharacterBody3D
{
    public enum Mood { Patrol, Curious, Chase, Strike, Search }

    /// <summary>Corners of the patrol as `x,z x,z ...`, in the world.</summary>
    [Export] public string Route = "";
    [Export] public float PatrolSpeed = 1.7f;
    [Export] public float ChaseSpeed = 5.7f;
    [Export] public float SightRange = 15;
    [Export] public float SightAngle = 52;
    [Export] public float LeashRange = 34;

    public Mood State = Mood.Patrol;
    /// <summary>0: has not noticed anyone, 1: sure.</summary>
    public float Alarm;
    public bool SeesPlayer { get; private set; }

    readonly List<Vector3> _route = new();
    Vector3 _home, _goal, _lastSeen;
    int _corner;
    float _wait, _strike, _phase, _lost, _look, _blend, _stuck;
    bool _struck, _hot;
    Player _player = null!;
    NavigationAgent3D _agent = null!;
    Node3D _body = null!, _head = null!, _armL = null!, _armR = null!, _legL = null!, _legR = null!;
    DayNight? _sky;

    public override void _Ready()
    {
        _player = GetTree().GetFirstNodeInGroup<Player>("player")!;
        _sky = GetTree().GetFirstNodeInGroup<DayNight>("sky");
        _agent = GetNode<NavigationAgent3D>("Agent");
        _body = GetNode<Node3D>("Body"); _head = _body.GetNode<Node3D>("Head");
        _armL = _body.GetNode<Node3D>("ArmL"); _armR = _body.GetNode<Node3D>("ArmR"); _legL = _body.GetNode<Node3D>("LegL"); _legR = _body.GetNode<Node3D>("LegR");
        _home = GlobalPosition;
        foreach (var part in Route.Split(' ', System.StringSplitOptions.RemoveEmptyEntries))
        {
            var xz = part.Split(',');
            _route.Add(new(float.Parse(xz[0], System.Globalization.CultureInfo.InvariantCulture), _home.Y, float.Parse(xz[1], System.Globalization.CultureInfo.InvariantCulture)));
        }
        _goal = GlobalPosition;
    }

    public void Hear(Vector3 at)
    {
        if (State is Mood.Chase or Mood.Strike) return;
        if (State == Mood.Patrol) Voice(1.3f);
        State = Mood.Curious; _goal = at; _wait = 0; _look = 0;
    }

    void Voice(float pitch)
    {
        var v = GetNode<AudioStreamPlayer3D>("Voice");
        v.PitchScale = pitch; v.Play();
    }

    bool CanSee()
    {
        if (_player.Hearts <= 0 || !_player.Active || _player.Sheltered) return false;
        var eye = GlobalPosition + Vector3.Up * 2.2f;
        var chest = _player.GlobalPosition + Vector3.Up * 1.1f;
        var to = chest - eye;
        var d = to.Length();
        if (_player.Hidden && d > 2.6f) return false;
        if (d > SightRange * Mathf.Lerp(1, 0.75f, _sky?.Night ?? 0)) return false;
        if (d > 2.2f && Mathf.RadToDeg(Forward.AngleTo(to.With(y: 0))) > SightAngle) return false;
        return Physics3D.Raycast(eye, chest, mask: 1 | 4) is null;       // world and stones
    }

    public Vector3 Forward => new Vector3(0, 0, -1).Rotated(Vector3.Up, Rotation.Y);

    public override void _PhysicsProcess(double delta)
    {
        var dt = (float)delta;
        SeesPlayer = CanSee();
        var distance = GlobalPosition.DistanceTo(_player.GlobalPosition);
        if (SeesPlayer) { Alarm = Mathf.Min(1, Alarm + dt * Mathf.Remap(Mathf.Clamp(distance, 3, SightRange), 3, SightRange, 4.5f, 0.9f)); _lastSeen = _player.GlobalPosition; _lost = 0; }
        else { Alarm = Mathf.Max(0, Alarm - dt * (State == Mood.Chase ? 0 : 0.35f)); _lost += dt; }
        if (_player.Active && _player.Sprinting && !_player.Sheltered && distance < 6.5f && State == Mood.Patrol && !_player.Hidden) Hear(_player.GlobalPosition);

        float speed = 0;
        switch (State)
        {
            case Mood.Patrol:
                if (Alarm > 0.35f) { State = Mood.Curious; _goal = _lastSeen; _wait = 0; _look = 0; Voice(1.25f); break; }
                if (_route.Count == 0) break;
                if (Arrived(_route[_corner], 1.4f)) { _wait += dt; if (_wait > 1.6f) { _wait = 0; _corner = (_corner + 1) % _route.Count; } }
                else { _goal = _route[_corner]; speed = PatrolSpeed; }
                break;
            case Mood.Curious:
            case Mood.Search:
                if (Alarm >= 1) { StartChase(); break; }
                if (SeesPlayer) _goal = _lastSeen;
                if (!Arrived(_goal, 1.6f) && _stuck < 1.2f) speed = State == Mood.Search ? ChaseSpeed * 0.7f : PatrolSpeed * 1.7f;
                else { _look += dt; if (_look > 3.2f) { State = Mood.Patrol; _look = 0; _stuck = 0; } }
                break;
            case Mood.Chase:
                if (_player.Sheltered) { State = Mood.Patrol; Alarm = 0; Voice(1.5f); break; }
                _goal = _lastSeen;
                speed = ChaseSpeed;
                if (SeesPlayer && distance < 2.1f) { State = Mood.Strike; _strike = 0; _struck = false; Voice(0.8f); break; }
                if (_lost > 1.6f || GlobalPosition.DistanceTo(_home) > LeashRange) { State = Mood.Search; Alarm = 0.5f; _look = 0; if (GlobalPosition.DistanceTo(_home) > LeashRange) { State = Mood.Patrol; Alarm = 0; } }
                break;
            case Mood.Strike:
                _strike += dt;
                if (!_struck && _strike > 0.42f)
                {
                    _struck = true;
                    GetNode<Particles3D>("Slam").Restart();
                    Audio.PlayOnce(new Dictionary<string, Variant> { ["preset"] = "explosion", ["volume"] = 0.35f, ["decay"] = 0.35f }, -6, 0.8, "SFX");
                    if (distance < 6) GetTree().GetFirstNodeInGroup<CameraRig>("camera_rig")!.Camera.Shake(0.12f);
                    var to = (_player.GlobalPosition - GlobalPosition).With(y: 0);
                    if (to.Length() < 2.5f && Mathf.Abs(_player.GlobalPosition.Y - GlobalPosition.Y) < 1.6f && Forward.AngleTo(to) < 1.2f) _player.Hit(GlobalPosition);
                }
                if (_strike > 1.25f) State = _player.Hearts > 0 ? Mood.Chase : Mood.Patrol;
                break;
        }
        Move(speed, dt);
        Animate(speed, dt);

        var sign = GetNode<Label3D>("Sign");
        sign.Text = State switch { Mood.Chase or Mood.Strike => "!", Mood.Curious or Mood.Search => "?", _ => Alarm > 0.1f ? "?" : "" };
        sign.Modulate = State is Mood.Chase or Mood.Strike ? "#ff5a3c" : "#ffd24a";
    }

    void StartChase() { State = Mood.Chase; _lost = 0; Voice(1); Audio.PlayOnce("bell", -12, 0.5, "SFX"); }

    bool Arrived(Vector3 p, float r) => (p - GlobalPosition).With(y: 0).Length() < r;

    void Move(float speed, float dt)
    {
        var want = Vector3.Zero;
        if (speed > 0)
        {
            // the search costs time, so a goal that moves a little keeps its path
            if (_agent.TargetPosition.DistanceTo(_goal) > (State == Mood.Chase ? 1.2f : 0.3f)) _agent.TargetPosition = _goal;
            var next = _agent.GetNextPosition();
            var to = (next - GlobalPosition).With(y: 0);
            if (to.Length() < 0.2f) to = (_goal - GlobalPosition).With(y: 0);
            want = to.Normalized() * speed;
        }
        else if (State == Mood.Strike && !_struck) Turn(_player.GlobalPosition - GlobalPosition, 6 * dt);
        var flat = Velocity.With(y: 0).MoveToward(want, 14 * dt);
        if (flat.Length() > 0.3f) Turn(flat, (State == Mood.Chase ? 7 : 3.5f) * dt);
        Velocity = flat.With(y: IsOnFloor() ? -1 : Velocity.Y - 18 * dt);
        var before = GlobalPosition;
        MoveAndSlide();
        _stuck = speed > 0 && before.DistanceTo(GlobalPosition) < speed * dt * 0.2f ? _stuck + dt : Mathf.Max(0, _stuck - dt);
        if (_stuck > 2.5f && State == Mood.Patrol && _route.Count > 0) { _stuck = 0; _corner = (_corner + 1) % _route.Count; }
    }

    void Turn(Vector3 dir, float k)
    {
        if (dir.With(y: 0).Length() < 0.05f) return;
        Rotation = new(0, Mathf.LerpAngle(Rotation.Y, Mathf.Atan2(-dir.X, -dir.Z), Mathf.Min(k, 1)), 0);
    }

    void Animate(float speed, float dt)
    {
        var v = Velocity.With(y: 0).Length();
        _blend = Mathf.Lerp(_blend, Mathf.Clamp(v / 3, 0, 1), Mathf.Damp(8, dt));
        var before = _phase;
        _phase = Mathf.PosMod(_phase + dt * (1.2f + v * 1.25f), Mathf.Tau);
        var s = Mathf.Sin(_phase);
        if (v > 0.5f && (before < Mathf.Pi) != (_phase < Mathf.Pi)) { var st = GetNode<AudioStreamPlayer3D>("Step"); st.PitchScale = (float)GD.RandRange(0.85, 1.1); st.Play(); }
        _legL.Rotation = new(s * 0.6f * _blend, 0, 0); _legR.Rotation = new(-s * 0.6f * _blend, 0, 0);
        var raise = State == Mood.Strike ? (_strike < 0.42f ? Mathf.SmoothStep(0, 0.34f, _strike) * 2.7f : Mathf.Lerp(0.5f, 0, Mathf.Clamp((_strike - 0.5f) / 0.5f, 0, 1))) : 0;
        var reach = State == Mood.Chase ? 0.5f : 0;
        _armL.Rotation = new(-s * 0.45f * _blend + raise + reach, 0, -0.06f); _armR.Rotation = new(s * 0.45f * _blend + raise + reach, 0, 0.06f);
        _body.Position = new(0, 1.15f + Mathf.Abs(Mathf.Cos(_phase)) * 0.09f * _blend, 0);
        _body.Rotation = new(-0.12f * _blend - (State == Mood.Strike && _struck ? 0.35f * Mathf.Clamp(1.25f - _strike, 0, 1) : 0), 0, s * 0.05f * _blend);
        var scan = State is Mood.Curious or Mood.Search && speed == 0 ? Mathf.Sin(_look * 2.6f) * 0.9f : State == Mood.Patrol ? Mathf.Sin(_phase * 0.5f) * 0.12f : 0;
        _head.Rotation = new(0, Mathf.LerpAngle(_head.Rotation.Y, scan, Mathf.Damp(6, dt)), 0);
        var gaze = GetNode<SpotLight3D>("Body/Head/Gaze");
        var hot = State is Mood.Chase or Mood.Strike;
        if (hot != _hot)
        {
            _hot = hot;
            foreach (var part in new[] { "Rune", "Head/Eye", "ArmL/Band", "ArmR/Band" }) _body.GetNode<MeshInstance3D>(part).Material = hot ? "materials/rune_hot.json" : "materials/rune.json";
        }
        gaze.LightColor = new Color("#7ff4ff").Lerp("#ff5a3c", hot ? 1 : Alarm);
        gaze.LightEnergy = 4 + 8 * (_sky?.Night ?? 0);
    }
}
