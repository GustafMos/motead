using System;
using System.Collections.Generic;
using Mote;

/// <summary>A paper card that can be dragged, folded, stacked and closed. Each window is a layer of its own, so a
/// change in one does not lay out the others, and its `Ink` canvas right above it carries drawn curves.</summary>
public partial class Win : Ui0
{
    [Export] public string Title = "", Icon = "";
    [Export] public Vector2 Rems = new(30, 34);
    [Export] public Vector2 Home = new(.5f, .5f);          // free space left of and above it, 0..1
    public bool Open, Folded, Placed;
    public float X, Y, Wd, Ht;
    public int Rank, Fade;                                 // Fade: ticks until it is really gone
    protected CanvasLayer Ink = null!;
    protected virtual string Heading => Lang.T(Title);
    protected override float U => MathF.Min(G.U, MathF.Min(G.H * (G.Portrait ? .74f : .94f) / Rems.Y, (G.W - 20) / Rems.X));
    public float Rem => U;
    protected float Bar => 2.9f * U;

    public override void _Ready()
    {
        Ink = new CanvasLayer { Name = Name + "Ink", Visible = false };
        GetParent().CallDeferred("add_child", Ink);
        Visible = false; SetData("icon", Icon); SetData("state", "closed"); SetData("inert", "");
        Clicked += OnClicked; Changed += OnChanged;
    }

    public override void Dress()
    {
        base.Dress();
        Wd = Rems.X * U; Ht = Rems.Y * U;
        if (G.Portrait) Wd = G.W - 20;
        if (!Placed) { X = (G.W - Wd) * Home.X; Y = G.Portrait ? G.H - Ht - 12 : (G.H - Ht) * Home.Y; }
        Clamp(); SetData("heading", Heading); Place(); if (Open) Refresh();
    }
    void Clamp() { X = Math.Clamp(X, 40 - Wd, G.W - 60); Y = Math.Clamp(Y, 6, G.H - Bar); if (Wd > G.W * .7f) X = Math.Clamp(X, Math.Min(6, G.W - Wd - 6), Math.Max(6, G.W - Wd - 6)); }
    protected void Place()
    {
        SetData("x", Px(X)); SetData("y", Px(Y)); SetData("w", Px(Wd)); SetData("h", Px(Folded ? Bar : Ht)); SetData("bh", Px(Ht - Bar)); SetData("folded", Folded);
        if (IsInstanceValid(Ink)) { Ink.Offset = new Vector2(X, Y); Ink.Visible = Open && !Folded && Fade == 0; }
    }
    public void SetRank(int r) { Rank = r; Layer = 30 + r * 2; if (IsInstanceValid(Ink)) Ink.Layer = 31 + r * 2; }

    public virtual void Show2()
    {
        if (!Open) { Open = true; Folded = false; Visible = true; Fade = G.Calm ? 1 : 14; SetData("state", "closed"); Audio.PlayOnce(Snd.Paper, -8, 1.05, "UI"); Dress(); }
        else if (Folded) Fold();
        G.Raise(this);
    }
    public virtual void Close()
    {
        if (!Open) return;
        Open = false; Fade = G.Calm ? 1 : 12; SetData("state", "closed"); if (IsInstanceValid(Ink)) Ink.Visible = false; GrabFocus("");
        Audio.PlayOnce(Snd.Paper, -10, .85, "UI"); G.WindowClosed(this);
    }
    public void Fold() { Folded = !Folded; Audio.PlayOnce(Snd.Paper, -10, Folded ? .9 : 1.1, "UI"); if (Folded) Ink.Visible = false; Fade = 10; Place(); }
    public void MoveTo(float x, float y) { X = x; Y = y; Placed = true; Clamp(); Place(); }

    public override void Every()
    {
        if (Fade <= 0) return;
        if (Fade == 13 || (Fade == 1 && Open)) SetData("state", "");
        if (--Fade == 0) { if (!Open) Visible = false; else Place(); }
    }
    public override bool Covers(Vector2 p) => Open && p.X >= X && p.X <= X + Wd && p.Y >= Y - .3f * U && p.Y <= Y + (Folded ? Bar : Ht);
    public override bool Grab(Vector2 p)
    {
        G.Raise(this);
        if (p.Y > Y + Bar) return false;
        G.DragWindow = this; G.DragFrom = p - new Vector2(X, Y); return true;
    }
    protected virtual void OnClicked(string id)
    {
        if (id == "close") Close(); else if (id == "fold") Fold(); else Act(id);
        G.Raise(this);
    }
    protected virtual void Act(string id) { }
    protected virtual void OnChanged(string id, Variant value) { }

    // drawn lines are kept and used again
    protected Line2D Stroke(int i, Vector2[] pts, Color c, float width)
    {
        string name = "L" + i; var l = Ink.GetNodeOrNull<Line2D>(name);
        if (l == null) { l = new Line2D { Name = name }; Ink.AddChild(l); }
        l.Points = new List<Vector2>(pts); l.DefaultColor = c; l.Width = width; l.Visible = true; return l;
    }
    protected void HideFrom(int i) { while (Ink.GetNodeOrNull<Line2D>("L" + i) is { } l) { l.Visible = false; i++; } }
    public static Vector2[] Bezier(Vector2 a, Vector2 m, Vector2 b, int n = 16)
    {
        var o = new Vector2[n + 1];
        for (int i = 0; i <= n; i++) { float t = i / (float)n; o[i] = a * ((1 - t) * (1 - t)) + m * (2 * t * (1 - t)) + b * (t * t); }
        return o;
    }
}

/// <summary>Sounds of the interface, as numbers for the synthesiser.</summary>
public static class Snd
{
    public static Variant Paper => Ui0.Map(("wave", "noise"), ("attack", .01), ("hold", .01), ("decay", .13), ("low_pass", 5200), ("low_pass_end", 900), ("high_pass", 500), ("volume", .5));
    public static Variant Tap => Ui0.Map(("wave", "triangle"), ("freq", 620), ("freq_end", 420), ("decay", .06), ("volume", .4));
    public static Variant Tick => Ui0.Map(("wave", "sine"), ("freq", 900), ("decay", .025), ("volume", .15));
    public static Variant Drop => Ui0.Map(("wave", "sine"), ("freq", 190), ("freq_end", 80), ("freq_time", .07), ("decay", .16), ("volume", .6), ("layers", new List<Variant> { Ui0.Map(("wave", "noise"), ("decay", .05), ("low_pass", 1800), ("volume", .4)) }));
    public static Variant Bell => Ui0.Map(("preset", "bell"), ("freq", 523), ("decay", 1.4), ("volume", .35));
    public static Variant Good => Ui0.Map(("wave", "triangle"), ("freq", 523), ("arp", new List<Variant> { 1, 1.26, 1.5 }), ("arp_time", .07), ("decay", .3), ("volume", .35));
    public static Variant Bad => Ui0.Map(("wave", "triangle"), ("freq", 330), ("arp", new List<Variant> { 1, .84 }), ("arp_time", .12), ("decay", .35), ("low_pass", 1800), ("volume", .4));
    public static Variant No => Ui0.Map(("wave", "square"), ("freq", 150), ("decay", .1), ("low_pass", 900), ("volume", .35));
    public static Variant Hammer => Ui0.Map(("wave", "noise"), ("decay", .05), ("low_pass", 2600), ("volume", .6), ("layers", new List<Variant> { Ui0.Map(("wave", "sine"), ("freq", 240), ("freq_end", 130), ("decay", .08), ("volume", .7)) }));
}
