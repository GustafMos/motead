using Mote;

/// <summary>Runs and jumps. Jumping still works shortly after leaving a ledge, and when the button came a little early.</summary>
public partial class Player : CharacterBody2D
{
    [Export] public float Speed = 320;
    [Export] public float Acceleration = 2600;
    [Export] public float JumpSpeed = 620;
    [Export] public float Gravity = 1500;
    [Export] public float Forgiveness = 0.1f;

    float _sinceFloor = 1, _sinceJump = 1;

    public override void _PhysicsProcess(double delta)
    {
        var dt = (float)delta;
        var v = Velocity;
        v.X = Mathf.MoveToward(v.X, Input.GetAxis("left", "right") * Speed, Acceleration * dt);
        v.Y += Gravity * dt;

        _sinceFloor = IsOnFloor() ? 0 : _sinceFloor + dt;
        _sinceJump = Input.IsActionJustPressed("jump") ? 0 : _sinceJump + dt;
        if (_sinceFloor < Forgiveness && _sinceJump < Forgiveness)
        {
            v.Y = -JumpSpeed;
            _sinceFloor = _sinceJump = 1;
        }
        // Letting go early makes a lower jump.
        if (Input.IsActionJustReleased("jump") && v.Y < 0) v.Y *= 0.5f;

        Velocity = v;
        MoveAndSlide();
    }
}
