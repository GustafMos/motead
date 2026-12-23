using Mote;

/// <summary>Rests in its cradle until somebody shoves it.</summary>
public partial class Boulder : RigidBody3D, IInteract
{
    public bool Rolling, Broken;
    Vector3 _start;
    float _still, _time;

    public Vector3 Spot => GlobalPosition;
    public float Reach => 2.3f;
    public string Prompt(Player p) => Rolling || Broken ? "" : p.GlobalPosition.Z > GlobalPosition.Z - 0.2f ? "" : "Shove the boulder";

    public override void _Ready() => _start = GlobalPosition;

    public void Use(Player p)
    {
        Rolling = true; Freeze = false; _still = _time = 0;
        ApplyImpulse(new Vector3(0, 0, 1) * Mass * 2.2f);
        GetNode<AudioStreamPlayer3D>("Rumble").Play();
        Audio.PlayOnce("hit", -6, 0.6, "SFX");
    }

    public override void _PhysicsProcess(double delta)
    {
        if (!Rolling) return;
        var speed = LinearVelocity.Length();
        _time += (float)delta;
        _still = speed < 0.55f ? _still + (float)delta : 0;
        GetNode<AudioStreamPlayer3D>("Rumble").VolumeDb = speed < 0.2f ? -60 : Mathf.Clamp(-22 + speed * 2.6f, -22, 2);
        // the dust stays below the turning ball
        var dust = GetNode<Particles3D>("Dust");
        dust.Emitting = speed > 2;
        dust.Position = ToLocal(GlobalPosition + Vector3.Down * 0.9f);
        foreach (var g in GetTree().GetNodesInGroup<Player>("player"))
            if (speed > 2.5f && g.GlobalPosition.DistanceTo(GlobalPosition + Vector3.Down * 0.8f) < 1.7f) g.Hit(GlobalPosition);
        if (_still > 1.2f || _time > 16) Back();
    }

    /// <summary>Missed: it is lifted home.</summary>
    public void Back()
    {
        Rolling = false; Freeze = true;
        LinearVelocity = AngularVelocity = Vector3.Zero;
        GlobalPosition = _start; Quaternion = Quaternion.Identity;
        Scale = Vector3.One;
        GetNode<AudioStreamPlayer3D>("Rumble").Stop(0.2f);
        GetNode<Particles3D>("Dust").Emitting = false;
        Audio.PlayOnce("power_down", -10, 0.8, "SFX");
        Game.Of(this).Toast("The boulder is back in its cradle");
    }

    public void Break()
    {
        Broken = true; Rolling = false;
        GetNode<AudioStreamPlayer3D>("Rumble").Stop(0.3f);
        GetNode<Particles3D>("Dust").Emitting = false;
        // it breaks with the wall, so the way to the relic is free
        Freeze = true; CollisionLayer = 0; CollisionMask = 0;
        GetNode<Node3D>("Mesh").Visible = false;
    }
}
