using Mote;

/// <summary>Tall reeds. Guardians do not see who stands inside.</summary>
public partial class Thicket : Node3D
{
    [Export] public float Radius = 3;
    public bool Covers(Vector3 p) => (p - GlobalPosition).With(y: 0).Length() < Radius;
}
