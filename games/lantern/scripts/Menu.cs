using System.Collections.Generic;
using Mote;

/// <summary>The start screen.</summary>
public partial class Menu : Node2D
{
    static readonly string[] Names = ["Kindling", "The Cistern", "The Throat"];
    UILayer _ui = null!;
    string _go = "";
    float _time;
    bool _busy;

    public override void _Ready()
    {
        _ui = GetNode<UILayer>("Ui");
        var unlocked = UserData.Get("unlocked", 1).AsInt32();
        var list = new List<Variant>();
        for (int i = 1; i <= 3; i++)
        {
            var got = UserData.Get("embers" + i);
            list.Add(new Dictionary<string, Variant> { ["n"] = i, ["name"] = Names[i - 1], ["score"] = got.IsNil ? "" : $"{got.AsInt32()} of {UserData.Get("of" + i, 0).AsInt32()} embers" });
        }
        _ui.SetData("level_list", list);
        _ui.SetData("unlocked", unlocked);
        _ui.SetData("can_continue", Save.Exists(Level.Slot));
        foreach (var s in Save.List())
            if (s["slot"].AsString() == Level.Slot) _ui.SetData("place", s["title"]);
        Keys();
        _ui.GrabFocus(Save.Exists(Level.Slot) ? "#continue" : "#new");
        Audio.SetBusLowPass("Music", 0);
    }

    public override void _Process(double delta)
    {
        _time += (float)delta;
        var light = GetNode<PointLight2D>("Hero/Hand/Light");
        light.Radius = 380 * (1 + 0.02f * Mathf.Sin(_time * 11) + 0.015f * Mathf.Sin(_time * 23));
        GetNode<Node2D>("Hero/Hand").Rotation = 0.06f * Mathf.Sin(_time * 1.7f);
        for (int i = 1; i <= 3; i++) GetNode<Sprite2D>("Eyes" + i).Visible = Mathf.PosMod(_time + i * 1.3f, 4 + i) > 0.15f && Mathf.PosMod(_time * 0.21f + i * 0.37f, 1) > 0.35f;
        var busy = Settings.Of(this).Busy;
        if (_busy && !busy) Keys();
        _busy = busy;
        if (!busy && Input.IsActionJustPressed("ui_cancel") && _ui.Data["page"].AsString() != "main") Page("main", "#levels");
    }

    void Keys()
    {
        foreach (var a in new[] { "jump", "flare", "shutter" }) _ui.SetData("key_" + a, Settings.Of(this).Key(a));
    }

    void Page(string name, string focus)
    {
        _ui.SetData("page", name);
        _ui.CallDeferred("grab_focus", focus);
    }

    public void OnClicked(string id)
    {
        if (_go != "") return;
        Audio.PlayOnce("ui_click", -8, 1, "UI");
        switch (id)
        {
            case "continue": Save.Load(Level.Slot); break;
            case "new":
                Save.Delete(Level.Slot);
                UserData.Set("deaths", 0);
                Start(1);
                break;
            case "levels": Page("levels", "#level_1"); break;
            case "levels_back": Page("main", "#levels"); break;
            case "options": Settings.Of(this).Open(_ui, "#options"); break;
            case "quit": GetTree().Quit(); break;
            default:
                if (id.StartsWith("level_")) Start(int.Parse(id[6..]));
                break;
        }
    }

    void Start(int level)
    {
        _go = $"levels/level{level}.scene";
        _ui.SetData("veil", true);
        Audio.PlayOnce("whoosh", -8, 0.7, "SFX");
        After(0.65, Go);
    }

    void Go() => GetTree().ChangeSceneToFile(_go);
    public void OnFocusChanged(string id) { if (id != "" && _time > 0.1f) Audio.PlayOnce("ui_hover", -16, 1, "UI"); }
}

/// <summary>Morning: the end of the game.</summary>
public partial class Win : Node2D
{
    public override void _Ready()
    {
        var ui = GetNode<UILayer>("Ui");
        int embers = 0, total = 0;
        float seconds = 0;
        for (int i = 1; i <= 3; i++)
        {
            embers += UserData.Get("embers" + i, 0).AsInt32();
            total += UserData.Get("of" + i, 0).AsInt32();
            seconds += UserData.Get("time" + i, 0).AsSingle();
        }
        ui.SetData("embers", embers);
        ui.SetData("total", total);
        ui.SetData("seconds", seconds);
        ui.SetData("deaths", UserData.Get("deaths", 0));
        ui.GrabFocus("#menu");
        Save.Delete(Level.Slot);
    }

    public void OnClicked(string id)
    {
        Audio.PlayOnce("ui_click", -8, 1, "UI");
        GetTree().ChangeSceneToFile("menu.scene");
    }
}
