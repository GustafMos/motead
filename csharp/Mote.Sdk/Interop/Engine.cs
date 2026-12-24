using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Text;

namespace Mote.Interop;

/// <summary>Calls into the engine. Protocol: mote-script/src/ops.rs.</summary>
internal static unsafe class Native
{
    internal static delegate* unmanaged[Cdecl]<int, byte*, int, byte*, int, int> Direct;
    /// <summary>Used in browsers, where the call goes through JavaScript.</summary>
    internal static delegate*<int, byte*, int, byte*, int, int> Managed;
    /// <summary>Script objects are being made while a snapshot loads or defaults are read: the game must not change.</summary>
    internal static bool Quiet;

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int Raw(int op, byte* i, int n, byte* o, int cap) =>
        Direct != null ? Direct(op, i, n, o, cap) : Managed != null ? Managed(op, i, n, o, cap) : throw new InvalidOperationException("the game is not running");

    /// <summary>Send <paramref name="b"/> and read the answer into the same buffer.</summary>
    internal static void Call(int op, Buf b, Node? about = null)
    {
        // The answer goes behind the question, which the engine may still be reading.
        b.Reserve(256);
        var at = b.Len;
        var n = Raw(op, b.P, b.Len, b.P + at, b.Cap - at);
        if (n == -1) throw Fail(about);
        if (n < 0)
        {
            n = -n - 2;
            b.Reserve(n);
            Raw(EngineOp.Take, null, 0, b.P + at, b.Cap - at);
        }
        b.Pos = at;
        b.Len = at + n;
    }

    internal static Exception Fail(Node? about = null)
    {
        var need = -Raw(EngineOp.Take, null, 0, null, 0) - 2;
        // The first Take with no room keeps the text waiting.
        var a = new byte[Math.Max(need, 0) + 1];
        fixed (byte* p = a) need = Raw(EngineOp.Take, null, 0, p, a.Length);
        var text = Encoding.UTF8.GetString(a, 0, Math.Max(need, 0));
        if (text == "the node was freed")
            return new ObjectDisposedException(about?.GetType().Name, "the node was freed. Check `IsInstanceValid(node)` before using a stored node");
        return new EngineException(text);
    }
}

/// <summary>The engine refused something: a wrong value, a missing file, an unknown name.</summary>
public sealed class EngineException : Exception
{
    public EngineException(string message) : base(message) { }
}

/// <summary>Node properties by index. These paths allocate nothing.</summary>
internal static unsafe class Prop
{
    [SkipLocalsInit]
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    static T Read<T>(Node n, int prop, byte tag) where T : unmanaged
    {
        var i = stackalloc byte[12];
        var o = stackalloc byte[32];
        Unsafe.WriteUnaligned(i, n._id);
        Unsafe.WriteUnaligned(i + 8, prop);
        if (Native.Raw(EngineOp.Get, i, 12, o, 32) == sizeof(T) + 1 && *o == tag) return Unsafe.ReadUnaligned<T>(o + 1);
        return Odd<T>(n, prop);
    }
    [MethodImpl(MethodImplOptions.NoInlining)]
    static T Odd<T>(Node n, int prop) => Variant(n, prop).To<T>();

    [SkipLocalsInit]
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    static void Write<T>(Node n, int prop, byte tag, T v) where T : unmanaged
    {
        var i = stackalloc byte[32];
        Unsafe.WriteUnaligned(i, n._id);
        Unsafe.WriteUnaligned(i + 8, prop);
        i[12] = tag;
        Unsafe.WriteUnaligned(i + 13, v);
        if (Native.Raw(EngineOp.Set, i, 13 + sizeof(T), null, 0) != 0) throw Native.Fail(n);
    }

    public static bool Bool(Node n, int p) => Read<byte>(n, p, Tag.Bool) != 0;
    public static int Int(Node n, int p) => (int)Read<long>(n, p, Tag.Int);
    public static long Long(Node n, int p) => Read<long>(n, p, Tag.Int);
    public static double Double(Node n, int p) => Read<double>(n, p, Tag.Float);
    public static float Float(Node n, int p) => (float)Read<double>(n, p, Tag.Float);
    public static Vector2 Vec2(Node n, int p) => Read<Vector2>(n, p, Tag.Vec2);
    public static Vector3 Vec3(Node n, int p) => Read<Vector3>(n, p, Tag.Vec3);
    public static Vector4 Vec4(Node n, int p) => Read<Vector4>(n, p, Tag.Vec4);
    public static Quaternion Quat(Node n, int p) => Read<Quaternion>(n, p, Tag.Quat);
    public static Color Color(Node n, int p) => Read<Color>(n, p, Tag.Color);
    public static string Str(Node n, int p) => Variant(n, p).AsString();
    public static Variant Variant(Node n, int p)
    {
        using var b = Buf.Rent();
        b.Raw(n._id);
        b.Raw(p);
        Native.Call(EngineOp.Get, b, n);
        return b.GetValue();
    }
    /// <summary>Position of the value in <paramref name="names"/>.</summary>
    public static int Enum(Node n, int p, string[] names)
    {
        using var b = Buf.Rent();
        b.Raw(n._id);
        b.Raw(p);
        Native.Call(EngineOp.Get, b, n);
        var text = b.Span[(b.Pos + 5)..];
        for (var i = 0; i < names.Length; i++)
            if (Ascii.Equals(text, names[i])) return i;
        return 0;
    }

    public static void Set(Node n, int p, bool v) => Write(n, p, Tag.Bool, v);
    public static void Set(Node n, int p, int v) => Write(n, p, Tag.Int, (long)v);
    public static void Set(Node n, int p, long v) => Write(n, p, Tag.Int, v);
    public static void Set(Node n, int p, uint v) => Write(n, p, Tag.Int, (long)v);
    public static void Set(Node n, int p, float v) => Write(n, p, Tag.Float, (double)v);
    public static void Set(Node n, int p, double v) => Write(n, p, Tag.Float, v);
    public static void Set(Node n, int p, Vector2 v) => Write(n, p, Tag.Vec2, v);
    public static void Set(Node n, int p, Vector3 v) => Write(n, p, Tag.Vec3, v);
    public static void Set(Node n, int p, Vector4 v) => Write(n, p, Tag.Vec4, v);
    public static void Set(Node n, int p, Quaternion v) => Write(n, p, Tag.Quat, v);
    public static void Set(Node n, int p, Color v) => Write(n, p, Tag.Color, v);
    public static void Set(Node n, int p, string? v)
    {
        using var b = Buf.Rent();
        b.Raw(n._id);
        b.Raw(p);
        b.Raw(Tag.Str);
        b.Str(v ?? "");
        Native.Call(EngineOp.Set, b, n);
    }
    public static void Set(Node n, int p, Node? v) => Write(n, p, Tag.Node, v?._id ?? 0);
    public static void Set(Node n, int p, Dictionary<string, Variant> v) => Set(n, p, (Variant)v);
    public static void Set(Node n, int p, Variant v)
    {
        using var b = Buf.Rent();
        b.Raw(n._id);
        b.Raw(p);
        b.Value(v);
        Native.Call(EngineOp.Set, b, n);
    }
}

/// <summary>A method or global call being put together.</summary>
internal ref struct Call
{
    readonly Buf _b;
    readonly Node? _n;

    /// <summary>The engine's own method; scripts call their C# methods directly.</summary>
    public Call(Node n, ReadOnlySpan<byte> method, int args)
    {
        _b = Buf.Rent();
        _n = n;
        _b.Raw(n._id);
        _b.Raw((byte)1);
        _b.Str(method);
        _b.Raw(args);
    }
    public Call(ReadOnlySpan<byte> global, int args)
    {
        _b = Buf.Rent();
        _n = null;
        _b.Str(global);
        _b.Raw(args);
    }
    public readonly void Dispose() => _b.Dispose();

    public readonly void Add(bool v) => _b.Tagged(Tag.Bool, v);
    public readonly void Add(int v) => _b.Tagged(Tag.Int, (long)v);
    public readonly void Add(long v) => _b.Tagged(Tag.Int, v);
    public readonly void Add(uint v) => _b.Tagged(Tag.Int, (long)v);
    public readonly void Add(double v) => _b.Tagged(Tag.Float, v);
    public readonly void Add(Vector2 v) => _b.Tagged(Tag.Vec2, v);
    public readonly void Add(Vector3 v) => _b.Tagged(Tag.Vec3, v);
    public readonly void Add(string? v) => _b.Value(v ?? "");
    public readonly void Add(Node? v) => _b.Tagged(Tag.Node, v?._id ?? 0);
    public readonly void Add<T>(List<T>? v) => _b.Value(Variant.FromList(v));
    public readonly void Add(Dictionary<string, Variant>? v) => _b.Value(v);
    public readonly void Add(Variant v) => _b.Value(v);

    readonly Buf Send() { Native.Call(_n != null ? EngineOp.Call : EngineOp.Global, _b, _n); return _b; }
    public readonly Variant Run() => Send().GetValue();
    readonly T Get<T>(byte tag) where T : unmanaged
    {
        var b = Send();
        if (b.Get<byte>() == tag) return b.Get<T>();
        b.Pos--;
        return b.GetValue().To<T>();
    }
    public readonly bool Bool() => Get<bool>(Tag.Bool);
    public readonly int Int() => (int)Get<long>(Tag.Int);
    public readonly float Float() => (float)Get<double>(Tag.Float);
    public readonly string Str() => Run().AsString();
    public readonly Vector2 Vec2() => Get<Vector2>(Tag.Vec2);
    public readonly Vector3 Vec3() => Get<Vector3>(Tag.Vec3);
    public readonly Vector4 Vec4() => Get<Vector4>(Tag.Vec4);
    public readonly Quaternion Quat() => Get<Quaternion>(Tag.Quat);
    public readonly Color Color() => Get<Color>(Tag.Color);
    public readonly Dictionary<string, Variant> Map() => Run().AsDictionary();
}

/// <summary>C# objects of nodes: script instances, and plain objects for nodes that scripts have touched.</summary>
internal static class Table
{
    internal static Node?[] Slots = new Node?[256];
    /// <summary>Node that the constructor now running belongs to, and the class it is for.</summary>
    internal static ulong BindId;
    internal static Type? BindType;
    /// <summary>Object made with <c>new</c> that waits for its node.</summary>
    internal static Node? Making;

    internal static int Slot(ulong id) => (int)(uint)id;

    internal static Node? Peek(ulong id)
    {
        var s = Slot(id);
        return s < Slots.Length && Slots[s] is { } n && n._id == id ? n : null;
    }
    internal static Node? Get(ulong id)
    {
        if (id == 0) return null;
        if (Peek(id) is { } n) return n;
        var info = Info(id);
        return info.Alive ? Wrap(id, info.Type) : null;
    }
    internal static Node Wrap(ulong id, int type)
    {
        var n = Bound(id, null, () => NodeTypes.Create(type));
        Put(n);
        return n;
    }
    /// <summary>Run a constructor that belongs to an existing node.</summary>
    internal static Node Bound(ulong id, Type? type, Func<Node> make)
    {
        var outer = (BindId, BindType);
        (BindId, BindType) = (id, type);
        try { return make(); }
        finally { (BindId, BindType) = outer; }
    }
    internal static void Put(Node n)
    {
        var s = Slot(n._id);
        if (s >= Slots.Length) Array.Resize(ref Slots, Math.Max(s + 1, Slots.Length * 2));
        Slots[s] = n;
    }
    internal static void Forget(ulong id)
    {
        if (Peek(id) != null) Slots[Slot(id)] = null;
    }

    internal readonly record struct NodeInfo(bool Alive, bool Freeing, bool InTree, int Type, ulong Parent, string Name);
    internal static NodeInfo Info(ulong id)
    {
        using var b = Buf.Rent();
        b.Raw(id);
        Native.Call(EngineOp.Info, b);
        var state = b.Get<byte>();
        return new(state != 0, state == 2, b.Get<byte>() != 0, b.Get<ushort>(), b.Get<ulong>(), b.GetStr());
    }

    internal static bool IsA(int type, int ancestor)
    {
        for (; type >= 0; type = NodeTypes.Bases[type])
            if (type == ancestor) return true;
        return false;
    }
}
