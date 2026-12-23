using Mote;

/// <summary>One of the three relics.</summary>
public partial class Relic : Area3D
{
    [Export] public string RelicId = "tide";
    [Export] public string Title = "Relic";
    public bool Taken;
    float _t;

    public static string ColorOf(string id) => id switch { "tide" => "#2fe0b8", "sun" => "#ffc84a", _ => "#ff6a3a" };
    public static string MaterialOf(string id) => id switch { "tide" => "materials/jade.json", "sun" => "materials/gold.json", _ => "materials/ember.json" };

    public override void _Ready()
    {
        GetNode<MeshInstance3D>("Spin/Core").Material = MaterialOf(RelicId);
        GetNode<OmniLight3D>("Light").LightColor = ColorOf(RelicId);
    }

    public override void _Process(double delta)
    {
        _t += (float)delta;
        var s = GetNode<Node3D>("Spin");
        s.Rotation = new(0, _t * (Taken ? 9 : 1.2f), 0);
        if (!Taken) s.Position = new(0, 0.6f + 0.08f * Mathf.Sin(_t * 2), 0);
    }

    public void OnBodyEntered(Node3D body)
    {
        if (Taken || body is not Player) return;
        Taken = true;
        GetNode<AudioStreamPlayer3D>("Hum").Stop(0.3f);
        var s = GetNode<Node3D>("Spin");
        s.Tween("position", new Vector3(0, 2.6f, 0), 0.7, Ease.OutCubic);
        s.Tween("scale", Vector3.One * 0.01f, 0.35, Ease.InBack, 0.75);
        GetNode<OmniLight3D>("Light").Tween("light_energy", 0, 1.1);
        GetNode<Particles3D>("Motes").Emitting = false;
        Game.Of(this).RelicTaken(this);
        After(1.3, QueueFree);
    }
}
