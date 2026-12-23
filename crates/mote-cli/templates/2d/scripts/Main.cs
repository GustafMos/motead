using Mote;

/// <summary>Counts the coins and shows the score.</summary>
public partial class Main : Node2D
{
    int _score, _total;

    public override void _Ready()
    {
        foreach (var coin in GetTree().GetNodesInGroup<Coin>("coins"))
        {
            coin.Collected += OnCollected;
            _total++;
        }
        Show();
    }

    public override void _Process(double delta)
    {
        if (Input.IsActionJustPressed("restart")) GetTree().ReloadCurrentScene();
    }

    void OnCollected()
    {
        _score++;
        Show();
    }

    new void Show()
    {
        var hud = GetNode<UILayer>("Hud");
        hud.SetData("score", _score);
        hud.SetData("total", _total);
        hud.SetData("won", _score == _total);
    }
}
