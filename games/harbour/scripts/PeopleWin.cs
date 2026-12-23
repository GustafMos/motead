using System;
using System.Collections.Generic;
using System.Linq;
using Mote;

/// <summary>Everyone in town. Only the rows in sight are in the markup; two spacers stand for the rest.</summary>
public partial class PeopleWin : Win
{
    string _sort = "mood", _filter = "all", _find = ""; bool _down;
    int _first = -1, _lastFirst = -1, _seenHour = -1;
    List<int> _ids = new();
    float Row => MathF.Round(2.7f * U);
    float ListTop => Bar + 6.1f * U;
    public override string FirstFocus => _ids.Count > 0 ? "row-" + _ids[Math.Min(_ids.Count - 1, Math.Max(0, _first))] : "find";
    protected override string Heading => Lang.T("people") + "  " + T.People.Count;

    /// <summary>Open the list with one of its filters, or the people of a building: "at:7".</summary>
    public void Filter(string f) { _filter = f; _first = -1; SetData("filter", f.StartsWith("at:") ? "at" : f); Show2(); }

    public override void Refresh()
    {
        SetData("heading", Heading); _seenHour = T.Hour;
        IEnumerable<Person> l = T.People;
        if (_filter == "unhappy") l = l.Where(p => p.Mood < 40); else if (_filter == "idle") l = l.Where(p => p.Adult && p.Job < 0);
        else if (_filter == "sick") l = l.Where(p => p.Sick); else if (_filter == "homeless") l = l.Where(p => p.Home < 0);
        else if (_filter.StartsWith("at:")) { int b = int.Parse(_filter[3..]); l = l.Where(p => p.Job == b || p.Home == b); }
        if (_find != "") l = l.Where(p => p.Name.Contains(_find, StringComparison.OrdinalIgnoreCase));
        l = _sort switch { "name" => l.OrderBy(p => p.Family, StringComparer.Ordinal).ThenBy(p => p.First, StringComparer.Ordinal), "age" => l.OrderBy(p => p.Age).ThenBy(p => p.Id), "job" => l.OrderBy(p => Job(p), StringComparer.Ordinal).ThenBy(p => p.Id), _ => l.OrderBy(p => p.Mood).ThenBy(p => p.Id) };
        _ids = l.Select(p => p.Id).ToList(); if (_down) _ids.Reverse();
        foreach (var s in new[] { "name", "age", "job", "mood" }) SetData("s_" + s, _sort == s ? (_down ? "▼" : "▲") : "");
        SetData("count", Lang.T("shown", _ids.Count, T.People.Count)); SetData("lh", Px(Ht - ListTop - .6f * U)); SetData("rowh", Px(Row)); SetData("empty", _ids.Count == 0);
        _lastFirst = -1; Rows();
    }
    string Job(Person p) => p.Age < 15 ? Lang.T("child") : p.Age >= 70 ? Lang.T("elder") : T.At(p.Job) is { } b ? Lang.T("job." + b.Kind) : Lang.T("idle");

    void Rows()
    {
        float scroll = Overrides.TryGetValue("list", out var o) && o.AsDictionary().TryGetValue("scroll", out var s) ? s.AsVector2().Y : 0;
        int fit = (int)((Ht - ListTop) / Row) + 12; _first = Math.Clamp((int)(scroll / Row) - 5, 0, Math.Max(0, _ids.Count - fit)); _first -= _first % 2;
        if (_first == _lastFirst) return;
        _lastFirst = _first; int to = Math.Min(_ids.Count, _first + fit); var rows = new List<Variant>();
        for (int i = _first; i < to; i++)
        {
            if (T.Who(_ids[i]) is not { } p) continue;
            rows.Add(Map(("id", p.Id), ("name", p.Name), ("face", p.Face), ("age", p.Age), ("job", Job(p)), ("mood", (int)p.Mood), ("tone", Tone(p.Mood)), ("sick", p.Sick), ("odd", i % 2 == 1)));
        }
        SetData("before", Px(_first * Row)); SetData("after", Px((_ids.Count - to) * Row)); SetData("rows", rows);
    }
    public override void Every() { base.Every(); if (!Open || Folded) return; if (T.Hour != _seenHour && G.Tick % 20 == 0) Refresh(); else Rows(); }
    protected override void Act(string id)
    {
        if (Pick(id, "row-") is { Length: > 0 } r) { G.OpenCard(int.Parse(r)); return; }
        if (Pick(id, "sort-") is { Length: > 0 } s) { if (_sort == s) _down = !_down; else { _sort = s; _down = false; } Audio.PlayOnce(Snd.Tick, bus: "UI"); Refresh(); }
    }
    protected override void OnChanged(string id, Variant v)
    {
        if (id == "find") { _find = v.AsString().Trim(); Refresh(); } else if (id == "filter" && v.AsString() != "at") { _filter = v.AsString(); Refresh(); }
    }
}
