using System.Collections.Generic;
using Mote;

/// <summary>Texts in the chosen language, from ui/lang/*.json.</summary>
public static class Lang
{
    public static string Code = "en";
    [NotSaved] static Dictionary<string, Variant>? _ui, _text;
    [NotSaved] static string _loaded = "";

    static void Need()
    {
        if (_loaded == Code && _text != null) return;
        var all = GD.LoadJson(Code == "de" ? "ui/lang/de.json" : "ui/lang/en.json").AsDictionary();
        _ui = all["ui"].AsDictionary(); _text = all["text"].AsDictionary(); _loaded = Code;
    }
    /// <summary>The map that the markup uses as {{t.name}}.</summary>
    public static Variant Ui { get { Need(); return _ui; } }
    public static string T(string key, params object[] args)
    {
        Need(); string s = _text!.TryGetValue(key, out var v) || _ui!.TryGetValue(key, out v) ? v.AsString() : "[" + key + "]";
        for (int i = 0; i < args.Length; i++) s = s.Replace("{" + i + "}", args[i].ToString());
        return s;
    }
    public static string Num(double v, string format) { string s = v.ToString(format, System.Globalization.CultureInfo.InvariantCulture); return Code == "de" ? s.Replace('.', ',') : s; }
    public static string Of(Kind k) => T("kind." + k);
    public static string Of(Good g) => T("good." + g);
    public static string Of(Sky s) => T("sky." + s);
    static string Plain(string a) => a.StartsWith('@') ? a[(a.IndexOf('|') + 1)..] : a.StartsWith('#') ? T("kind." + a[1..]) : a.StartsWith('$') ? T(a[1..]) : a;
    /// <summary>"6 am on day 3" in the way of the language.</summary>
    public static string When(int hour) => T("when", hour / 24 + 1, (hour % 24).ToString("00"));
    public static string Text(Entry e) { string s = T(e.Key); for (int i = 0; i < e.Args.Count; i++) s = s.Replace("{" + i + "}", Plain(e.Args[i])); return s; }

    /// <summary>A sentence as pieces, so that names in it can be links and kinds and goods can be set in bold.</summary>
    public static List<Variant> Rich(Entry e, string prefix)
    {
        var o = new List<Variant>(); string s = T(e.Key); int from = 0, n = 0;
        void Piece(string text, string cls, int person) { if (text != "") o.Add(Ui0.Map(("s", text), ("c", cls), ("id", prefix + e.Serial + "-" + n++ + "-" + person))); }
        while (from < s.Length)
        {
            int a = s.IndexOf('{', from); if (a < 0) { Piece(s[from..], "", -1); break; }
            int b = s.IndexOf('}', a), i = int.Parse(s[(a + 1)..b]); Piece(s[from..a], "", -1);
            string arg = i < e.Args.Count ? e.Args[i] : ""; int p = arg.StartsWith('@') ? int.Parse(arg[1..arg.IndexOf('|')]) : -1;
            Piece(Plain(arg), p >= 0 ? "name" : "strong", p); from = b + 1;
        }
        return o;
    }
}
