using Mote;

/// <summary>Walks and jumps in the directions of the screen; the camera follows.</summary>
public partial class Player : CharacterBody3D
{
    [Export] public float Speed = 5;
    [Export] public float Acceleration = 40;
    [Export] public float JumpSpeed = 7;
    [Export] public float Gravity = 18;
    [Export] public Vector3 CameraOffset = new(0, 5, 8);

    public override void _PhysicsProcess(double delta)
    {
        var dt = (float)delta;
        var stick = Input.GetVector("left", "right", "forward", "back");
        var v = Velocity;
        v.X = Mathf.MoveToward(v.X, stick.X * Speed, Acceleration * dt);
        v.Z = Mathf.MoveToward(v.Z, stick.Y * Speed, Acceleration * dt);
        v.Y -= Gravity * dt;
        if (IsOnFloor() && Input.IsActionJustPressed("jump")) v.Y = JumpSpeed;
        Velocity = v;
        MoveAndSlide();

        if (stick != Vector2.Zero)
        {
            var body = GetNode<Node3D>("Body");
            var r = body.Rotation;
            r.Y = Mathf.LerpAngle(r.Y, Mathf.Atan2(-stick.X, -stick.Y), 12 * dt);
            body.Rotation = r;
        }
        var camera = GetNode<Camera3D>("../Camera");
        camera.Position = camera.Position.Lerp(Position + CameraOffset, 6 * dt);
    }
}
