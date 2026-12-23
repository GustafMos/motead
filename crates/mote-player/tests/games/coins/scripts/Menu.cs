using Mote;

public partial class Menu : UILayer
{
    public void Open()
    {
        Visible = true;
        GetTree().Paused = true;
        GrabFocus("#resume");
    }

    public void OnClicked(string id)
    {
        if (id == "quit") GetTree().Quit();
        if (id != "resume") return;
        Visible = false;
        GetTree().Paused = false;
    }

    public void OnChanged(string id, Variant value) => Audio.SetBusVolume("Master", value.AsSingle() / 100 * 20 - 20);
}
