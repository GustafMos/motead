using System;
using System.Collections.Generic;
using System.Linq;
using Mote;

/// <summary>Above everything: the label that points at things, what hangs at the mouse, and the line that says what to do.</summary>
public partial class Top : Ui0
{
    string _id = ""; int _wait; bool _open; string _hint = "?";
    public override void _Ready() { SetData("tip", false); SetData("carry", ""); }

    public override void Every()
    {
        // whose turn is it? the control under the mouse, or the focused one
        Tip? tip = null; string id = "";
        if (G.Mode == "play" && G.DragWindow == null)
        {
            foreach (var l in new Ui0[] { }.Concat(G.GetChildren<Ui0>()).Where(l => l.Visible && l != this).OrderByDescending(l => l.Layer))
            {
                bool keys = !G.ByMouse; string h = keys ? l.Focused : l.Inert ? "" : l.Hovered; if (h == "") continue; tip = l.TipFor(h, keys); id = l.Name + h; if (tip != null) break;
            }
            if (tip == null && G.ByMouse && G.Under >= 0 && T.At(G.Under) is { } b) { id = "under" + b.Id; tip = G.MapUi.About(b, G.ToScreen(new Vector2(b.X, b.Y - 30)), 34 * G.Zoomed); }
        }
        if (id != _id) { _id = id; _wait = _open || G.Carry != "" ? 3 : 14; }
        if (tip == null) { if (_open) { _open = false; SetData("tip", false); } }
        else if (_wait > 0) _wait--;
        else Point(tip);

        bool carry = G.Carry is "good" or "person" && G.ByMouse; SetData("carry", carry ? G.Carry : "");
        if (carry) { SetData("cx", Px(G.Mouse.X)); SetData("cy", Px(G.Mouse.Y)); SetData("cimg", G.Carry == "good" ? "art/" + ((Good)G.CarryId).ToString().ToLowerInvariant() + ".png" : "art/faces/" + (T.Who(G.CarryId)?.Face ?? 0) + ".png"); SetData("clot", G.Carry == "good" ? Town.Lot((Good)G.CarryId).ToString() : T.Who(G.CarryId)?.First ?? ""); }
        string hint = G.Mode != "play" ? "" : G.Carry == "build" ? Lang.T(G.Forbids((Kind)G.CarryId, G.Ghost) is { Length: > 0 } why ? why : G.ByMouse ? "hint.place" : "hint.placekeys", Lang.Of((Kind)G.CarryId)) : G.Carry == "good" ? Lang.T(G.ByMouse ? "hint.good" : "hint.goodkeys", Lang.Of((Good)G.CarryId)) : G.Carry == "person" ? Lang.T("hint.person", T.Who(G.CarryId)?.First ?? "") : G.Speed == 0 && T.Event == null && !G.AnyOpen && !G.Hand.Open ? Lang.T("hint.held", Key("hold_time")) : "";
        if (hint != _hint) { _hint = hint; SetData("hint", hint); }
    }
    public static string Key(string action) => string.Join(" / ", Input.Bindings(action).Take(2).Select(b => b.Replace("key:", "").Replace("pad:", "Pad ").Replace("Digit", "")));

    /// <summary>The label sits above, below or beside its point, wherever there is room, and its tail always hits the point.</summary>
    void Point(Tip t)
    {
        float w = Math.Min(16.5f * U, G.W - 16), tall = (2.6f + t.Lines.Count * 1.65f) * U; bool side = t.Key == "side" && t.At.X + t.Gap + w < G.W, above = !side && t.At.Y - t.Gap - tall > 6, below = !side && !above; if (below && t.At.Y + t.Gap + tall > G.H) side = true;
        SetData("title", t.Title); SetData("lines", t.Lines); SetData("tw", Px(w)); float x, tx, ty;
        if (side) { bool left = t.At.X + t.Gap + w > G.W; x = left ? t.At.X - t.Gap - w : t.At.X + t.Gap; float y = Math.Clamp(t.At.Y - tall / 2, 6, Math.Max(6, G.H - tall - 6)); SetData("place", "top:" + Px(y) + "px"); tx = left ? x + w : x; ty = Math.Clamp(t.At.Y, y + U, y + tall); }
        else { x = Math.Clamp(t.At.X - w / 2, 8, G.W - w - 8); SetData("place", above ? "bottom:" + Px(G.H - t.At.Y + t.Gap) + "px" : "top:" + Px(t.At.Y + t.Gap) + "px"); tx = Math.Clamp(t.At.X, x + U, x + w - U); ty = above ? t.At.Y - t.Gap : t.At.Y + t.Gap; }
        SetData("tx", Px(x)); SetData("ax", Px(tx - .55f * U)); SetData("ay", Px(ty - .55f * U)); if (!_open) { _open = true; SetData("tip", true); }
    }
}
