using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Mote;

/// <summary>
/// Any value that the engine understands: numbers, text, vectors, colors, nodes, and lists and
/// maps of them. Plain values convert to it by themselves; read it back with a cast,
/// <c>(float)v</c>, or with <see cref="To{T}"/>.
/// </summary>
[StructLayout(LayoutKind.Explicit)]
public readonly struct Variant : IEquatable<Variant>
{
    public enum Type : byte { Nil, Bool, Int, Float, String, Vector2, Vector3, Vector4, Quaternion, Color, Node, List, Map }

    [FieldOffset(0)] internal readonly object? O;
    [FieldOffset(8)] internal readonly Vector4 V;
    [FieldOffset(8)] internal readonly long I;
    [FieldOffset(8)] internal readonly double D;
    [FieldOffset(24)] public readonly Type VariantType;

    Variant(Type t, object? o) { Unsafe.SkipInit(out this); V = default; O = o; VariantType = o == null ? Type.Nil : t; }
    Variant(Type t, long i) { Unsafe.SkipInit(out this); V = default; O = null; I = i; VariantType = t; }
    Variant(double d) { Unsafe.SkipInit(out this); V = default; O = null; D = d; VariantType = Type.Float; }
    internal Variant(Type t, float x, float y, float z = 0, float w = 0) { Unsafe.SkipInit(out this); O = null; V = new(x, y, z, w); VariantType = t; }

    public static implicit operator Variant(bool v) => new(Type.Bool, v ? 1 : 0);
    public static implicit operator Variant(int v) => new(Type.Int, v);
    public static implicit operator Variant(uint v) => new(Type.Int, v);
    public static implicit operator Variant(long v) => new(Type.Int, v);
    public static implicit operator Variant(float v) => new(v);
    public static implicit operator Variant(double v) => new(v);
    public static implicit operator Variant(string? v) => new(Type.String, v);
    public static implicit operator Variant(Vector2 v) => new(Type.Vector2, v.X, v.Y);
    public static implicit operator Variant(Vector2I v) => new(Type.Vector2, v.X, v.Y);
    public static implicit operator Variant(Vector3 v) => new(Type.Vector3, v.X, v.Y, v.Z);
    public static implicit operator Variant(Vector3I v) => new(Type.Vector3, v.X, v.Y, v.Z);
    public static implicit operator Variant(Vector4 v) => new(Type.Vector4, v.X, v.Y, v.Z, v.W);
    public static implicit operator Variant(Quaternion v) => new(Type.Quaternion, v.X, v.Y, v.Z, v.W);
    public static implicit operator Variant(Color v) => new(Type.Color, v.R, v.G, v.B, v.A);
    public static implicit operator Variant(Node? v) => new(Type.Node, v);
    public static implicit operator Variant(PackedScene? v) => new(Type.String, v?.ResourcePath);
    public static implicit operator Variant(List<Variant>? v) => new(Type.List, v);
    public static implicit operator Variant(Variant[]? v) => new(Type.List, v == null ? null : new List<Variant>(v));
    public static implicit operator Variant(Dictionary<string, Variant>? v) => new(Type.Map, v);
    public static Variant FromList<T>(IEnumerable<T>? items) => items == null ? default : new Variant(Type.List, items.Select(From).ToList());
    public static Variant FromEnum<T>(T value) where T : struct, Enum => value.ToString();

    public static explicit operator bool(Variant v) => v.To<bool>();
    public static explicit operator int(Variant v) => v.To<int>();
    public static explicit operator long(Variant v) => v.To<long>();
    public static explicit operator float(Variant v) => v.To<float>();
    public static explicit operator double(Variant v) => v.To<double>();
    public static explicit operator string(Variant v) => v.To<string>();
    public static explicit operator Vector2(Variant v) => v.To<Vector2>();
    public static explicit operator Vector3(Variant v) => v.To<Vector3>();
    public static explicit operator Vector4(Variant v) => v.To<Vector4>();
    public static explicit operator Quaternion(Variant v) => v.To<Quaternion>();
    public static explicit operator Color(Variant v) => v.To<Color>();
    public static explicit operator Node?(Variant v) => v.AsNode();

    public bool IsNil => VariantType == Type.Nil;
    /// <summary>Entry of a map; nil when it is missing or this is not a map.</summary>
    public Variant this[string key] => O is Dictionary<string, Variant> m && m.TryGetValue(key, out var v) ? v : default;
    /// <summary>Item of a list; nil when it is missing or this is not a list.</summary>
    public Variant this[int i] => O is List<Variant> l && (uint)i < (uint)l.Count ? l[i] : default;

    // Lenient readers: a value of another kind gives zero, empty or null.
    public bool AsBool() => VariantType switch { Type.Bool or Type.Int => I != 0, Type.Float => D != 0, Type.Nil => false, _ => true };
    public long AsInt64() => VariantType switch { Type.Bool or Type.Int => I, Type.Float => (long)D, _ => 0 };
    public int AsInt32() => (int)AsInt64();
    public double AsDouble() => VariantType switch { Type.Float => D, Type.Bool or Type.Int => I, _ => 0 };
    public float AsSingle() => (float)AsDouble();
    public string AsString() => O as string ?? "";
    public Node? AsNode() => O as Node;
    public List<Variant> AsList() => O as List<Variant> ?? new();
    public Dictionary<string, Variant> AsDictionary() => O as Dictionary<string, Variant> ?? new();
    public Vector2 AsVector2() => new(V4(2).X, V4(2).Y);
    public Vector3 AsVector3() { var v = V4(3); return new(v.X, v.Y, v.Z); }
    public Color AsColor() => O is string s ? new Color(s) : C(V4(4));
    static Color C(Vector4 v) => new(v.X, v.Y, v.Z, v.W);

    /// <summary>Numbers of a vector, or of a list [x, y, ...] as written in scene files.</summary>
    Vector4 V4(int n)
    {
        if (VariantType is >= Type.Vector2 and <= Type.Color) return V;
        Vector4 r = default;
        if (n == 4) r.W = 1;
        if (O is List<Variant> l)
            for (var i = 0; i < Math.Min(n, l.Count); i++) r[i] = l[i].AsSingle();
        return r;
    }

    public static Variant From<T>(T v)
    {
        if (typeof(T) == typeof(Variant)) return Unsafe.As<T, Variant>(ref v);
        if (typeof(T) == typeof(bool)) return Unsafe.As<T, bool>(ref v);
        if (typeof(T) == typeof(int)) return Unsafe.As<T, int>(ref v);
        if (typeof(T) == typeof(uint)) return Unsafe.As<T, uint>(ref v);
        if (typeof(T) == typeof(long)) return Unsafe.As<T, long>(ref v);
        if (typeof(T) == typeof(ulong)) return (long)Unsafe.As<T, ulong>(ref v);
        if (typeof(T) == typeof(byte)) return (int)Unsafe.As<T, byte>(ref v);
        if (typeof(T) == typeof(sbyte)) return (int)Unsafe.As<T, sbyte>(ref v);
        if (typeof(T) == typeof(short)) return (int)Unsafe.As<T, short>(ref v);
        if (typeof(T) == typeof(ushort)) return (int)Unsafe.As<T, ushort>(ref v);
        if (typeof(T) == typeof(float)) return Unsafe.As<T, float>(ref v);
        if (typeof(T) == typeof(double)) return Unsafe.As<T, double>(ref v);
        if (typeof(T) == typeof(char)) return Unsafe.As<T, char>(ref v).ToString();
        if (typeof(T) == typeof(Vector2)) return Unsafe.As<T, Vector2>(ref v);
        if (typeof(T) == typeof(Vector2I)) return Unsafe.As<T, Vector2I>(ref v);
        if (typeof(T) == typeof(Vector3)) return Unsafe.As<T, Vector3>(ref v);
        if (typeof(T) == typeof(Vector3I)) return Unsafe.As<T, Vector3I>(ref v);
        if (typeof(T) == typeof(Vector4)) return Unsafe.As<T, Vector4>(ref v);
        if (typeof(T) == typeof(Quaternion)) return Unsafe.As<T, Quaternion>(ref v);
        if (typeof(T) == typeof(Color)) return Unsafe.As<T, Color>(ref v);
        return v switch
        {
            null => default,
            string s => s,
            Node n => n,
            PackedScene p => p,
            List<Variant> l => l,
            Dictionary<string, Variant> m => m,
            Enum e => e.ToString(),
            _ => v.ToString(),
        };
    }

    /// <summary>Convert, or throw with a text that says what was expected and what was there.</summary>
    public T To<T>()
    {
        if (typeof(T) == typeof(Variant)) { var x = this; return Unsafe.As<Variant, T>(ref x); }
        if (typeof(T) == typeof(bool)) { if (VariantType is Type.Bool or Type.Int) { var x = I != 0; return Unsafe.As<bool, T>(ref x); } throw Bad("bool"); }
        if (typeof(T) == typeof(float)) { var x = (float)Number("float"); return Unsafe.As<float, T>(ref x); }
        if (typeof(T) == typeof(double)) { var x = Number("double"); return Unsafe.As<double, T>(ref x); }
        if (typeof(T) == typeof(int)) { var x = (int)Whole(int.MinValue, int.MaxValue); return Unsafe.As<int, T>(ref x); }
        if (typeof(T) == typeof(uint)) { var x = (uint)Whole(0, uint.MaxValue); return Unsafe.As<uint, T>(ref x); }
        if (typeof(T) == typeof(long)) { var x = Whole(long.MinValue, long.MaxValue); return Unsafe.As<long, T>(ref x); }
        if (typeof(T) == typeof(ulong)) { var x = (ulong)Whole(long.MinValue, long.MaxValue); return Unsafe.As<ulong, T>(ref x); }
        if (typeof(T) == typeof(byte)) { var x = (byte)Whole(0, 255); return Unsafe.As<byte, T>(ref x); }
        if (typeof(T) == typeof(sbyte)) { var x = (sbyte)Whole(-128, 127); return Unsafe.As<sbyte, T>(ref x); }
        if (typeof(T) == typeof(short)) { var x = (short)Whole(short.MinValue, short.MaxValue); return Unsafe.As<short, T>(ref x); }
        if (typeof(T) == typeof(ushort)) { var x = (ushort)Whole(0, ushort.MaxValue); return Unsafe.As<ushort, T>(ref x); }
        if (typeof(T) == typeof(char)) { if (O is string { Length: 1 } s) { var x = s[0]; return Unsafe.As<char, T>(ref x); } throw Bad("one character"); }
        if (typeof(T) == typeof(Vector2)) { var v = Vec(2, "Vector2 [x, y]"); var x = new Vector2(v.X, v.Y); return Unsafe.As<Vector2, T>(ref x); }
        if (typeof(T) == typeof(Vector2I)) { var v = Vec(2, "Vector2I [x, y]"); var x = new Vector2I((int)v.X, (int)v.Y); return Unsafe.As<Vector2I, T>(ref x); }
        if (typeof(T) == typeof(Vector3)) { var v = Vec(3, "Vector3 [x, y, z]"); var x = new Vector3(v.X, v.Y, v.Z); return Unsafe.As<Vector3, T>(ref x); }
        if (typeof(T) == typeof(Vector3I)) { var v = Vec(3, "Vector3I [x, y, z]"); var x = new Vector3I((int)v.X, (int)v.Y, (int)v.Z); return Unsafe.As<Vector3I, T>(ref x); }
        if (typeof(T) == typeof(Vector4)) { var x = Vec(4, "Vector4 [x, y, z, w]"); return Unsafe.As<Vector4, T>(ref x); }
        if (typeof(T) == typeof(Quaternion)) { var v = Vec(4, "Quaternion [x, y, z, w]"); var x = new Quaternion(v.X, v.Y, v.Z, v.W); return Unsafe.As<Quaternion, T>(ref x); }
        if (typeof(T) == typeof(Color))
        {
            var x = O is string s ? new Color(s) : O is List<Variant> { Count: 3 } ? C(V4(4)) : C(Vec(4, "color such as \"#ff8800\""));
            return Unsafe.As<Color, T>(ref x);
        }
        if (typeof(T) == typeof(string)) { if (VariantType is Type.String or Type.Nil) return (T)(object)AsString(); throw Bad("text"); }
        if (typeof(T) == typeof(List<Variant>)) { if (VariantType is Type.List or Type.Nil) return (T)(object)AsList(); throw Bad("list"); }
        if (typeof(T) == typeof(Dictionary<string, Variant>)) { if (VariantType is Type.Map or Type.Nil) return (T)(object)AsDictionary(); throw Bad("map"); }
        if (typeof(T) == typeof(PackedScene)) return VariantType == Type.Nil || O is "" ? default! : O is string p ? (T)(object)new PackedScene(p) : throw Bad("scene file");
        if (VariantType == Type.Nil) return default!;
        return O is T t ? t : throw Bad(typeof(T).Name);
    }
    public List<T> ToList<T>()
    {
        if (VariantType == Type.Nil) return new();
        if (O is not List<Variant> l) throw Bad("list");
        var r = new List<T>(l.Count);
        foreach (var x in l) r.Add(x.To<T>());
        return r;
    }
    /// <summary>An enum value from its number or name; case and underscores do not matter.</summary>
    public T ToEnum<T>() where T : struct, Enum
    {
        var values = Enum.GetValues<T>();
        if (O is string s)
        {
            static string Plain(string x) => x.Replace("_", "").ToLowerInvariant();
            foreach (var v in values)
                if (Plain(v.ToString()) == Plain(s)) return v;
        }
        else if (VariantType is Type.Int or Type.Float)
        {
            foreach (var v in values)
                if (Convert.ToInt64(v, CultureInfo.InvariantCulture) == AsInt64()) return v;
        }
        throw Bad($"{typeof(T).Name}: one of {string.Join(", ", values)}");
    }

    FormatException Bad(string wanted) => new($"expected {wanted}, got {this}");
    double Number(string wanted) => VariantType is Type.Float or Type.Int ? AsDouble() : throw Bad(wanted);
    long Whole(long min, long max)
    {
        if (VariantType is not (Type.Int or Type.Float) || (VariantType == Type.Float && D != Math.Floor(D))) throw Bad("whole number");
        var i = AsInt64();
        return i >= min && i <= max ? i : throw Bad($"number from {min} to {max}");
    }
    Vector4 Vec(int n, string wanted) =>
        VariantType == (n == 2 ? Type.Vector2 : n == 3 ? Type.Vector3 : Type.Vector4)
        || (n == 4 && VariantType is Type.Quaternion or Type.Color)
        || (O is List<Variant> l && l.Count == n) ? V4(n) : throw Bad(wanted);

    public bool Equals(Variant b)
    {
        if (VariantType != b.VariantType) return false;
        switch (VariantType)
        {
            case Type.Nil: return true;
            case Type.Bool or Type.Int: return I == b.I;
            case Type.Float: return D == b.D;
            case Type.List:
                var (l, k) = ((List<Variant>)O!, (List<Variant>)b.O!);
                return l.SequenceEqual(k);
            case Type.Map:
                var (m, n) = ((Dictionary<string, Variant>)O!, (Dictionary<string, Variant>)b.O!);
                return m.Count == n.Count && m.All(p => n.TryGetValue(p.Key, out var v) && v.Equals(p.Value));
            default: return O == null ? V == b.V : O.Equals(b.O);
        }
    }
    public override bool Equals(object? o) => o is Variant v && Equals(v);
    public static bool operator ==(Variant a, Variant b) => a.Equals(b);
    public static bool operator !=(Variant a, Variant b) => !a.Equals(b);
    public override int GetHashCode() => VariantType is Type.List or Type.Map ? (int)VariantType : O is string s ? s.Length : O?.GetHashCode() ?? V.GetHashCode();
    public override string ToString() => VariantType switch
    {
        Type.Nil => "null",
        Type.Bool => I != 0 ? "true" : "false",
        Type.Int => I.ToString(CultureInfo.InvariantCulture),
        Type.Float => D.ToString(CultureInfo.InvariantCulture),
        Type.String => (string)O!,
        Type.Vector2 => $"({V.X}, {V.Y})",
        Type.Vector3 => $"({V.X}, {V.Y}, {V.Z})",
        Type.Color => C(V).ToString(),
        Type.List => "[" + string.Join(", ", (List<Variant>)O!) + "]",
        Type.Map => "{" + string.Join(", ", ((Dictionary<string, Variant>)O!).Select(p => $"{p.Key}: {p.Value}")) + "}",
        Type.Node => O!.ToString()!,
        _ => V.ToString(),
    };
}
