using Mote;

/// <summary>A heavy stone with one to three dots. Pushed by walking against it, dragged with the interact key.</summary>
public partial class Stone : RigidBody3D, IInteract
{
    [Export] public int Dots = 1;
    Vector3 _start;
    bool _held;
    float _scrape;

    public Vector3 Spot => GlobalPosition;
    public float Reach => 1.75f;
    public string Prompt(Player p) => "Hold to drag";
    public void Use(Player p) { }

    public override void _Ready() => _start = GlobalPosition;

    public void Hold(bool on) { _held = on; if (!on) LinearVelocity = LinearVelocity.With(x: 0, z: 0); Audio.PlayOnce("ui_click", -10, on ? 0.6 : 0.45, "SFX"); }

    public void Return() { GlobalPosition = _start; LinearVelocity = Vector3.Zero; }

    public override void _PhysicsProcess(double delta)
    {
        _scrape -= (float)delta;
        if (LinearVelocity.With(y: 0).Length() > 0.5f && _scrape <= 0)
        {
            _scrape = 0.27f;
            Audio.PlayOnce(new System.Collections.Generic.Dictionary<string, Variant> { ["wave"] = "noise", ["attack"] = 0.06f, ["hold"] = 0.12f, ["decay"] = 0.16f, ["low_pass"] = 420, ["volume"] = 0.6f }, -5, GD.RandRange(0.8, 1.1), "SFX");
        }
    }
}
