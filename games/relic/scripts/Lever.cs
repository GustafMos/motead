using Mote;

/// <summary>A lever: turns a vane of the boulder run, or brings the stones of the weights court back.</summary>
public partial class Lever : StaticBody3D, IInteract
{
    [Signal] public delegate void PulledEventHandler(bool on);
    [Export] public new string Prompt = "Pull the lever";
    [Export] public string Kind = "vane";
    [Export] public Node3D? Target;
    /// <summary>Angle of the target when off and on, in degrees.</summary>
    [Export] public Vector2 Angles;
    public bool On;
    float _busy;

    public Vector3 Spot => GlobalPosition;
    public float Reach => 1.9f;
    string IInteract.Prompt(Player p) => _busy > 0 ? "" : Prompt;

    public override void _Ready() => GetNode<Node3D>("Arm").RotationDegrees = new(0, 0, 35);
    public override void _Process(double delta) => _busy -= (float)delta;

    public void Use(Player p)
    {
        On = !On; _busy = 0.7f;
        GetNode<Node3D>("Arm").Tween("rotation_degrees", new Vector3(0, 0, On ? -35 : 35), 0.35, Ease.OutBack);
        Audio.PlayOnce("ui_confirm", -8, 0.55, "SFX");
        if (Kind == "vane" && Target != null)
        {
            Target.Tween("rotation_degrees", new Vector3(0, On ? Angles.Y : Angles.X, 0), 0.6, Ease.InOutCubic);
            Audio.PlayOnce(new System.Collections.Generic.Dictionary<string, Variant> { ["wave"] = "noise", ["attack"] = 0.1f, ["hold"] = 0.4f, ["decay"] = 0.2f, ["low_pass"] = 700, ["low_pass_end"] = 300, ["volume"] = 0.5f }, -4, 1, "SFX");
        }
        EmitSignalPulled(On);
    }
}
