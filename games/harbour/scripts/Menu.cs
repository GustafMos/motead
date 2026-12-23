using System;
using System.Collections.Generic;
using System.Linq;
using Mote;

/// <summary>Start, pause, options, help and the end of the ten days.</summary>
public partial class Menu : Ui0
{
    public string Page = "", From = "title"; bool _listen; int _since;
    public override string FirstFocus => Page switch { "title" => Save.Exists("auto") || Save.Exists("harbour") ? "continue" : "new", "pause" => "resume", "options" => "music", "help" => "back", "end" => "again", _ => "" };
    protected override float U => MathF.Min(G.U, MathF.Min(G.H / 39, G.W / 35));
    public override void _Ready() { Clicked += OnClicked; Changed += OnChanged; SetData("inert", ""); }
    public override bool Covers(Vector2 p) => Page != "";

    public void Open(string page)
    {
        if (page is "title" or "pause") From = page; Page = page; Visible = page != ""; _listen = false; GrabFocus(""); if (page != "") { Fill(); G.Focus(this); G.ByMouse = _since == 0 || G.ByMouse; _since = 1; }
    }
    public override void Dress() { base.Dress(); Fill(); }
    void Fill()
    {
        SetData("page", Page); SetData("cansave", T.Outcome == ""); var s = Save.List().FirstOrDefault(); bool any = s["slot"].AsString() != ""; SetData("saved", any ? Lang.T("saved", s["data"]["day"].AsInt32(), s["data"]["people"].AsInt32()) : ""); SetData("slot", any);
        SetData("music", UserData.Get("music", 70)); SetData("sound", UserData.Get("sound", 80)); SetData("lang", Lang.Code); SetData("look", G.Theme); SetData("size", UserData.Get("text", 1.0).AsSingle().ToString("0.0#", System.Globalization.CultureInfo.InvariantCulture)); SetData("still", G.Calm); SetData("key", _listen ? Lang.T("press.key") : global::Top.Key("hold_time")); SetData("listen", _listen);
        SetData("result", T.Outcome == "" ? "time" : T.Outcome); SetData("endtitle", Lang.T("end." + (T.Outcome == "" ? "time" : T.Outcome))); SetData("endtext", Lang.T("end." + (T.Outcome == "" ? "time" : T.Outcome) + "2", T.People.Count, T.Day + 1));
        var most = new List<Variant> { Line(Lang.T("tip.came"), T.Arrived.ToString()), Line(Lang.T("tip.born"), T.Born.ToString()), Line(Lang.T("tip.left"), (T.Left + T.Died).ToString()), Line(Lang.T("mood"), ((int)T.AverageMood).ToString()) }; SetData("facts", most);
        int top = Math.Max(1, T.History.Count == 0 ? 1 : T.History.Max(h => h.People)); int every = Math.Max(1, T.History.Count / 40); SetData("curve", T.History.Where((_, i) => i % every == 0).Select(h => (Variant)Px(h.People * 100f / top)).ToList());
    }
    public void Back() { if (_listen) { _listen = false; Fill(); return; } if (Page is "options" or "help") G.Open(From); else if (Page == "pause") G.Open("play"); }
    void OnClicked(string id)
    {
        Audio.PlayOnce(Snd.Tap, -2, 1, "UI");
        switch (id)
        {
            case "new" or "again": G.NewGame(); break;
            case "continue": { var s = Save.List().FirstOrDefault(); if (s["slot"].AsString() != "") Save.Load(s["slot"].AsString()); break; }
            case "resume": G.Open("play"); break;
            case "save": G.Store("harbour"); SetData("saved", Lang.T("stored")); break;
            case "options" or "help": G.Open(id); break;
            case "back": Back(); break;
            case "totitle": G.CloseAll(); G.Open("title"); break;
            case "quit": GetTree().Quit(); break;
            case "rebind": _listen = true; Fill(); GrabFocus(""); break;
        }
    }
    public override void _Input(InputEvent e) { if (_listen && e is InputEventKey { Pressed: true } k) { _listen = false; if (k.Key != "Escape") Input.Rebind("hold_time", "key:" + k.Key, "pad:north"); Fill(); G.Focus(this, "rebind"); } }
    void OnChanged(string id, Variant v)
    {
        switch (id)
        {
            case "music" or "sound": G.Option(id, v); if (id == "sound") Audio.PlayOnce(Snd.Tick, bus: "UI"); break;
            case "lang": G.Option("lang", v); break;
            case "look": G.Option("theme", v); break;
            case "size": G.Option("text", double.Parse(v.AsString(), System.Globalization.CultureInfo.InvariantCulture)); break;
            case "still": G.Option("calm", v); break;
        }
    }
}
