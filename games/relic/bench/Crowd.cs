using Mote;
using System.Collections.Generic;

/// <summary>Makes a crowd and keeps the grid that its members use to find their neighbours.</summary>
public partial class Crowd : Node3D
{
    [Export] public int Count = 1000;
    /// <summary>`node`: one MeshInstance3D each, moved by its script. `body`: a CharacterBody3D with shape, mesh and MoveAndSlide.</summary>
    [Export] public string Kind = "node";
    [Export] public float HalfSize = 60;
    [NotSaved] readonly Dictionary<int, List<Vector3>> _grid = new();
    static readonly string[] Colors = { "#2f8f8a", "#ef8a3c", "#a5483f", "#f0d9a0", "#5f8446" };

    public override void _Ready()
    {
        for (var i = 0; i < Count; i++)
        {
            var at = new Vector3((float)GD.RandRange(-HalfSize, HalfSize), 0, (float)GD.RandRange(-HalfSize, HalfSize));
            var skin = new Dictionary<string, Variant> { ["albedo"] = Colors[i % Colors.Length] };
            if (Kind == "node")
                AddChild(new CrowdWalker { Mesh = MeshInstance3D.MeshEnum.Capsule, Segments = 8, Size = new(0.7f, 1.7f, 0.7f), Material = skin, Position = at + Vector3.Up * 0.85f });
            else
            {
                var b = new CrowdBody { Position = at + Vector3.Up * 0.86f };
                b.AddChild(new CollisionShape3D { Shape = CollisionShape3D.ShapeEnum.Capsule, Radius = 0.35f, Height = 1.7f });
                b.AddChild(new MeshInstance3D { Mesh = MeshInstance3D.MeshEnum.Capsule, Segments = 8, Size = new(0.7f, 1.7f, 0.7f), Material = skin });
                AddChild(b);
            }
        }
    }

    static int Cell(float x, float z) => (int)Mathf.Floor(x / 2) * 4096 + (int)Mathf.Floor(z / 2);

    public override void _PhysicsProcess(double delta)
    {
        foreach (var l in _grid.Values) l.Clear();
        foreach (var n in GetChildren<Node3D>())
        {
            var p = n.Position;
            var c = Cell(p.X, p.Z);
            if (!_grid.TryGetValue(c, out var l)) _grid[c] = l = new();
            l.Add(p);
        }
    }

    /// <summary>Direction away from everybody within 1.6 m.</summary>
    public Vector3 Avoid(Vector3 p)
    {
        var push = Vector3.Zero;
        for (var i = -1; i <= 1; i++) for (var j = -1; j <= 1; j++)
        {
            if (!_grid.TryGetValue(Cell(p.X + i * 2, p.Z + j * 2), out var l)) continue;
            foreach (var q in l)
            {
                var d = (p - q).With(y: 0);
                var n = d.LengthSquared();
                if (n is > 0.0001f and < 2.56f) push += d * (1 / n - 0.39f);
            }
        }
        return push;
    }

    public Vector3 Goal() => new((float)GD.RandRange(-HalfSize, HalfSize), 0, (float)GD.RandRange(-HalfSize, HalfSize));
}

/// <summary>One node, one script: walks to random goals and keeps its distance.</summary>
public partial class CrowdWalker : MeshInstance3D
{
    Vector3 _goal, _v;
    Crowd _crowd = null!;
    public override void _Ready() { _crowd = GetParent<Crowd>(); _goal = _crowd.Goal(); }

    public override void _PhysicsProcess(double delta)
    {
        var p = Position;
        var to = (_goal - p).With(y: 0);
        if (to.Length() < 1) _goal = _crowd.Goal();
        _v = _v.Lerp((to.Normalized() * 2 + _crowd.Avoid(p) * 2).LimitLength(3), 0.15f);
        Position = p + _v * (float)delta;
        Rotation = new(0, Mathf.Atan2(-_v.X, -_v.Z), 0);
    }
}

/// <summary>The same walk with a physics body.</summary>
public partial class CrowdBody : CharacterBody3D
{
    Vector3 _goal;
    Crowd _crowd = null!;
    public override void _Ready() { _crowd = GetParent<Crowd>(); _goal = _crowd.Goal(); }

    public override void _PhysicsProcess(double delta)
    {
        var p = Position;
        var to = (_goal - p).With(y: 0);
        if (to.Length() < 1) _goal = _crowd.Goal();
        var v = Velocity.Lerp((to.Normalized() * 2 + _crowd.Avoid(p) * 2).LimitLength(3), 0.15f);
        Velocity = v.With(y: Velocity.Y - 9.8f * (float)delta);
        MoveAndSlide();
        Rotation = new(0, Mathf.Atan2(-v.X, -v.Z), 0);
    }
}
