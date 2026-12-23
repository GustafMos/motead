using Mote;

/// <summary>Moves the limbs of a person made of simple meshes: walk, run, jump, push, talk, breathe.</summary>
public partial class Figure : Node3D
{
    public float Speed;
    public bool Grounded = true, Pushing, Talking;
    public float Rise;
    float _phase, _run, _air, _push, _talk, _time, _squash;
    Node3D _hips = null!, _torso = null!, _head = null!, _armL = null!, _armR = null!, _foreL = null!, _foreR = null!, _legL = null!, _legR = null!, _shinL = null!, _shinR = null!;
    Node3D? _cape, _tail;
    float _hipY;

    /// <summary>True for one tick when a foot meets the ground.</summary>
    public bool Stepped { get; private set; }

    public override void _Ready()
    {
        _hips = GetNode<Node3D>("Hips"); _torso = _hips.GetNode<Node3D>("Torso"); _head = _torso.GetNode<Node3D>("Head");
        _armL = _torso.GetNode<Node3D>("ArmL"); _armR = _torso.GetNode<Node3D>("ArmR"); _foreL = _armL.GetNode<Node3D>("Fore"); _foreR = _armR.GetNode<Node3D>("Fore");
        _legL = _hips.GetNode<Node3D>("LegL"); _legR = _hips.GetNode<Node3D>("LegR"); _shinL = _legL.GetNode<Node3D>("Shin"); _shinR = _legR.GetNode<Node3D>("Shin");
        _cape = _torso.GetNodeOrNull<Node3D>("Cape"); _tail = _torso.GetNodeOrNull<Node3D>("ScarfTail");
        _hipY = _hips.Position.Y;
    }

    public void Land(float strength) => _squash = Mathf.Clamp(strength, 0, 1);

    public override void _Process(double delta)
    {
        var dt = (float)delta;
        _time += dt;
        _run = Mathf.Lerp(_run, Mathf.Clamp(Speed / 7.5f, 0, 1), Mathf.Damp(12, delta));
        _air = Mathf.Lerp(_air, Grounded ? 0 : 1, Mathf.Damp(14, delta));
        _push = Mathf.Lerp(_push, Pushing ? 1 : 0, Mathf.Damp(10, delta));
        _talk = Mathf.Lerp(_talk, Talking ? 1 : 0, Mathf.Damp(6, delta));
        _squash = Mathf.MoveToward(_squash, 0, dt * 4);
        var before = _phase;
        _phase = Mathf.PosMod(_phase + dt * Mathf.Lerp(5, 13.5f, _run) * (Speed > 0.2f ? 1 : 0), Mathf.Tau);
        Stepped = Grounded && Speed > 0.5f && (before < Mathf.Pi) != (_phase < Mathf.Pi);

        var moving = Mathf.Clamp(Speed / 2, 0, 1) * (1 - _air);
        var s = Mathf.Sin(_phase);
        var swing = Mathf.Lerp(0.45f, 1.0f, _run) * moving;
        var breath = Mathf.Sin(_time * 2.1f) * (1 - moving);

        _legL.Rotation = new(s * swing + _air * 0.75f, 0, 0);
        _legR.Rotation = new(-s * swing - _air * 0.25f, 0, 0);
        _shinL.Rotation = new(-(0.15f + Mathf.Max(0, -Mathf.Cos(_phase)) * 1.5f * swing + _air * 1.1f + _squash), 0, 0);
        _shinR.Rotation = new(-(0.15f + Mathf.Max(0, Mathf.Cos(_phase)) * 1.5f * swing + _air * 0.7f + _squash), 0, 0);

        var arm = swing * 0.9f;
        var wave = Mathf.Sin(_time * 5.3f) * 0.25f + Mathf.Sin(_time * 3.1f) * 0.2f;
        _armL.Rotation = new(Mathf.Lerp(-s * arm + breath * 0.03f, 1.45f, _push) + _air * 0.5f, 0, -0.12f - _air * 0.9f);
        _armR.Rotation = new(Mathf.Lerp(s * arm + breath * 0.03f, 1.45f, _push) + _air * 0.5f + _talk * (0.9f + wave), 0, 0.12f + _air * 0.9f);
        _foreL.Rotation = new(Mathf.Lerp(0.25f + _run * 1.1f, 0.15f, _push), 0, 0);
        _foreR.Rotation = new(Mathf.Lerp(0.25f + _run * 1.1f, 0.15f, _push) + _talk * 0.7f, 0, 0);

        var bob = Mathf.Abs(Mathf.Cos(_phase)) * 0.06f * moving;
        _hips.Position = new(0, _hipY + bob + breath * 0.006f - _squash * 0.16f - _push * 0.06f, 0);
        _hips.Rotation = new(-(_run * 0.2f + _push * 0.38f), s * 0.12f * swing, 0);
        _torso.Rotation = new(breath * 0.015f, -s * 0.2f * swing, 0);
        _head.Rotation = new(_run * 0.16f + _push * 0.3f + _talk * Mathf.Sin(_time * 4.2f) * 0.07f - _air * Mathf.Clamp(-Rise, -6, 6) * 0.02f, _talk * Mathf.Sin(_time * 1.7f) * 0.12f, 0);
        var flutter = 0.14f + _run * 0.75f + _air * 0.5f + Mathf.Sin(_time * 7) * 0.05f * (0.4f + _run);
        if (_cape != null) _cape.Rotation = new(flutter, 0, 0);
        if (_tail != null) _tail.Rotation = new(flutter + 0.2f, 0, Mathf.Sin(_time * 6) * 0.15f);
    }
}
