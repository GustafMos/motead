using System.Collections.Generic;
using Mote;

/// <summary>Something happens and the town waits for an answer. Each choice says what it costs and does.</summary>
public partial class EventWin : Win
{
    public override string FirstFocus { get { for (int i = 0; i < (T.Event?.Options ?? 0); i++) if (T.CanChoose(i)) return "choose-" + i; return "choose-0"; } }
    protected override string Heading => T.Event == null ? "" : Lang.T("ev." + T.Event.Key + ".title");
    public override void _Ready() { base._Ready(); SetData("fixed", true); }

    public override void Show2() { if (T.Event is { } e) Rems = new Vector2(36, 9.4f + e.Options * 3.9f + (e.A >= 0 ? 2.6f : 0)); Placed = false; base.Show2(); }

    public override void Refresh()
    {
        if (T.Event is not { } e) return; var a = T.Who(e.A); var b = T.Who(e.B); var at = T.At(e.Place);
        SetData("heading", Heading); SetData("text", Lang.T("ev." + e.Key + ".text", a?.Name ?? "", b?.Name ?? "", at == null ? "" : Lang.Of(at.Kind)));
        var faces = new List<Variant>(); if (a != null) faces.Add(Map(("face", a.Face), ("name", a.First), ("id", a.Id), ("a", -5))); if (b != null) faces.Add(Map(("face", b.Face), ("name", b.First), ("id", b.Id), ("a", 4))); SetData("faces", faces);
        var l = new List<Variant>(); for (int i = 0; i < e.Options; i++) l.Add(Map(("i", i), ("say", Lang.T($"ev.{e.Key}.o{i}")), ("does", Lang.T($"ev.{e.Key}.e{i}")), ("off", !T.CanChoose(i)))); SetData("choices", l);
    }
    /// <summary>The town waits: nothing below may be touched.</summary>
    public override bool Covers(Vector2 p) => Open;
    public override bool Grab(Vector2 p) => base.Covers(p) && base.Grab(p);
    protected override void Act(string id)
    {
        if (Pick(id, "choose-") is { Length: > 0 } c) { T.Choose(int.Parse(c)); Audio.PlayOnce(Snd.Drop, -3, 1, "UI"); Close(); G.Changed(); }
        else if (Pick(id, "who-") is { Length: > 0 } w) G.OpenCard(int.Parse(w));
    }
}
