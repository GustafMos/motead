using Mote;

public partial class Player : CharacterBody2D
{
    [Export] public float Speed = 150;
    [Export] public float Jump = 420;

    public override void _PhysicsProcess(double delta)
    {
        var v = Velocity;
        v.X = Input.GetAxis("left", "right") * Speed;
        v.Y += 980 * (float)delta;
        if (IsOnFloor() && Input.IsActionJustPressed("jump"))
        {
            v.Y = -Jump;
            Audio.PlayOnce("jump");
        }
        Velocity = v;
        MoveAndSlide();
        if (v.X != 0) GetNode<Sprite2D>("Body").FlipH = v.X < 0;
    }
}
