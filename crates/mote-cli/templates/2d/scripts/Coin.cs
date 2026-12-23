using Mote;

public partial class Coin : Area2D
{
    [Signal] public delegate void CollectedEventHandler();

    public void OnBodyEntered(Node2D body)
    {
        Audio.PlayOnce("coin");
        EmitSignalCollected();
        QueueFree();
    }
}
