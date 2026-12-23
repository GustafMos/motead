using Mote;

/// <summary>Third court: follows the beam of the sunstone from mirror to mirror and opens the cage when it meets the eye.</summary>
public partial class Mirrors : Node3D
{
    public bool Solved;
    public int Bounces;
    float _held;
    const float Range = 26;

    public override void _PhysicsProcess(double delta)
    {
        var from = GetNode<Node3D>("Source").GlobalPosition + Vector3.Up * 1.45f;
        var dir = new Vector3(1, 0, 0);
        Node self = GetNode("Source");
        var end = from;
        var hitEye = false;
        Bounces = 0;
        for (var i = 0; i < 5; i++)
        {
            var hit = Physics3D.Raycast(from, from + dir * Range, mask: 1 | 4 | 8, exclude: new[] { self });
            var mirror = hit?.Collider as Mirror;
            end = mirror != null ? mirror.Glass : hit?.Position ?? from + dir * Range;
            Draw(i, from, end);
            if (hit?.Collider.Name == "Receiver") hitEye = true;
            if (mirror == null) { for (var k = i + 1; k < 5; k++) GetNode<MeshInstance3D>("Beams/Beam" + k).Visible = false; break; }
            var n = mirror.Normal;
            if (Mathf.Abs(dir.Dot(n)) < 0.12f) { for (var k = i + 1; k < 5; k++) GetNode<MeshInstance3D>("Beams/Beam" + k).Visible = false; break; }   // edge on
            dir = dir.Bounce(n).With(y: 0).Normalized();
            from = end; self = mirror; Bounces++;
        }
        var sparks = GetNode<Particles3D>("Hit");
        sparks.GlobalPosition = end;
        if (Solved) return;
        _held = hitEye ? _held + (float)delta : 0;
        if (_held < 0.5f) return;
        Solved = true;
        GetNode<MeshInstance3D>("Receiver/Eye").Material = "materials/gold.json";
        GetNode<AnimatableBody3D>("Cage").Tween("position", new Vector3(-1, -2.75f, 2), 1.8, Ease.InOutCubic);
        Game.Of(this).Solved("mirrors", GetNode<Node3D>("Cage").GlobalPosition);
    }

    void Draw(int i, Vector3 a, Vector3 b)
    {
        var m = GetNode<MeshInstance3D>("Beams/Beam" + i);
        var d = b - a;
        m.Visible = d.Length() > 0.05f;
        if (!m.Visible) return;
        m.GlobalPosition = (a + b) / 2;
        m.Quaternion = new Quaternion(Vector3.Up, d.Normalized());
        m.Scale = new(1, Mathf.Max(0.01f, d.Length() - 0.12f), 1);
    }
}
