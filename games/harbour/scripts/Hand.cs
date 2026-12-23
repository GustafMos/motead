using System;
using System.Collections.Generic;
using Mote;

/// <summary>Building plans, held like a hand of playing cards.</summary>
public partial class Hand : Ui0
{
    public bool Open; int _coin = -1, _timber = -1;
    public override string FirstFocus => "plan-0";
    public override void _Ready() { SetData("inert", ""); Visible = false; Clicked += OnClicked; }
    public void Deal() { G.Select(-1); Open = true; Visible = true; _coin = -1; Audio.PlayOnce(Snd.Paper, -6, 1.2, "UI"); Dress(); if (!G.ByMouse) G.Focus(this); }
    public void Close() { if (!Open) return; Open = false; Visible = false; GrabFocus(""); Audio.PlayOnce(Snd.Paper, -10, .9, "UI"); if (!G.ByMouse) G.Focus(G.Hud, "dock-build"); }
    public override void Dress() { base.Dress(); if (Open) Refresh(); }
    float CardW => 8.6f * U;
    public override void Refresh()
    {
        _coin = (int)T.Coin; _timber = (int)T.Stock[3]; var l = new List<Variant>(); float gap = Math.Min(7.3f * U, (G.W - CardW - 1.5f * U) / 8), mid = G.Portrait ? G.W / 2 : Math.Max(G.W / 2, 11.5f * U + gap * 4 + CardW / 2);
        for (int i = 0; i < 9; i++)
        {
            var k = (Kind)i; float o = i - 4; var (t, c) = Town.Cost(k); float y = G.H - (G.Portrait ? 25.5f : 15.2f) * U + o * o * .13f * U;
            l.Add(Map(("i", i), ("x", Px(mid + o * gap - CardW / 2)), ("y", Px(y)), ("a", Px(o * 3.2f)), ("n", Lang.Of(k)), ("img", k.ToString().ToLowerInvariant()), ("timber", t), ("coin", c), ("say", Lang.T("plan." + k)), ("off", !T.CanBuild(k)), ("wait", i * 22)));
        }
        SetData("cards", l);
    }
    public override void Every() { if (Open && G.Mode != "play") { Open = false; Visible = false; } if (Open && ((int)T.Coin != _coin || (int)T.Stock[3] != _timber)) Refresh(); }
    void OnClicked(string id) { if (Pick(id, "plan-") is { Length: > 0 } i) G.Plan((Kind)int.Parse(i)); }
}
