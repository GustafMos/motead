using Mote;

public partial class Coin : Area2D
{
    float _phase;

    public override void _Ready() => _phase = GD.Randf() * Mathf.Tau;

    public override void _Process(double delta)
    {
        _phase += (float)delta * 4;
        GetNode<Node2D>("Disc").Position = new Vector2(0, Mathf.Sin(_phase) * 3);
    }

    public void OnBodyEntered(Node2D body)
    {
        Audio.PlayOnce("coin");
        GetNode<Hud>("../Hud").Add();
        QueueFree();
    }
}
