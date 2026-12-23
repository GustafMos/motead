using Mote;

/// <summary>Holy ground: guardians neither enter it nor see who stands on it. A box around the node.</summary>
public partial class Shelter : Node3D
{
    [Export] public Vector2 HalfSize = new(9, 8);
    public bool Covers(Vector3 p) => Mathf.Abs(p.X - GlobalPosition.X) < HalfSize.X && Mathf.Abs(p.Z - GlobalPosition.Z) < HalfSize.Y;
}
