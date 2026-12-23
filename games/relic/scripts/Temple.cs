using Mote;

/// <summary>Opens for whoever brings all three relics. The end of the journey is inside.</summary>
public partial class Temple : StaticBody3D, IInteract
{
    public bool Open;
    public Vector3 Spot => ToGlobal(new(0, 1.05f, 3.6f));
    public float Reach => 3.2f;
    public string Prompt(Player p) => Open ? "" : Game.Of(this).Relics.Count == 3 ? "Set the relics into the door" : "Look at the door";

    public void Use(Player p)
    {
        var game = Game.Of(this);
        if (game.Relics.Count < 3)
        {
            var missing = 3 - game.Relics.Count;
            game.Toast(missing == 1 ? "One socket is still empty" : $"{(missing == 3 ? "Three" : "Two")} empty sockets, each as large as a fist");
            Audio.PlayOnce("ui_error", -8, 0.8, "SFX");
            return;
        }
        Open = true;
        var i = 0;
        foreach (var id in new[] { "Tide", "Sun", "Thunder" }) { SetGem(id, i * 0.55); i++; }
        After(1.9, Part);
        game.TempleOpened();
    }

    void SetGem(string id, double delay)
    {
        var g = GetNode<MeshInstance3D>("Gem" + id);
        g.Scale = Vector3.One * 0.01f;
        g.Material = Relic.MaterialOf(id.ToLowerInvariant());
        g.Tween("scale", Vector3.One, 0.5, Ease.OutBack, delay);
        After(delay + 0.05, Chime);
    }
    void Chime() => Audio.PlayOnce("power_up", -6, 1.0, "SFX");

    void Part()
    {
        GetNode<Node3D>("DoorL").Tween("position", new Vector3(-2.72f, 2.75f, 2.7f), 2.4, Ease.InOutCubic);
        GetNode<Node3D>("DoorR").Tween("position", new Vector3(2.72f, 2.75f, 2.7f), 2.4, Ease.InOutCubic);
        GetNode<Particles3D>("DoorDust").Restart();
        GetNode<Node3D>("Pillar").Visible = true;
        Audio.PlayOnce(new System.Collections.Generic.Dictionary<string, Variant> { ["wave"] = "noise", ["attack"] = 0.3f, ["hold"] = 1.5f, ["decay"] = 0.7f, ["low_pass"] = 260, ["volume"] = 0.9f }, 0, 1, "SFX");
        GetTree().GetFirstNodeInGroup<CameraRig>("camera_rig")!.Camera.Shake(0.25f, 0.9f);
    }

    public void OnInside(Node3D body)
    {
        if (Open && body is Player) Game.Of(this).Win();
    }
}
