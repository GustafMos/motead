using System;
using System.Globalization;
using System.Runtime.InteropServices;

namespace Mote;

/// <summary>Color with channels in 0..1. A CSS hex text such as <c>"#ff8800"</c> converts by itself.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct Color : IEquatable<Color>
{
    public float R, G, B, A;

    public Color(float r, float g, float b, float a = 1) { R = r; G = g; B = b; A = a; }
    public Color(Color c, float a) { this = c; A = a; }
    /// <summary><c>#rgb</c>, <c>#rrggbb</c>, <c>#rrggbbaa</c> or a name from <see cref="Colors"/>.</summary>
    public Color(string text) => this = Parse(text);
    public static implicit operator Color(string text) => Parse(text);

    static Color Parse(string text)
    {
        var s = text.AsSpan().Trim();
        if (s.Length > 0 && s[0] == '#')
        {
            s = s[1..];
            if (uint.TryParse(s, NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture, out var v))
            {
                float C(int shift, uint mask) => (v >> shift & mask) / (float)mask;
                switch (s.Length)
                {
                    case 3: return new(C(8, 15), C(4, 15), C(0, 15));
                    case 4: return new(C(12, 15), C(8, 15), C(4, 15), C(0, 15));
                    case 6: return new(C(16, 255), C(8, 255), C(0, 255));
                    case 8: return new(C(24, 255), C(16, 255), C(8, 255), C(0, 255));
                }
            }
        }
        else if (Colors.Find(text.Trim()) is { } c) return c;
        throw new FormatException($"`{text}` is not a color. Write \"#rrggbb\", \"#rrggbbaa\" or a CSS name such as \"tomato\".");
    }

    /// <summary>From hue, saturation and value in 0..1.</summary>
    public static Color FromHsv(float h, float s, float v, float a = 1)
    {
        h = Mathf.PosMod(h, 1f) * 6;
        float f = h - Mathf.Floor(h), p = v * (1 - s), q = v * (1 - s * f), t = v * (1 - s * (1 - f));
        return (int)h switch { 0 => new(v, t, p, a), 1 => new(q, v, p, a), 2 => new(p, v, t, a), 3 => new(p, q, v, a), 4 => new(t, p, v, a), _ => new(v, p, q, a) };
    }
    public readonly Color Lerp(Color to, float weight) => new(Mathf.Lerp(R, to.R, weight), Mathf.Lerp(G, to.G, weight), Mathf.Lerp(B, to.B, weight), Mathf.Lerp(A, to.A, weight));
    public readonly Color Lightened(float amount) => new(R + (1 - R) * amount, G + (1 - G) * amount, B + (1 - B) * amount, A);
    public readonly Color Darkened(float amount) => new(R * (1 - amount), G * (1 - amount), B * (1 - amount), A);
    public static Color operator *(Color a, Color b) => new(a.R * b.R, a.G * b.G, a.B * b.B, a.A * b.A);
    public static Color operator *(Color a, float s) => new(a.R * s, a.G * s, a.B * s, a.A * s);
    public static Color operator +(Color a, Color b) => new(a.R + b.R, a.G + b.G, a.B + b.B, a.A + b.A);
    public static bool operator ==(Color a, Color b) => a.R == b.R && a.G == b.G && a.B == b.B && a.A == b.A;
    public static bool operator !=(Color a, Color b) => !(a == b);
    public override readonly bool Equals(object? o) => o is Color c && this == c;
    public readonly bool Equals(Color c) => this == c;
    public override readonly int GetHashCode() => new Vector4(R, G, B, A).GetHashCode();
    public readonly string ToHtml(bool alpha = true)
    {
        static int B8(float x) => Mathf.RoundToInt(Mathf.Clamp(x, 0f, 1f) * 255);
        var rgb = $"{B8(R):x2}{B8(G):x2}{B8(B):x2}";
        return alpha ? $"{rgb}{B8(A):x2}" : rgb;
    }
    public override readonly string ToString() => "#" + ToHtml(A != 1);
}
