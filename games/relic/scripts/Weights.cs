using Mote;

/// <summary>First court: every plate wants exactly its number of dots. Then the gate opens for good.</summary>
public partial class Weights : Node3D
{
    public bool Solved;
    float _held;

    public override void _Ready() => GetNode<Lever>("ResetLever").Pulled += OnReset;

    void OnReset(bool on)
    {
        if (Solved) return;
        foreach (var s in GetChildren<Stone>()) s.Return();
    }

    public override void _PhysicsProcess(double delta)
    {
        if (Solved) return;
        var right = true;
        foreach (var p in GetChildren<Plate>()) right &= p.Right;
        _held = right ? _held + (float)delta : 0;
        if (_held < 0.5f) return;
        Solved = true;
        GetNode<AnimatableBody3D>("Gate").Tween("position", new Vector3(0, 4.3f, -5.3f), 1.8, Ease.InOutCubic);
        Game.Of(this).Solved("weights", GetNode<Node3D>("Gate").GlobalPosition);
    }
}
