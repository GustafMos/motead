using System;
using System.Collections.Generic;
using Mote;

/// <summary>The storehouse: goods lie about as heaps. Drag one to a building or a person, or pick it up and choose.</summary>
public partial class StoresWin : Win
{
    int _seen = -1; double _coin;
    // free places in rem, with a turn: a heap is no table cell
    static readonly (float x, float y, float a)[] Spots = { (1.2f, .8f, -4), (10.2f, 1.8f, 3), (19.0f, .7f, -2), (2.0f, 11.2f, 3), (11.0f, 12.3f, -5), (19.6f, 11.0f, 5) };
    public override string FirstFocus => "good-0";
    public Vector2 Middle(int i) => new(X + (Spots[i].x * K + 3) * U, Y + Bar + (Spots[i].y + 3) * U);
    float K => MathF.Min(1, Wd / (28.5f * U));

    public override void Refresh()
    {
        _seen = T.Hour; _coin = T.Coin; var heaps = new List<Variant>();
        for (int i = 0; i < 6; i++)
        {
            var g = (Good)i; var s = Spots[i]; int n = (int)T.Stock[i], lot = Town.Lot(g), many = n < lot ? (n > 0 ? 1 : 0) : Math.Clamp(1 + n / (lot * 2), 1, 5); var pile = new List<Variant>();
            for (int k = 0; k < many; k++) pile.Add(Map(("x", Px((k % 2 * 1.7f + (k > 1 ? .8f : 0) + .6f) * U)), ("y", Px((2.7f - k / 2 * 1.5f) * U)), ("a", k * 7 - 9)));
            heaps.Add(Map(("i", i), ("g", g.ToString().ToLowerInvariant()), ("x", Px(s.x * U * K)), ("y", Px(s.y * U)), ("a", s.a), ("n", n), ("name", Lang.Of(g)), ("pile", pile), ("few", n < lot), ("held", G.Carry == "good" && G.CarryId == i), ("lot", lot), ("price", (int)T.BuyPrice(g)), ("poor", T.Coin < T.BuyPrice(g))));
        }
        SetData("heaps", heaps); SetData("ration", T.Ration);
    }
    public override void Every() { base.Every(); if (Open && Fade == 0 && (T.Hour != _seen || T.Coin != _coin)) Refresh(); }
    protected override void Act(string id)
    {
        if (Pick(id, "good-") is { Length: > 0 } g) G.PickUp(int.Parse(g));
        else if (Pick(id, "buy-") is { Length: > 0 } b) { if (T.Buy((Good)int.Parse(b))) { Audio.PlayOnce("coin", -10, .9, "SFX"); G.Changed(); } else G.No(Lang.T("no.coin")); Refresh(); }
        else if (Pick(id, "ration-") is { Length: > 0 } r) { T.Ration = int.Parse(r); T.Note("log.ration" + r, r == "2" ? "good" : "bad"); Audio.PlayOnce(Snd.Tap, bus: "UI"); G.Changed(); Refresh(); }
    }
    public override bool Grab(Vector2 p)
    {
        if (base.Grab(p)) return true; if (Folded) return false;
        for (int i = 0; i < 6; i++)
        {
            var at = p - new Vector2(X + Spots[i].x * U * K, Y + Bar + Spots[i].y * U);
            if (at.X >= 0 && at.X < 7.6f * U * K && at.Y >= 0 && at.Y < 6.2f * U) { G.Lift("good", i, p); return true; }
        }
        return false;
    }
}
