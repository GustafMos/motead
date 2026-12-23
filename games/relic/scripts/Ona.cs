using Mote;

/// <summary>The keeper of the camp. Her lines are in ui/dialogue.json.</summary>
public partial class Ona : StaticBody3D, IInteract
{
    public Vector3 Spot => GlobalPosition;
    public float Reach => 2.4f;
    public string Prompt(Player p) => "Talk to Ona";
    public void Use(Player p) => Game.Of(this).Talk();

    public override void _Process(double delta)
    {
        var p = GetTree().GetFirstNodeInGroup<Player>("player");
        var to = p!.GlobalPosition - GlobalPosition;
        if (to.Length() > 7) return;
        var f = GetNode<Figure>("Figure");
        f.Rotation = new(0, Mathf.LerpAngle(f.Rotation.Y, Mathf.Atan2(-to.X, -to.Z) - Rotation.Y, Mathf.Damp(4, delta)), 0);
        f.Talking = Game.Of(this).State == Game.Mode.Talk;
    }
}
