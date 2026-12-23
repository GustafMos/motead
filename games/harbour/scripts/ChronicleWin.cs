using System.Collections.Generic;
using Mote;

/// <summary>What happened, newest first. Names in the sentences open the person.</summary>
public partial class ChronicleWin : Win
{
    int _seen = -1;
    public override string FirstFocus => "list";
    public override void Refresh()
    {
        _seen = T.NextEntry; var l = new List<Variant>();
        for (int i = T.Log.Count - 1; i >= 0 && l.Count < 70; i--) { var e = T.Log[i]; l.Add(Map(("when", Lang.When(e.Hour)), ("tone", e.Tone), ("say", Lang.Rich(e, "c")))); }
        SetData("entries", l); SetData("lh", Px(Ht - Bar - 1.2f * U));
    }
    public override void Every() { base.Every(); if (Open && Fade == 0 && T.NextEntry != _seen) Refresh(); }
    protected override void Act(string id) { if (id.StartsWith('c') && id.LastIndexOf('-') is > 0 and var i && int.TryParse(id[(i + 1)..], out int p)) G.OpenCard(p); }
}
