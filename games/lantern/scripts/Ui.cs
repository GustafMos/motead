using System.Collections.Generic;
using Mote;

/// <summary>Oil, embers, hints and cards over the game.</summary>
public partial class Hud : UILayer
{
    float _oil = -1, _toast, _card = 3.4f, _pulse, _coldShown;
    bool _pad;
    string _raw = "";

    public void Show(string key, Variant value) => SetData(key, value);

    public override void _Process(double delta)
    {
        var dt = (float)delta;
        var player = Level.Of(this).Player;
        if (Mathf.Abs(player.Oil - _oil) > 0.2f) { _oil = player.Oil; SetData("oil", _oil); }
        var cold = Mathf.Snapped(player.Cold * 0.9f, 0.02f);
        if (cold != _coldShown) { _coldShown = cold; SetData("cold", cold); }
        if (_toast > 0 && (_toast -= dt) <= 0) SetData("toast", "");
        if (_card > 0 && (_card -= dt) <= 0) SetData("title", "");
        if (_pulse > 0 && (_pulse -= dt) <= 0) { SetData("pulse_oil", ""); SetData("pulse_embers", ""); }
        if (Settings.Of(this).Pad != _pad) { _pad = !_pad; Hint(_raw); }
    }

    public void Pulse(string target) { SetData("pulse_" + target[1..], "pulse"); _pulse = 0.36f; }
    public void Toast(string text) { SetData("toast", text); _toast = 1.6f; }
    public void Veil(bool on) => SetData("veil", on);
    public void Lost(string cause) { SetData("lost", cause); SetData("title", ""); SetData("hint", Variant.FromList(new Variant[0])); }
    public void RefreshHint(string text) { SetData("lost", ""); Hint(text); }

    public void HintAgain() => Hint(_raw);

    /// <summary>`{jump}` becomes the key that is bound now.</summary>
    public void Hint(string text)
    {
        _raw = text;
        var settings = Settings.Of(this);
        var words = new List<Variant>();
        void Word(string t, bool key) { if (t.Trim() != "") words.Add(new Dictionary<string, Variant> { ["t"] = t.Trim(), ["key"] = key }); }
        while (text != "")
        {
            int a = text.IndexOf('{'), b = text.IndexOf('}');
            if (a < 0) { Word(text, false); break; }
            Word(text[..a], false);
            var name = text[(a + 1)..b];
            if (name == "move")
            {
                if (settings.Pad) Word("Stick", true);
                else { Word("A", true); Word("D", true); }
            }
            else Word(settings.Key(name), true);
            text = text[(b + 1)..];
        }
        SetData("hint", words);
    }
}

/// <summary>The pause menu.</summary>
public partial class Pause : UILayer
{
    bool _open;

    public override void _Process(double delta)
    {
        if (Settings.Of(this).Busy) return;
        if (Input.IsActionJustPressed("pause") || (_open && Input.IsActionJustPressed("ui_cancel")))
        {
            if (_open) Close(); else Open();
        }
    }

    void Open()
    {
        var level = Level.Of(this);
        if (level.Player.Dead || level.Player.Locked) return;
        _open = true;
        GetTree().Paused = true;
        Show();
        GrabFocus("#resume");
        Audio.SetBusLowPass("Music", 700);
        Audio.PlayOnce("ui_confirm", -10, 0.8, "UI");
    }

    void Close()
    {
        _open = false;
        GetTree().Paused = false;
        Hide();
        Audio.SetBusLowPass("Music", 0);
        Level.Of(this).Hud.HintAgain();       // the keys may have changed
        Audio.PlayOnce("ui_back", -10, 1, "UI");
    }

    public void OnClicked(string id)
    {
        Audio.PlayOnce("ui_click", -8, 1, "UI");
        switch (id)
        {
            case "resume": Close(); break;
            case "retry": Close(); Level.Of(this).Back(); break;
            case "options": Settings.Of(this).Open(this, "#options"); break;
            case "leave": Close(); GetTree().ChangeSceneToFile("menu.scene"); break;
        }
    }

    public void OnFocusChanged(string id) { if (id != "" && _open) Audio.PlayOnce("ui_hover", -16, 1, "UI"); }
}
