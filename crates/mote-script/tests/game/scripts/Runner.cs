using Godot;

/// <summary>A platformer character, written as in Godot.</summary>
public partial class Runner : CharacterBody2D
{
    [Export] public float Speed = 200, JumpVelocity = -300;
    public int Coins;
    public float Highest;
    public string Below = "";
    public Vector2 Struck;

    public override void _Ready()
    {
        foreach (var coin in GetTree().GetNodesInGroup<Area2D>("coins")) coin.BodyEntered += OnCoin;
        Highest = Position.Y;
    }
    void OnCoin(Node2D body) { if (body == this) Coins++; }

    public override void _PhysicsProcess(double delta)
    {
        var v = Velocity;
        if (!IsOnFloor()) v += GetGravity() * (float)delta;
        if (Input.IsActionJustPressed("jump") && IsOnFloor()) v.Y = JumpVelocity;
        v.X = Input.GetAxis("left", "right") * Speed;
        Velocity = v;
        MoveAndSlide();
        Highest = Mathf.Min(Highest, Position.Y);
        if (Physics2D.Raycast(GlobalPosition, GlobalPosition + Vector2.Down * 100, exclude: [this]) is { } hit) Below = hit.Collider.Name;
        if (GetSlideCollisions() is [var first, ..]) Struck = first.GetNormal();
    }
    public int Around() => Physics2D.ShapeOverlap("circle", GlobalPosition, new Vector2(80, 0), exclude: [this]).Count;
}
