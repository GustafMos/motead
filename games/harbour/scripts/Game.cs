using System;
using System.Collections.Generic;
using System.Linq;
using Mote;

/// <summary>Holds the town and everything that lies between it and the interface: time, camera, windows, focus,
/// dragging, saved games and options.</summary>
public partial class Game : Node2D
{
    public Town Town = new();
    public string Mode = "title";                          // title, play, pause, options, help, end
    public int Speed = 1, Tick, Wanted = -1;               // Speed 0 holds time
    public float U = 16, W, H, Acc, Zoom = 1.12f, TextSize = 1;
    public bool Portrait, Calm, ByMouse = true;
    public string Theme = "paper";
    public Vector2 Mouse, Look = new(1240, 800), Ghost;
    public Vector2? LookTo;
    // dragging and carrying
    public Win? DragWindow; public Vector2 DragFrom;
    public string Carry = ""; public int CarryId = -1; public bool Lifted; public Vector2 LiftFrom;
    bool _pan, _pressed; Vector2 _panFrom, _pressAt; float _moved;
    public int Selected = -1, Under = -1;
    List<string> _order = new();
    Ui0? _wantUi; string _wantId = ""; int _wantIn;
    string _land = ""; int _landW;
    /// <summary>Ticks that one game hour takes at speed 1.</summary>
    [Export(Min = 5, Max = 600)] public int HourTicks = 72;
    [Export] public int Seed = 7;

    public MapUi MapUi => GetNode<MapUi>("MapUi"); public Hud Hud => GetNode<Hud>("Hud"); public Hand Hand => GetNode<Hand>("Hand"); public Top Top => GetNode<Top>("Top"); public Menu Menu => GetNode<Menu>("Menu");
    public Win Window(string name) => GetNode<Win>(name);
    static readonly string[] WindowNames = { "People", "Card1", "Card2", "Card3", "Web", "Ledger", "Stores", "Chronicle", "Event" };
    IEnumerable<Ui0> Layers() { yield return Menu; for (int i = _order.Count - 1; i >= 0; i--) yield return Window(_order[i]); yield return Hand; yield return Hud; yield return MapUi; }

    public override void _Ready()
    {
        var land = GD.LoadJson("art/land.json"); var rows = land["rows"].AsList(); _landW = rows[0].AsString().Length; _land = string.Concat(rows.Select(r => r.AsString()));
        _order = WindowNames.ToList(); ReadOptions(); Town.Begin((ulong)Seed); Measure(); Rank();
        GetNode<World>("World").Sync(); Open("title");
    }

    // ---- options
    public void ReadOptions()
    {
        Lang.Code = UserData.Get("lang", "en").AsString(); Theme = UserData.Get("theme", "paper").AsString(); TextSize = UserData.Get("text", 1.0).AsSingle(); Calm = UserData.Get("calm", false).AsBool();
        Audio.SetBusVolume("Music", Db(UserData.Get("music", 70).AsSingle()) - 6); Audio.SetBusVolume("SFX", Db(UserData.Get("sound", 80).AsSingle())); Audio.SetBusVolume("UI", Db(UserData.Get("sound", 80).AsSingle()));
    }
    static double Db(float v) => v < 1 ? -80 : 26 * MathF.Log10(v / 100);
    public void Option(string key, Variant value) { UserData.Set(key, value); ReadOptions(); W = 0; if (key == "lang") Hud.Clear(); }
    public void _SaveLoaded(string version) { if (Mode is not "end") Mode = "play"; ReadOptions(); W = 0; Drop(); Menu.Open(Mode == "play" ? "" : Mode); GetNode<World>("World").Sync(); Hud.Say(Lang.T("loaded"), "good"); }

    /// <summary>A new window shape, text size or language: every layer arranges itself again.</summary>
    void Measure()
    {
        var s = GetViewport().GetVisibleRect().Size; if (s.X == W && s.Y == H) return;
        W = s.X; H = s.Y; Portrait = H > W * 1.05f;
        U = MathF.Round(16 * TextSize * Math.Max(.7f, Portrait ? W / 520 : Math.Min(W / 1280, H / 720)), 1);
        foreach (var l in Layers()) l.Dress();
        Top.Dress();
    }

    // ---- time
    public override void _Process(double delta)
    {
        Tick++; Measure(); Mouse = Input.MousePosition;
        if (Mode == "play" && Town.Event == null && Speed > 0 && Carry != "build")
        {
            Acc += Speed;
            if (Acc >= HourTicks)
            {
                Acc -= HourTicks; int day = Town.Day; Town.Step(); Changed();
                if (Town.Event != null) { Drop(); Select(-1); Window("Event").Show2(); Audio.PlayOnce(Snd.Bell, -2, 1, "SFX"); if (!ByMouse) Focus(Window("Event")); }
                if (Town.Day != day && Town.Outcome == "") { Store("auto"); Audio.PlayOnce(Snd.Bell, -10, .75, "SFX"); }
                if (Town.Outcome != "") { Save.Delete("auto"); CloseAll(); Open("end"); Audio.PlayOnce(Town.Outcome == "win" ? "power_up" : Snd.Bad, -4, 1, "SFX"); }
            }
        }
        Navigate(); Camera((float)delta); Shield(); Pointer();
        foreach (var l in Layers()) l.Every();
        Top.Every();
    }
    public void Changed() { MapUi.Refresh(); Hud.Refresh(); GetNode<World>("World").Sync(); }
    /// <summary>Tests run faster with this.</summary>
    public void SetPace(int ticks) => HourTicks = ticks;

    // ---- pages of the menu
    public void Open(string mode)
    {
        Mode = mode; Drop(); Menu.Open(mode == "play" ? "" : mode); Audio.SetBusLowPass("Music", mode is "play" or "title" ? 0 : 900);
        if (mode == "play") { if (Town.Event != null) Window("Event").Show2(); if (!ByMouse) Focus(MapUi); } else foreach (var l in Layers()) if (l != Menu && l.Focused != "") l.GrabFocus("");
    }
    public void NewGame() { Town = new Town(); Town.Begin((ulong)Seed + GD.Randi() % 1000 * (ulong)(Seed == 7 ? 0 : 1)); Seed++; Acc = 0; Speed = 1; Selected = -1; CloseAll(); GetNode<World>("World").Sync(); Hud.Clear(); Open("play"); Changed(); Hud.Say(Lang.T("welcome"), "info"); }
    public void Store(string slot) { Save.Write(slot, Lang.T("day", Town.Day + 1), new() { ["people"] = Town.People.Count, ["day"] = Town.Day + 1 }); }
    public string Print() => Town.Print();
    /// <summary>For tests: keep the fingerprint outside of the saved game, to compare after loading.</summary>
    public void Remember() => UserData.Set("proof", Town.Print());
    public bool IsSame() => UserData.Get("proof", "").AsString() == Town.Print();

    // where things are, for tests
    public Vector2 GetMouseOfBuilding(int id) => Town.At(id) is { } b ? ToScreen(new Vector2(b.X, b.Y - 10)) : default;
    public Vector2 GetMouseOfGood(int i) => ((StoresWin)Window("Stores")).Middle(i);
    public Vector2 GetMouseOfPhoto() => new Vector2(Window("Card1").X, Window("Card1").Y) + new Vector2(4, 7) * Window("Card1").Rem;
    public Vector2 GetMouseOfTitle(string name, float right) => new(Window(name).X + 150 + right, Window(name).Y + 20);
    public int GetJobOf(int person) => Town.Who(person)?.Job ?? -1;
    public bool HasRingInside() => MapUi.RingInside();

    // ---- windows
    void Rank() { for (int i = 0; i < _order.Count; i++) Window(_order[i]).SetRank(i); }
    public void Raise(Win w) { string n = w.Name; if (_order[^1] == n) return; if (_order[^1] == "Event" && Window("Event").Open && n != "Event" && !n.StartsWith("Card")) return; _order.Remove(n); _order.Add(n); Rank(); }
    public void Toggle(string name) { var w = Window(name); if (w.Open && !w.Folded && _order[^1] == name) w.Close(); else { w.Show2(); if (!ByMouse) Focus(w); } }
    public void WindowClosed(Win w) { if (ByMouse) return; var next = Layers().OfType<Win>().FirstOrDefault(x => x.Open && x != w); Focus(next ?? (Ui0)MapUi); }
    public void CloseAll() { foreach (var n in WindowNames) if (Window(n).Open) Window(n).Close(); Hand.Close(); Selected = -1; MapUi.Refresh(); }
    public void OpenCard(int id)
    {
        if (Town.Who(id) is not { } p) return;
        var cards = new[] { "Card1", "Card2", "Card3" }.Select(n => (CardWin)Window(n)).ToList();
        var c = cards.FirstOrDefault(c => c.Open && c.Who == id) ?? cards.FirstOrDefault(c => !c.Open) ?? cards.OrderBy(c => _order.IndexOf(c.Name)).First();
        c.Show(p); if (!ByMouse) Focus(c);
    }
    public bool AnyOpen => WindowNames.Any(n => Window(n).Open);
    public void OpenWeb(int id) { ((WebWin)Window("Web")).Around(id); if (!ByMouse) Focus(Window("Web")); }

    // ---- focus: every layer moves its own; Q and E or the shoulder buttons go from layer to layer
    public void Focus(Ui0 ui, string id = "") { ByMouse = false; _wantUi = ui; _wantId = id; _wantIn = 2; if (ui is Win w) Raise(w); }
    Ui0? Focusing() => Layers().FirstOrDefault(l => l.Visible && l.Focused != "");
    void Navigate()
    {
        var now = Focusing(); if (now != null) { now.LastFocus = now.Focused; if (now != Menu && Mode != "play") now.GrabFocus(""); }
        if (_wantUi != null && --_wantIn <= 0)
        {
            foreach (var l in Layers()) if (l != _wantUi && l.Focused != "") l.GrabFocus("");
            string id = _wantId == "@first" ? MapUi.FirstAction : _wantId != "" ? _wantId : _wantUi is Win or global::Menu || _wantUi.LastFocus == "" ? _wantUi.FirstFocus : _wantUi.LastFocus;
            var ui = _wantUi; _wantUi = null; if (id != "") try { ui.GrabFocus("#" + id); } catch (Exception) { }   // it may have gone in this very tick, and nothing tells beforehand
        }
        bool nav = Input.IsActionJustPressed("ui_left") || Input.IsActionJustPressed("ui_right") || Input.IsActionJustPressed("ui_up") || Input.IsActionJustPressed("ui_down") || Input.IsActionJustPressed("ui_focus_next");
        if (nav && now == null && Carry != "build" && _wantUi == null) Focus(Mode != "play" ? Menu : Layers().OfType<Win>().FirstOrDefault(w => w.Open && !w.Folded) ?? (Hand.Open ? (Ui0)Hand : MapUi));
        if (Mode == "play")
        {
            int dir = (Input.IsActionJustPressed("next_panel") ? 1 : 0) - (Input.IsActionJustPressed("prev_panel") ? 1 : 0);
            if (dir != 0 && Town.Event == null)
            {
                var ring = new List<Ui0> { MapUi, Hud }; if (Hand.Open) ring.Add(Hand); ring.AddRange(WindowNames.Select(Window).Where(w => w.Open && !w.Folded));
                int i = now == null ? (dir > 0 ? -1 : 0) : ring.IndexOf(now); Focus(ring[Mathf.PosMod(i + dir, ring.Count)]); Audio.PlayOnce(Snd.Tick, bus: "UI");
            }
            if (Input.IsActionJustPressed("hold_time")) SetSpeed(Speed == 0 ? 1 : 0);
            if (Input.IsActionJustPressed("faster")) SetSpeed(Speed >= 4 ? 1 : Speed == 0 ? 1 : Speed * 2);
            if (Input.IsActionJustPressed("ui_cancel")) Back(); else if (Input.IsActionJustPressed("menu")) Open("pause");
        }
        else if (Input.IsActionJustPressed("ui_cancel") || (Mode == "pause" && Input.IsActionJustPressed("menu"))) Menu.Back();
        if (Carry == "build" && !ByMouse)
        {
            var v = Input.GetVector("ui_left", "ui_right", "ui_up", "ui_down"); Ghost += v * 9 / MathF.Max(.4f, Zoomed);
            if (v != Vector2.Zero) LookTo = Ghost; if (Input.IsActionJustPressed("ui_accept") && _wantUi == null) Place();
        }
    }
    void Back()
    {
        if (Carry != "") { Drop(); Audio.PlayOnce(Snd.Tick, bus: "UI"); if (!ByMouse) Focus(MapUi); }
        else if (Selected >= 0) { int s = Selected; Select(-1); if (!ByMouse) Focus(MapUi, "b-" + s); }
        else if (Hand.Open) Hand.Close();
        else if (Layers().OfType<Win>().FirstOrDefault(w => w.Open && w.Name != "Event") is { } w) w.Close();
        else Open("pause");
    }
    public void SetSpeed(int s) { Speed = s; Audio.PlayOnce(Snd.Tick, 0, 1 + s * .1, "UI"); Hud.Refresh(); }

    // ---- camera
    public float Zoomed => Math.Max(W / World.Wide, H / World.High) * Zoom;
    public Vector2 ToScreen(Vector2 p) => (p - Look) * Zoomed + new Vector2(W, H) / 2;
    public Vector2 ToWorld(Vector2 p) => (p - new Vector2(W, H) / 2) / Zoomed + Look;
    void Camera(float dt)
    {
        if (Mode == "title") { float t = Tick / 900f; Look = new Vector2(1280 + 160 * Mathf.Sin(t), 760 + 90 * Mathf.Cos(t * .7f)); Zoom = 1.3f; }
        else if (Mode == "play")
        {
            var v = Input.GetVector("pan_left", "pan_right", "pan_up", "pan_down"); if (v != Vector2.Zero) { Look += v * 620 * dt / Zoomed; LookTo = null; }
            float z = (Input.IsActionPressed("zoom_in") ? 1 : 0) - (Input.IsActionPressed("zoom_out") ? 1 : 0); if (z != 0) Zoom *= 1 + z * dt; 
            if (LookTo is { } to) { var s = ToScreen(to); float mx = W * (Portrait ? .36f : .22f), my = H * .25f; var want = Look; if (s.X < mx) want.X -= (mx - s.X) / Zoomed; if (s.X > W - mx) want.X += (s.X - W + mx) / Zoomed; if (s.Y < my) want.Y -= (my - s.Y) / Zoomed; if (s.Y > H - my) want.Y += (s.Y - H + my) / Zoomed; if (want.DistanceTo(Look) < 2) LookTo = null; else Look = Look.Lerp(want, .12f); }
        }
        Zoom = Math.Clamp(Zoom, 1, 2.6f); var half = new Vector2(W, H) / 2 / Zoomed;
        Look = new Vector2(Math.Clamp(Look.X, half.X, World.Wide - half.X), Math.Clamp(Look.Y, half.Y, World.High - half.Y));
        var eye = GetNode<Camera2D>("Eye"); eye.Position = Look; eye.Zoom = new Vector2(Zoomed, Zoomed);
    }

    // ---- mouse and finger, as far as no control took them
    /// <summary>Only the topmost layer at the mouse may react to it: the controls under a title bar must not.</summary>
    void Shield()
    {
        bool covered = false, busy = _pressed && (DragWindow != null || Lifted || _pan);
        foreach (var l in Layers()) { if (!l.Visible) continue; l.SetInert(covered || (busy && l != Menu)); covered |= l.Covers(Mouse); }
    }
    public override void _Input(InputEvent e)
    {
        if (e is InputEventMouseButton { Button: "left" } b) { ByMouse = true; Mouse = b.Position; if (b.Pressed) Press(Mouse); else Release(Mouse); }
        else if (e is InputEventMouseButton { Button: "right", Pressed: true } && Mode == "play") { ByMouse = true; if (Carry != "" || Selected >= 0) Back(); }
        else if (e is InputEventScreenTouch t) { ByMouse = true; Mouse = t.Position; if (t.Phase == "start") Press(Mouse); else if (t.Phase == "end") Release(Mouse); }
        else if (e is InputEventMouseMotion) { if (Input.MouseMotion.LengthSquared() > 2) ByMouse = true; }
        else if (e is InputEventMouseWheel w && Mode == "play") { var at = ToWorld(Mouse); Zoom = Math.Clamp(Zoom * (1 + w.Delta.Y * .09f), 1, 2.6f); Look += at - ToWorld(Mouse); LookTo = null; }
    }
    void Press(Vector2 p)
    {
        _pressed = true; _pressAt = p; _moved = 0; DragWindow = null; if (Mode != "play") return;
        if (Carry != "") return;                           // the release decides
        foreach (var l in Layers()) if (l.Visible && l.Covers(p)) { l.Grab(p); return; }
        _pan = true; _panFrom = Look; LookTo = null;
    }
    void Pointer()
    {
        Under = -1; if (Mode != "play") return;
        bool map = !Layers().Any(l => l.Visible && l.Covers(Mouse));
        if (map && (Carry is "good" or "person" || Carry == "")) Under = BuildingAt(ToWorld(Mouse))?.Id ?? -1;
        if (_pressed) { _moved = Math.Max(_moved, Mouse.DistanceTo(_pressAt)); if (DragWindow != null) DragWindow.MoveTo(Mouse.X - DragFrom.X, Mouse.Y - DragFrom.Y); else if (_pan && _moved > 5) Look = _panFrom - (Mouse - _pressAt) / Zoomed; }
        if (Carry == "build" && ByMouse) Ghost = ToWorld(Mouse);
    }
    void Release(Vector2 p)
    {
        bool was = _pressed, click = _moved < 8; _pressed = false; bool pan = _pan; _pan = false; DragWindow = null; if (!was || Mode != "play") return;
        if (Carry == "build") { if (click) { Ghost = ToWorld(p); Place(); } }
        else if (Carry != "")
        {
            if (Lifted && click) { Lifted = false; return; }   // a click without a way: it stays in the hand
            bool covered = Layers().Any(l => l.Visible && l.Covers(p)); Lifted = false;
            if (Layers().FirstOrDefault(l => l.Visible && l.Covers(p)) is CardWin card && Carry == "good") Give(card.Who);
            else if (!covered && BuildingAt(ToWorld(p)) is { } b) DropOn(b); else Drop();
        }
        else if (pan && click) { var b = BuildingAt(ToWorld(p)); Select(b == null || b.Id == Selected ? -1 : b.Id); }
    }
    public Building? BuildingAt(Vector2 w) => Town.Buildings.Where(b => MathF.Abs(b.X - w.X) < 82 && w.Y - b.Y is > -78 and < 52).OrderBy(b => new Vector2(b.X, b.Y - 10).DistanceSquaredTo(w)).FirstOrDefault();
    public void Select(int id) { if (Selected == id) return; Selected = id; if (id >= 0) { Audio.PlayOnce(Snd.Tap, bus: "UI"); if (Town.At(id) is { } b) LookTo = new Vector2(b.X, b.Y); } MapUi.Refresh(); if (!ByMouse && id >= 0) Focus(MapUi, "@first"); }

    // ---- carrying goods, people and new buildings
    public void Lift(string what, int id, Vector2 at) { if (what == "good" && Town.Stock[id] < Town.Lot((Good)id)) { No(Lang.T("no.few")); return; } Carry = what; CarryId = id; Lifted = true; LiftFrom = at; Selected = -1; MapUi.Refresh(); Window("Stores").Refresh(); Audio.PlayOnce(Snd.Tap, -2, .8, "UI"); }
    public void PickUp(int good) { if (Carry == "good" && CarryId == good) { Drop(); return; } Lift("good", good, Mouse); Lifted = false; if (Carry != "" && !ByMouse) Focus(MapUi); }
    public void Drop() { bool stores = Carry == "good"; Carry = ""; CarryId = -1; Lifted = false; MapUi.Refresh(); if (stores) Window("Stores").Refresh(); }
    public string UseOf(Building b) => Carry == "good" ? Town.Use((Good)CarryId, b) : Carry == "person" && b.Done && Town.Slots(b.Kind) > 0 ? "use.work" : "";
    public void DropOn(Building b)
    {
        string use = UseOf(b); if (use == "") { No(Lang.T("no.use")); Drop(); return; }
        if (Carry == "person") { if (Town.Who(CarryId) is { } p) Town.Assign(p, b); } else if (!Town.Deliver((Good)CarryId, b)) { No(Lang.T("no.few")); Drop(); return; }
        Audio.PlayOnce(use is "use.repair" or "use.hurry" ? Snd.Hammer : use == "use.sell" ? "coin" : Snd.Drop, -4, 1, "SFX"); GetNode<World>("World").Puff(b, use); int id = b.Id; Drop(); Changed(); if (!ByMouse) Focus(MapUi, "b-" + id);
    }
    void Give(int who) { if (Town.Who(who) is { } p && Town.Gift((Good)CarryId, p)) Audio.PlayOnce(Snd.Good, -4, 1, "SFX"); else No(Lang.T("no.few")); Drop(); Changed(); foreach (var n in new[] { "Card1", "Card2", "Card3" }) if (Window(n).Open) Window(n).Refresh(); }
    public void No(string why) { Hud.Say(why, "bad"); Audio.PlayOnce(Snd.No, -4, 1, "UI"); }

    public void Plan(Kind k) { if (!Town.CanBuild(k)) { No(Lang.T("no.build")); return; } bool keys = !ByMouse; Drop(); Hand.Close(); Carry = "build"; CarryId = (int)k; Ghost = Look; ByMouse = !keys; if (keys) foreach (var l in Layers()) if (l.Focused != "") l.GrabFocus(""); _wantUi = null; }
    bool Dry(float x, float y) { int c = (int)(x / 32), r = (int)(y / 32); return c >= 0 && r >= 0 && c < _landW && r < _land.Length / _landW && _land[r * _landW + c] == '1'; }
    public bool Overland(Vector2 a, Vector2 b) { for (int i = 1; i < 12; i++) { var p = a.Lerp(b, i / 12f); if (!Dry(p.X, p.Y)) return false; } return true; }
    public string Forbids(Kind k, Vector2 p)
    {
        if (p.X < 90 || p.X > World.Wide - 90 || p.Y < 90 || p.Y > World.High - 80) return "spot.edge";
        bool sea = false, land = false; for (int i = 0; i < 12; i++) { var q = p + Vector2.FromAngle(i * Mathf.Tau / 12) * 80; if (Dry(q.X, q.Y)) land = true; else sea = true; }
        if (Town.NeedsShore(k)) { if (!sea || !land) return "spot.shore"; } else if (!Dry(p.X, p.Y) || !Dry(p.X - 45, p.Y + 20) || !Dry(p.X + 45, p.Y + 20)) return "spot.sea";
        return Town.Buildings.Any(b => MathF.Abs(b.X - p.X) < 118 && MathF.Abs(b.Y - p.Y) < 92) ? "spot.near" : "";
    }
    public void Place()
    {
        var k = (Kind)CarryId; if (Forbids(k, Ghost) is { Length: > 0 } why) { No(Lang.T(why)); return; }
        var b = Town.Build(k, Ghost.X, Ghost.Y); Audio.PlayOnce(Snd.Hammer, -1, .9, "SFX"); Drop(); Changed(); GetNode<World>("World").Puff(b, "use.hurry"); if (!ByMouse) Focus(MapUi, "b-" + b.Id);
    }
}
