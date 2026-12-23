using Mote;

/// <summary>Sinks under stones and lights one pip for each dot that lies on it. Too much is as wrong as too little.</summary>
public partial class Plate : Area3D
{
    [Export] public int Need = 2;
    public int Weight;
    public bool Right => Weight == Need;

    public override void _PhysicsProcess(double delta)
    {
        var w = 0;
        foreach (var b in GetOverlappingBodies()) if (b is Stone s) w += s.Dots;
        if (w == Weight) return;
        var before = Weight;
        Weight = w;
        GetNode<Node3D>("Slab").Tween("position", new Vector3(0, w == 0 ? 0.04f : w == Need ? -0.03f : 0.01f, 0), 0.3, Ease.OutCubic);
        for (var i = 0; i < Need; i++)
            GetNode<MeshInstance3D>("Pip" + i).Material = w > Need ? "materials/ember.json" : i < w ? "materials/jade.json" : "materials/dormant.json";
        if (w > before) Audio.PlayOnce(w > Need ? "ui_error" : "ui_confirm", -5, w == Need ? 1.0 : 0.7, "SFX");
        else Audio.PlayOnce("ui_back", -8, 0.7, "SFX");
    }
}
