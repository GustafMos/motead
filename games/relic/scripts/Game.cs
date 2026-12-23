using Mote;
using System.Collections.Generic;

/// <summary>State of the journey, conversations, menus, options, saved games. Runs also while the world is paused.</summary>
public partial class Game : Node
{
    public enum Mode { Title, Play, Talk, Paused, Lost, Won }
    public const string Slot = "island";

    public Mode State = Mode.Title;
    public List<string> Relics = new();
    public List<string> SolvedCourts = new();
    public bool Met, TempleOpen;
    public float Clock;                         // seconds of play
    public int Falls;
    public string Objective = "";

    string _page = "title", _pageBefore = "title", _listening = "";
    string _node = "";                          // conversation
    int _line;
    float _shown;
    Player _player = null!;
    CameraRig _rig = null!;
    Hud _hud = null!;
    UILayer _menu = null!;
    bool _danger;
    float _calm;

    public static Game Of(Node n) => n.GetTree().GetFirstNodeInGroup<Game>("game")!;

    public override void _Ready()
    {
        _player = GetTree().GetFirstNodeInGroup<Player>("player")!;
        _rig = GetTree().GetFirstNodeInGroup<CameraRig>("camera_rig")!;
        _hud = GetTree().GetFirstNodeInGroup<Hud>("hud")!;
        _menu = GetNode<UILayer>("Menu");
        _player.Died += OnDied;
        _player.HealthChanged += OnHealth;
        _menu.Clicked += OnClicked;
        _menu.Changed += OnChanged;
        _hud.Clicked += OnChoice;
        ApplyOptions();
        Page("title");
        Aim();
    }

    public void _SaveLoaded(string version)
    {
        // The engine builds the ground's collision before it has read the mesh file; naming another file and then this one builds it again.
        _ground = 2;
        GetTree().CurrentScene.GetNode<MeshInstance3D>("Island/Ground/Mesh").Custom = "models/rock.json";
        ApplyOptions(); Resume();
    }
    int _ground;

    // ------------------------------------------------------------ options, kept in the user data

    static float Option(string key, float fallback) => UserData.Get(key, fallback).AsSingle();

    void ApplyOptions()
    {
        float music = Option("music", 70), sfx = Option("sfx", 80), sens = Option("sensitivity", 50);
        var invert = UserData.Get("invert", false).AsBool();
        Audio.SetBusVolume("Music", music <= 0 ? -80 : Mathf.LinearToDb(music / 100) - 2);
        Audio.SetBusVolume("SFX", sfx <= 0 ? -80 : Mathf.LinearToDb(sfx / 100));
        Audio.SetBusVolume("Ambient", sfx <= 0 ? -80 : Mathf.LinearToDb(sfx / 100) - 6);
        _rig.Sensitivity = 0.0005f + sens / 50 * 0.002f;
        _rig.InvertY = invert;
        _menu.SetData("music", music); _menu.SetData("sfx", sfx); _menu.SetData("sensitivity", sens); _menu.SetData("invert", invert);
        ShowKeys();
    }

    static readonly string[] Rebindable = { "jump", "interact", "sprint", "throw" };

    public static string KeyName(string action)
    {
        foreach (var b in Input.Bindings(action)) if (b.StartsWith("key:"))
        {
            var k = b.Substring(4);
            return k.StartsWith("Key") && k.Length == 4 ? k.Substring(3) : k.StartsWith("Digit") ? k.Substring(5) : k switch { "ShiftLeft" => "Shift", "ShiftRight" => "R Shift", "ControlLeft" => "Ctrl", "Escape" => "Esc", _ => k.Replace("Arrow", "") };
        }
        return "-";
    }

    void ShowKeys()
    {
        foreach (var a in Rebindable) _menu.SetData("key_" + a, _listening == a ? "press a key" : KeyName(a));
        _menu.SetData("listening", _listening);
        _hud.SetData("key_interact", KeyName("interact"));
        _hud.SetData("key_throw", KeyName("throw"));
    }

    public void OnChanged(string id, Variant value)
    {
        if (id is "music" or "sfx" or "sensitivity") UserData.Set(id, value.AsSingle());
        else if (id == "invert") UserData.Set(id, value.AsBool());
        else return;
        ApplyOptions();
        if (id == "sfx") Audio.PlayOnce("coin", -10, 1, "SFX");
    }

    public override void _Input(InputEvent e)
    {
        if (_listening == "" || e is not InputEventKey { Pressed: true } key) return;
        if (key.Key != "Escape")
        {
            var pads = new List<string> { "key:" + key.Key };
            foreach (var b in Input.Bindings(_listening)) if (!b.StartsWith("key:")) pads.Add(b);
            Input.Rebind(_listening, pads.ToArray());
            Audio.PlayOnce("ui_confirm", -8);
        }
        _listening = "";
        _calm = 0.2f;                           // the same key must not act at once
        ShowKeys();
    }

    // ------------------------------------------------------------ menus

    void Page(string page)
    {
        _page = page;
        _menu.SetData("page", page);
        _menu.SetData("has_save", Save.Exists(Slot));
        _menu.SetData("paused", State == Mode.Paused);
        _menu.SetData("time", Clock);
        _menu.SetData("falls", Falls);
        _menu.SetData("relics", Relics.Count);
        _menu.Visible = page != "";
        if (page != "") _menu.GrabFocus(page switch { "title" => Save.Exists(Slot) ? "#continue" : "#play", "options" => "#music", "how" => "#back", "pause" => "#resume", "lost" => "#retry", _ => "#again" });
    }

    void Aim() => Input.MouseMode = State == Mode.Play ? Input.MouseModeEnum.Captured : Input.MouseModeEnum.Visible;

    public void OnClicked(string id)
    {
        if (_listening != "") return;
        if (id is not ("music" or "sfx" or "sensitivity")) Audio.PlayOnce(id is "back" ? "ui_back" : "ui_click", -8);
        switch (id)
        {
            case "play": Begin(); break;
            case "continue": if (!Save.Load(Slot)) Begin(); break;
            case "options": _pageBefore = _page; Page("options"); break;
            case "how": _pageBefore = _page; Page("how"); break;
            case "back": Page(_pageBefore); break;
            case "resume": Resume(); break;
            case "retry": Retry(); break;
            case "again": case "leave": GetTree().Paused = false; GetTree().ReloadCurrentScene(); break;
            case "quit": GetTree().Quit(); break;
            case "reset_keys": foreach (var a in Rebindable) Input.Rebind(a); ShowKeys(); break;
            default: if (id.StartsWith("bind_")) { _listening = id.Substring(5); ShowKeys(); } break;
        }
    }

    void Begin()
    {
        State = Mode.Play;
        _rig.Cinematic = false; _rig.Yaw = 0; _rig.Pitch = -0.2f; _rig.Snap();
        _player.Active = true;
        Page(""); Aim();
        _hud.Fade();
        UpdateObjective();
        _hud.Banner("The Island", "Find who keeps the fire");
        Audio.PlayOnce("power_up", -10, 0.6);
    }

    void Resume()
    {
        State = Mode.Play; GetTree().Paused = false;
        _player.Active = true; _rig.Cinematic = false;
        Page(""); Aim();
        _calm = 0.15f;
        Audio.SetBusLowPass("Music", 0);
        UpdateObjective();
    }

    void Retry()
    {
        GetTree().Paused = false;
        _player.Revive(GetTree().CurrentScene.GetNode<Node3D>("Start").GlobalPosition);
        _rig.Yaw = 0; _rig.Snap(); _hud.Fade();
        Resume();
    }

    public override void _Process(double delta)
    {
        if (_ground > 0 && --_ground == 0) GetTree().CurrentScene.GetNode<MeshInstance3D>("Island/Ground/Mesh").Custom = "models/terrain.json";
        _calm -= (float)delta;
        if (State == Mode.Play) Clock += (float)delta;
        if (_listening == "" && Input.IsActionJustPressed("pause") && _calm <= 0)
        {
            if (State == Mode.Play)
            {
                State = Mode.Paused; GetTree().Paused = true; Page("pause"); Aim();
                Audio.SetBusLowPass("Music", 700); Audio.PlayOnce("ui_back", -8);
            }
            else if (State == Mode.Paused) { if (_page == "pause") Resume(); else Page("pause"); }
            else if (State == Mode.Title && _page != "title") Page("title");
        }
        if (State == Mode.Talk) Speak((float)delta);
        Mood();
    }

    void Mood()
    {
        var danger = false;
        if (State == Mode.Play) foreach (var g in GetTree().GetNodesInGroup<Guardian>("guardians")) danger |= g.State is Guardian.Mood.Chase or Guardian.Mood.Strike;
        if (danger == _danger) return;
        _danger = danger;
        GetNode<AudioStreamPlayer>("Drums").Tween("volume_db", danger ? 0 : -60, danger ? 0.4 : 2.5);
        GetNode<AudioStreamPlayer>("Theme").Tween("volume_db", danger ? -7 : 0, 1);
        _hud.SetData("danger", danger);
    }

    // ------------------------------------------------------------ conversation

    Variant _book;
    static readonly Dictionary<string, string> Chapter = new() { ["weights"] = "tide", ["mirrors"] = "sun", ["boulder"] = "thunder" };

    public void Talk()
    {
        if (State != Mode.Play) return;
        _book = GD.LoadJson("ui/dialogue.json");
        State = Mode.Talk; _player.Active = false; Aim();
        Open(!Met ? "hello" : Relics.Count == 3 ? "ready" : "again");
        Met = true;
    }

    void Open(string node) { _node = node; _line = 0; _shown = 0; ShowLine(); }

    void ShowLine()
    {
        var lines = _book[_node]["lines"].AsList();
        _hud.SetData("talk", new Dictionary<string, Variant> { ["name"] = "Ona", ["text"] = lines[_line], ["shown"] = 0, ["choices"] = new List<Variant>(), ["more"] = false });
    }

    void Speak(float dt)
    {
        var text = _book[_node]["lines"][_line].AsString();
        var before = (int)_shown;
        _shown = Mathf.Min(_shown + dt * 55, text.Length);
        var done = _shown >= text.Length;
        var last = _line + 1 >= _book[_node]["lines"].AsList().Count;
        if ((int)_shown / 4 != before / 4 && !done) Audio.PlayOnce(new Dictionary<string, Variant> { ["wave"] = "triangle", ["freq"] = 230, ["freq_end"] = 210, ["decay"] = 0.05f, ["volume"] = 0.2f }, -8, GD.RandRange(0.85, 1.2), "SFX");
        _hud.SetData("talk.text", text.Substring(0, (int)_shown));
        _hud.SetData("talk.more", done && !last);
        if (done && last && _hud.Focused == "" && _hud.Data["talk"]["choices"].AsList().Count == 0)
        {
            var list = new List<Variant>();
            foreach (var c in _book[_node]["choices"].AsList()) list.Add(c["text"]);
            _hud.SetData("talk.choices", list);
            _hud.GrabFocus("#choice-0");
            return;
        }
        if (done && last) return;
        if (Input.IsActionJustPressed("interact") || Input.IsActionJustPressed("jump") || Input.IsMouseButtonPressed("left") && _shown > 12)
        {
            if (!done) { _shown = text.Length; return; }
            _line++; _shown = 0; ShowLine();
            Audio.PlayOnce("ui_click", -14);
        }
    }

    public void OnChoice(string id)
    {
        if (State != Mode.Talk || !id.StartsWith("choice-")) return;
        Audio.PlayOnce("ui_click", -10);
        var next = _book[_node]["choices"][int.Parse(id.Substring(7))]["next"].AsString();
        _hud.GrabFocus("");
        if (next != "") { Open(next); return; }
        _hud.SetData("talk", false);
        State = Mode.Play; _player.Active = true; Aim();
        UpdateObjective();
        After(0.5, Keep);
    }

    // ------------------------------------------------------------ the journey

    void UpdateObjective()
    {
        Objective = TempleOpen ? "Step into the temple"
            : Relics.Count == 3 ? "Bring the relics to the temple door"
            : !Met ? "Speak to the woman at the fire"
            : Relics.Count == 0 ? "Find the relics in the three courts" : $"Find the {(Relics.Count == 1 ? "two relics that are" : "relic that is")} left";
        _hud.SetData("objective", Objective);
    }

    public void Solved(string court, Vector3 at)
    {
        SolvedCourts.Add(court);
        Audio.PlayOnce(new Dictionary<string, Variant> { ["wave"] = "triangle", ["freq"] = 392, ["arp"] = Variant.FromList(new[] { 1f, 1.26f, 1.5f, 2f }), ["arp_time"] = 0.13f, ["hold"] = 0.4f, ["decay"] = 0.9f, ["echo"] = Variant.FromList(new[] { 0.22f, 0.4f }), ["volume"] = 0.45f }, 0, 1, "SFX");
        _hud.Toast("Something old has moved");
    }

    public void RelicTaken(Relic r)
    {
        Relics.Add(r.RelicId);
        _hud.SetData("relic_" + r.RelicId, true);
        _hud.Banner(r.Title, Relics.Count == 3 ? "All three are yours. The temple waits." : $"{Relics.Count} of 3");
        Audio.PlayOnce(new Dictionary<string, Variant> { ["preset"] = "power_up", ["echo"] = Variant.FromList(new[] { 0.2f, 0.45f }) }, -3, 1, "SFX");
        UpdateObjective();
        After(1.5, Keep);
    }

    public void TempleOpened() { TempleOpen = true; UpdateObjective(); _hud.Banner("The door remembers", "Step inside"); }

    void Keep()
    {
        if (State is not Mode.Play) return;
        Save.Write(Slot, $"{Relics.Count} of 3 relics");
        _hud.Toast("Journey saved");
    }

    public void Toast(string text) => _hud.Toast(text);
    public void WashedAshore() { _hud.Fade(); Audio.PlayOnce(new Dictionary<string, Variant> { ["wave"] = "noise", ["attack"] = 0.02f, ["hold"] = 0.1f, ["decay"] = 0.6f, ["low_pass"] = 1800, ["low_pass_end"] = 300, ["volume"] = 0.6f }, 0, 1, "SFX"); Toast("The current carries you back"); }
    public void OnHealth(int hearts) => _hud.SetData("hearts", hearts);

    public void OnDied()
    {
        State = Mode.Lost; Falls++; _player.Active = false;
        Audio.PlayOnce("power_down", -4);
        After(1.1, ShowLost);
    }
    void ShowLost() { GetTree().Paused = true; Page("lost"); Aim(); }

    public void Win()
    {
        if (State != Mode.Play) return;
        State = Mode.Won; _player.Active = false;
        _hud.Fade();
        Audio.PlayOnce("power_up", -2);
        Save.Delete(Slot);
        After(1.2, ShowWon);
    }
    void ShowWon() { _rig.Cinematic = true; Page("won"); Aim(); }
}
