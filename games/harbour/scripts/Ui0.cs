using System;
using System.Collections.Generic;
using Mote;

/// <summary>What a pointing label says, and the point it points at.</summary>
public class Tip { public Vector2 At; public float Gap = 14; public string Title = "", Key = ""; public List<Variant> Lines = new(); }

/// <summary>Base of all interface layers: shared data, theme, text size, focus.</summary>
public partial class Ui0 : UILayer
{
    public string LastFocus = "";
    public bool Inert;
    /// <summary>One rem in pixels. A layer that would not fit at a large text size takes a smaller one for itself.</summary>
    protected virtual float U => G.U;
    protected Town T => G.Town;
    public Game G => (Game)GetNode("/root/Game");

    public static Variant Map(params (string, Variant)[] items) { var d = new Dictionary<string, Variant>(); foreach (var (k, v) in items) d[k] = v; return d; }
    public static string Px(float v) => MathF.Round(v, 1).ToString(System.Globalization.CultureInfo.InvariantCulture);
    /// <summary>A number that markup can calculate with.</summary>
    public static Variant N(float v) => Math.Round(v, 1);
    public static string Pick(string id, string prefix) => id.StartsWith(prefix) ? id[prefix.Length..] : "";
    /// <summary>Colour class of a mood.</summary>
    public static string Tone(float v) => v >= 65 ? "good" : v >= 40 ? "mid" : "bad";
    public static Variant Line(string text, string value = "", string tone = "") => Map(("a", text), ("b", value), ("c", tone));
    public static string Signed(float v) => (v > 0 ? "+" : v < 0 ? "−" : "±") + Lang.Num(MathF.Abs(v), "0.#");

    /// <summary>Theme, language or window changed.</summary>
    public virtual void Dress()
    {
        SetData("t", Lang.Ui); SetData("theme", "theme-" + G.Theme + (G.Calm ? " calm" : "")); SetData("tall", G.Portrait);
        SetStyle(":root", "font-size", Px(U) + "px");
    }
    public void SetInert(bool on) { if (on == Inert) return; Inert = on; SetData("inert", on ? "inert" : ""); }
    /// <summary>Does the layer cover this point, so that nothing below should notice the mouse?</summary>
    public virtual bool Covers(Vector2 p) => false;
    /// <summary>A press that no control took: a title bar, a crate. True when it begins a drag.</summary>
    public virtual bool Grab(Vector2 p) => false;
    public virtual Tip? TipFor(string id, bool keys) => null;
    public virtual string FirstFocus => "";
    public virtual void Refresh() { }
    /// <summary>The game was loaded: what is not saved has to be made again.</summary>
    public virtual void Every() { }
}
