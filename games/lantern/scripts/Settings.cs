using System.Collections.Generic;
using Mote;

/// <summary>Options that outlive the game: volume, shake, keys. Also knows how keys are called.</summary>
public partial class Settings : Node
{
    /// <summary>The player used a gamepad last, so hints name its buttons.</summary>
    public bool Pad;
    string _capture = "";
    UILayer? _from;
    string _focus = "";
    int _wait;

    UILayer Panel => GetNode<UILayer>("Panel");

    public static Settings Of(Node n) => n.GetNode<Settings>("/root/Settings");
    public static float Number(string key, float fallback) => UserData.Get(key, fallback).AsSingle();
    public static bool Shake => UserData.Get("shake", true).AsBool();

    public override void _Ready() => Apply();
    public void _SaveLoaded(string version) => Apply();

    public void Apply()
    {
        Audio.SetBusVolume("Music", Level(Number("music", 70)) - 4);
        Audio.SetBusVolume("SFX", Level(Number("sfx", 80)));
        Audio.SetBusVolume("UI", Level(Number("sfx", 80)));
    }

    static float Level(float percent) => percent <= 0 ? -80 : Mathf.LinearToDb(percent / 100) * 1.4f;

    /// <summary>Shows the panel over a menu; when it closes, the menu gets the focus back.</summary>
    public void Open(UILayer from, string focus)
    {
        _from = from;
        _focus = focus;
        from.GrabFocus("");       // or it would take the keys while the panel waits for one
        Fill();
        Panel.Show();
        Panel.GrabFocus("#music");
    }

    public bool IsOpen => Panel.Visible;

    void Close()
    {
        Panel.GrabFocus("");
        Panel.Hide();
        if (_from is { } menu && IsInstanceValid(menu)) menu.GrabFocus(_focus);
        _wait = 2;
        Audio.PlayOnce("ui_back", -10, 1, "UI");
    }

    void Fill()
    {
        Panel.SetData("music", Number("music", 70));
        Panel.SetData("sfx", Number("sfx", 80));
        Panel.SetData("shake", Shake);
        Panel.SetData("capture", _capture);
        Panel.SetData("key_jump", Key("jump"));
        Panel.SetData("key_flare", Key("flare"));
        Panel.SetData("key_shutter", Key("shutter"));
    }

    public void OnChanged(string id, Variant value)
    {
        UserData.Set(id, value);
        Apply();
        Panel.SetData(id, value);
        if (id == "sfx") Audio.PlayOnce("coin", -8, 1, "UI");
    }

    public void OnFocusChanged(string id) { if (id != "" && Panel.Visible) Audio.PlayOnce("ui_hover", -16, 1, "UI"); }

    public void OnClicked(string id)
    {
        if (id == "options_back") Close();
        else if (id == "reset_keys")
        {
            foreach (var a in new[] { "jump", "flare", "shutter" }) Input.Rebind(a);
            Fill();
        }
        else if (id.StartsWith("bind_"))
        {
            _capture = id[5..];
            _wait = 2;
            Panel.GrabFocus("");      // else the UI would keep Space and Enter for itself
            Fill();
        }
    }

    /// <summary>The panel has the keys now; menus and pause must not listen.</summary>
    public bool Busy => _capture != "" || _wait > 0 || Panel.Visible;

    public override void _Process(double delta)
    {
        if (_wait > 0) _wait--;
        else if (Panel.Visible && _capture == "" && (Input.IsActionJustPressed("ui_cancel") || Input.IsActionJustPressed("pause"))) Close();
    }

    public override void _Input(InputEvent e)
    {
        if (e is InputEventJoypadButton || e is InputEventJoypadMotion { AxisValue: > 0.4f or < -0.4f }) Pad = true;
        else if (e is InputEventKey or InputEventMouseButton) Pad = false;
        if (_capture == "" || _wait > 0 || !e.Pressed) return;
        var source = e switch
        {
            InputEventKey k => "key:" + k.Key,
            InputEventMouseButton m => "mouse:" + m.Button,
            InputEventJoypadButton p => "pad:" + p.Button,
            _ => "",
        };
        if (source == "") return;
        var action = _capture;
        _capture = "";
        _wait = 2;
        if (source != "key:Escape")
        {
            var pad = source.StartsWith("pad:");
            var list = new List<string> { source };
            foreach (var old in Input.Bindings(action)) if (IsPad(old) != pad) list.Add(old);
            Input.Rebind(action, list.ToArray());
            Audio.PlayOnce("ui_confirm", -6, 1, "UI");
        }
        Fill();
        Panel.GrabFocus("#bind_" + action);
    }

    static bool IsPad(string s) => s.StartsWith("pad:") || s.StartsWith("axis:");

    public string Key(string action)
    {
        foreach (var s in Input.Bindings(action)) if (IsPad(s) == Pad) return Pretty(s);
        return "-";
    }

    static string Pretty(string s) => s switch
    {
        "pad:south" => "A", "pad:east" => "B", "pad:west" => "X", "pad:north" => "Y",
        "pad:l1" => "LB", "pad:r1" => "RB", "pad:start" => "Start",
        "mouse:left" => "Left click", "mouse:right" => "Right click",
        "key:ShiftLeft" or "key:ShiftRight" => "Shift", "key:ControlLeft" => "Ctrl",
        _ => s[(s.IndexOf(':') + 1)..].Replace("Arrow", "").Replace("Digit", "").Replace("_", " "),
    };
}
