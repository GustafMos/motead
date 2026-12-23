using Mote;

/// <summary>Orbits the player: mouse and right stick turn it, the spring arm keeps it out of walls. On the title screen it circles the island.</summary>
public partial class CameraRig : Node3D
{
    [Export] public float Distance = 5.2f;
    [Export] public float StickSpeed = 2.8f;
    [Export] public Vector3 LookOffset = new(0, 1.55f, 0);
    public float Yaw, Pitch = -0.24f;
    public float Sensitivity = 0.0025f;
    public bool InvertY;
    public bool Cinematic = true;
    float _orbit = 0.5f;
    Player _player = null!;
    SpringArm3D _arm = null!;

    public Camera3D Camera => GetNode<Camera3D>("Arm/Camera");

    public override void _Ready()
    {
        _player = GetTree().GetFirstNodeInGroup<Player>("player")!;
        _arm = GetNode<SpringArm3D>("Arm");
        Place(1);
    }

    public void Snap() => Place(1);

    public override void _Process(double delta)
    {
        if (Cinematic) { _orbit += (float)delta * 0.05f; Place(1); return; }
        if (_player.Active)
        {
            var m = Input.MouseMotion * Sensitivity;
            var stick = Input.GetVector("look_left", "look_right", "look_up", "look_down") * StickSpeed * (float)delta;
            var flip = InvertY ? -1 : 1;
            Yaw = Mathf.PosMod(Yaw - m.X - stick.X + Mathf.Pi, Mathf.Tau) - Mathf.Pi;
            Pitch = Mathf.Clamp(Pitch - (m.Y + stick.Y) * flip, -1.25f, 0.5f);
        }
        Place(Mathf.Damp(16, delta));
    }

    void Place(float k)
    {
        if (Cinematic)
        {
            _arm.SpringLength = 0.01f;
            var a = _orbit;
            Position = new(Mathf.Sin(a) * 74, 19 + 3 * Mathf.Sin(a * 2), Mathf.Cos(a) * 74);
            // the island stands to the right of the title
            var look = new Vector3(0, 7, -4) + new Vector3(-Mathf.Cos(a), 0, Mathf.Sin(a)) * 24;
            LookAt(look);
            return;
        }
        _arm.SpringLength = Distance;
        Position = Position.Lerp(_player.GlobalPosition + LookOffset, k);
        Rotation = new(Pitch, Yaw, 0);
    }
}
