using Mote;

public partial class Hud : UILayer
{
    int _score;

    public void Add() => SetData("score", ++_score);

    public override void _Process(double delta)
    {
        if (Input.IsActionJustPressed("pause")) OnClicked("menu");
    }

    public void OnClicked(string id)
    {
        if (id != "menu") return;
        GetNode<Menu>("../Menu").Open();
    }
}
