using Mote;

/// <summary>Pages of the interface and the game behind them.</summary>
public partial class Menu : UILayer
{
    int _points, _hands;

    int Price => 10 + _hands * 5;

    public void OnClicked(string id)
    {
        switch (id)
        {
            case "play" or "settings": Open(id); break;
            case "back": Open("menu"); break;
            case "quit": GetTree().Quit(); break;
            case "work": _points++; Audio.PlayOnce("ui_click"); break;
            case "buy" when _points >= Price: _points -= Price; _hands++; Audio.PlayOnce("power_up"); break;
        }
        Refresh();
    }

    public void OnChanged(string id, Variant value)
    {
        if (id != "volume") return;
        SetData("volume", value);
        Audio.SetBusVolume("Master", value.AsSingle() * 0.4f - 40);
    }

    /// <summary>Hired hands work by themselves.</summary>
    public void OnHand()
    {
        _points += _hands;
        Refresh();
    }

    void Open(string page)
    {
        SetData("page", page);
        GrabFocus(page switch { "play" => "#work", "settings" => "#volume", _ => "#play" });
    }

    void Refresh()
    {
        SetData("points", _points);
        SetData("hands", _hands);
        SetData("price", Price);
    }
}
