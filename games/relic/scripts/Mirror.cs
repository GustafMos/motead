using Mote;

/// <summary>A mirror on a post that turns by an eighth.</summary>
public partial class Mirror : StaticBody3D, IInteract
{
    [Export] public int Step;
    float _busy;

    public Vector3 Spot => GlobalPosition;
    public float Reach => 1.9f;
    public string Prompt(Player p) => GetParent<Mirrors>().Solved ? "" : "Turn the mirror";

    /// <summary>Direction the glass faces; the back reflects as well.</summary>
    public Vector3 Normal => new Vector3(0, 0, 1).Rotated(Vector3.Up, GetNode<Node3D>("Head").Rotation.Y);
    public Vector3 Glass => GlobalPosition + Vector3.Up * 1.45f;

    public override void _Process(double delta) => _busy -= (float)delta;

    public void Use(Player p)
    {
        if (_busy > 0) return;
        _busy = 0.3f;
        Step = (Step + 1) % 8;
        GetNode<Node3D>("Head").Tween("quaternion", new Quaternion(Vector3.Up, Step * Mathf.Pi / 4), 0.28, Ease.OutCubic);
        Audio.PlayOnce("ui_hover", -2, 0.7 + 0.05 * Step, "SFX");
    }
}
