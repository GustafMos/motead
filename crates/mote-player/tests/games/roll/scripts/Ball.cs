using System.Collections.Generic;
using Mote;

public partial class Ball : RigidBody3D
{
    [Export] public float Force = 9;
    readonly HashSet<string> _pushed = new();

    public override void _Ready()
    {
        ContactMonitor = true;
        BodyEntered += OnBodyEntered;
    }

    public override void _PhysicsProcess(double delta)
    {
        var m = Input.GetVector("left", "right", "forward", "back");
        var yaw = GetNode<Follow>("../Camera").Yaw;
        var dir = new Vector3(m.X * Mathf.Cos(yaw) + m.Y * Mathf.Sin(yaw), 0, m.Y * Mathf.Cos(yaw) - m.X * Mathf.Sin(yaw));
        ApplyForce(dir * Force);
    }

    void OnBodyEntered(Node body)
    {
        if (body is not RigidBody3D || !_pushed.Add(body.Name)) return;
        Audio.PlayOnce("hit");
        GetNode<UILayer>("../Hud").SetData("pushed", _pushed.Count);
    }
}
