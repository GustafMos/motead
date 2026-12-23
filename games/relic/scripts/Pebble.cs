using Mote;

/// <summary>A thrown pebble. Where it lands, guardians hear it and go to look.</summary>
public partial class Pebble : RigidBody3D
{
    [Export] public float Loudness = 17;
    bool _landed;

    public void OnLanded(Node3D body)
    {
        if (_landed) return;
        _landed = true;
        var p = GetNode<Particles3D>("Puff");
        p.Restart();
        Audio.PlayOnce("footstep", 2, 1.7, "SFX");
        foreach (var g in GetTree().GetNodesInGroup<Guardian>("guardians"))
            if (g.GlobalPosition.DistanceTo(GlobalPosition) < Loudness) g.Hear(GlobalPosition);
        After(2.5, QueueFree);
    }
}
