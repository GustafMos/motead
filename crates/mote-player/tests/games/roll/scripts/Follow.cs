using Mote;

/// <summary>Camera that circles its target; the look button captures the mouse.</summary>
public partial class Follow : Camera3D
{
    [Export] public Node3D? Target;
    public float Yaw;
    float _pitch = -0.4f;

    public override void _Process(double delta)
    {
        if (Input.IsActionJustPressed("look"))
            Input.MouseMode = Input.MouseMode == Input.MouseModeEnum.Captured ? Input.MouseModeEnum.Visible : Input.MouseModeEnum.Captured;
        if (Input.MouseMode == Input.MouseModeEnum.Captured)
        {
            Yaw -= Input.MouseMotion.X * 0.004f;
            _pitch = Mathf.Clamp(_pitch - Input.MouseMotion.Y * 0.004f, -1.3f, 0.2f);
        }
        var back = new Vector3(Mathf.Sin(Yaw) * Mathf.Cos(_pitch), -Mathf.Sin(_pitch), Mathf.Cos(Yaw) * Mathf.Cos(_pitch));
        Position = Target!.Position + back * 6 + new Vector3(0, 0.6f, 0);
        LookAt(Target.Position + new Vector3(0, 0.6f, 0));
    }
}
