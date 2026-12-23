using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Text;

namespace Mote.Interop;

/// <summary>
/// Growing byte buffer in pinned memory: writer, reader and the memory handed to the engine.
/// Buffers are rented like a stack, so nested calls never share one and a tick allocates nothing.
/// All numbers are little-endian, as on every platform .NET supports.
/// </summary>
internal sealed unsafe class Buf : IDisposable
{
    static readonly Stack<Buf> Pool = new();
    internal static int Thread;

    byte[] _a = GC.AllocateUninitializedArray<byte>(512, true);
    public byte* P;
    public int Len, Pos;
    public int Cap => _a.Length;

    Buf() => P = (byte*)Unsafe.AsPointer(ref _a[0]);

    public static Buf Rent()
    {
        if (Environment.CurrentManagedThreadId != Thread)
            throw new InvalidOperationException("the engine can only be used on the game thread; scripts must not start threads");
        var b = Pool.Count > 0 ? Pool.Pop() : new Buf();
        b.Len = b.Pos = 0;
        return b;
    }
    public void Dispose() => Pool.Push(this);

    public Span<byte> Span => new(P, Len);

    /// <summary>Room for <paramref name="n"/> more bytes.</summary>
    public void Reserve(int n)
    {
        if (Len + n <= Cap) return;
        var a = GC.AllocateUninitializedArray<byte>(Math.Max(Cap * 2, Len + n), true);
        Span.CopyTo(a);
        _a = a;
        P = (byte*)Unsafe.AsPointer(ref a[0]);
    }

    public void Raw<T>(T v) where T : unmanaged
    {
        Reserve(sizeof(T));
        Unsafe.WriteUnaligned(P + Len, v);
        Len += sizeof(T);
    }
    public void Bytes(ReadOnlySpan<byte> s)
    {
        Reserve(s.Length);
        s.CopyTo(new Span<byte>(P + Len, s.Length));
        Len += s.Length;
    }
    public void Str(ReadOnlySpan<byte> utf8) { Raw(utf8.Length); Bytes(utf8); }
    public void Str(string s)
    {
        Reserve(4 + s.Length * 3);
        var n = Encoding.UTF8.GetBytes(s, new Span<byte>(P + Len + 4, s.Length * 3));
        Unsafe.WriteUnaligned(P + Len, n);
        Len += 4 + n;
    }
    public void Tagged<T>(byte tag, T v) where T : unmanaged { Raw(tag); Raw(v); }

    public void Value(in Variant v)
    {
        switch (v.VariantType)
        {
            case Variant.Type.Nil: Raw(Tag.Nil); break;
            case Variant.Type.Bool: Tagged(Tag.Bool, v.I != 0); break;
            case Variant.Type.Int: Tagged(Tag.Int, v.I); break;
            case Variant.Type.Float: Tagged(Tag.Float, v.D); break;
            case Variant.Type.String: Raw(Tag.Str); Str((string)v.O!); break;
            case Variant.Type.Vector2: Tagged(Tag.Vec2, new Vector2(v.V.X, v.V.Y)); break;
            case Variant.Type.Vector3: Tagged(Tag.Vec3, new Vector3(v.V.X, v.V.Y, v.V.Z)); break;
            case Variant.Type.Vector4: Tagged(Tag.Vec4, v.V); break;
            case Variant.Type.Quaternion: Tagged(Tag.Quat, v.V); break;
            case Variant.Type.Color: Tagged(Tag.Color, v.V); break;
            case Variant.Type.Node: Tagged(Tag.Node, ((Node)v.O!)._id); break;
            case Variant.Type.List:
                var l = (List<Variant>)v.O!;
                Raw(Tag.List);
                Raw(l.Count);
                foreach (var x in l) Value(x);
                break;
            case Variant.Type.Map:
                var m = (Dictionary<string, Variant>)v.O!;
                Raw(Tag.Map);
                Raw(m.Count);
                foreach (var (k, x) in m) { Str(k); Value(x); }
                break;
        }
    }
    public void Values(ReadOnlySpan<Variant> v)
    {
        Raw(v.Length);
        foreach (ref readonly var x in v) Value(x);
    }

    public T Get<T>() where T : unmanaged
    {
        var v = Unsafe.ReadUnaligned<T>(Take(sizeof(T)));
        return v;
    }
    public byte* Take(int n)
    {
        if (n < 0 || Len - Pos < n) throw new FormatException("damaged data");
        var p = P + Pos;
        Pos += n;
        return p;
    }
    public void Skip(int n) => Take(n);
    public string GetStr() { var n = Get<int>(); return Encoding.UTF8.GetString(Take(n), n); }
    public Variant GetValue()
    {
        var tag = Get<byte>();
        switch (tag)
        {
            case Tag.Nil: return default;
            case Tag.Bool: return Get<byte>() != 0;
            case Tag.Int: return Get<long>();
            case Tag.Float: return Get<double>();
            case Tag.Str: return GetStr();
            case Tag.Vec2: return Get<Vector2>();
            case Tag.Vec3: return Get<Vector3>();
            case Tag.Vec4: return Get<Vector4>();
            case Tag.Quat: return Get<Quaternion>();
            case Tag.Color: return Get<Color>();
            case Tag.Node: return Table.Get(Get<ulong>());
            case Tag.List:
                var n = Get<int>();
                var l = new List<Variant>(Math.Min(n, Len));
                for (var i = 0; i < n; i++) l.Add(GetValue());
                return l;
            case Tag.Map:
                n = Get<int>();
                var m = new Dictionary<string, Variant>(Math.Min(n, Len));
                for (var i = 0; i < n; i++) { var k = GetStr(); m[k] = GetValue(); }
                return m;
            default: throw new FormatException("damaged data");
        }
    }
    public Variant[] GetValues()
    {
        var n = Get<int>();
        if (n == 0) return Array.Empty<Variant>();
        if (n < 0 || n > Len) throw new FormatException("damaged data");
        var a = new Variant[n];
        for (var i = 0; i < n; i++) a[i] = GetValue();
        return a;
    }
}
