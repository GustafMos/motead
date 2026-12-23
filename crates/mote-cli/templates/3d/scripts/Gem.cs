using Mote;

public partial class Gem : Area3D
{
    [Signal] public delegate void CollectedEventHandler();

    public override void _Process(double delta) => RotateY((float)delta * 2);

    public void OnBodyEntered(Node3D body)
    {
        Audio.PlayOnce("coin");
        EmitSignalCollected();
        QueueFree();
    }
}
