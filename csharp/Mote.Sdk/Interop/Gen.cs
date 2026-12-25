using System;
using System.Collections.Generic;
using System.ComponentModel;
using Mote.State;

namespace Mote.Interop;

/// <summary>Description of a script class, written by the source generator.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public sealed class ScriptInfo
{
    public required string Name;
    public required string Base;
    [System.Diagnostics.CodeAnalysis.DynamicallyAccessedMembers(System.Diagnostics.CodeAnalysis.DynamicallyAccessedMemberTypes.PublicConstructors | System.Diagnostics.CodeAnalysis.DynamicallyAccessedMemberTypes.NonPublicConstructors)]
    public required Type Type;
    public Type? BaseType;
    /// <summary>Null for abstract classes, which only serve as a base.</summary>
    public Func<Node>? New;
    public string Doc = "", File = "";
    public Field[] Fields = Array.Empty<Field>();
    public ExportInfo[] Exports = Array.Empty<ExportInfo>();
    public MemberInfo[] Methods = Array.Empty<MemberInfo>();
    public MemberInfo[] Signals = Array.Empty<MemberInfo>();
    /// <summary>Bit per callback that the class overrides; see <c>Callback</c> in the engine. Bit 7 is _Input.</summary>
    public byte Callbacks;
    /// <summary>Methods marked [Order].</summary>
    public string[] Orders = Array.Empty<string>();
    /// <summary>Empties the fields marked [Cache].</summary>
    public Action<Node>? Forget;

    Field[]? _all;
    Node? _pristine;
    /// <summary>Own fields after those of script base classes.</summary>
    internal Field[] AllFields => _all ??= BaseType != null && Scripts.Find(BaseType) is { } b ? [.. b.AllFields, .. Fields] : Fields;

    /// <summary>An instance that no node has, to read initial values from.</summary>
    internal Node? Pristine
    {
        get
        {
            if (_pristine != null || New == null) return _pristine;
            var quiet = Native.Quiet;
            Native.Quiet = true;
            try { _pristine = New(); }
            catch (Exception) { }
            finally { Native.Quiet = quiet; }
            return _pristine;
        }
    }
    internal Node Make(ulong id)
    {
        try { return Table.Bound(id, Type, New!); }
        catch (Exception) when (Native.Quiet)
        {
            // The constructor needs the running game; when a snapshot loads, the fields are filled in anyway.
            var n = (Node)System.Runtime.CompilerServices.RuntimeHelpers.GetUninitializedObject(Type);
            n._id = id;
            return n;
        }
    }
}
[EditorBrowsable(EditorBrowsableState.Never)]
public sealed record MemberInfo(string Name, string Type, string Doc = "", string At = "");
[EditorBrowsable(EditorBrowsableState.Never)]
public sealed record ExportInfo(string Name, string Type, string Doc, Func<Node, Variant> Get, Action<Node, Variant> Set);
internal sealed record StaticInfo(string Name, Field[] Fields);

/// <summary>What generated code calls, once, at start.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class Gen
{
    public static void Script(ScriptInfo i) => Scripts.Add(i);
    /// <summary>Static fields of a class; called twice when only some are reachable from outside.</summary>
    /// <summary>Empties the static [Cache] fields of a class.</summary>
    public static void Forget(System.Action how) => Scripts.Forget.Add(how);
    public static void Statics(string name, params Field[] fields)
    {
        var i = Scripts.Statics.FindIndex(s => s.Name == name);
        if (i < 0) Scripts.Statics.Add(new(name, fields));
        else Scripts.Statics[i] = new(name, [.. Scripts.Statics[i].Fields, .. fields]);
    }

    public static Field Field<T, F>(string name, Getter<T, F> get) where T : class? => new Field<T, F>(get) { Name = name };
    /// <summary>With <paramref name="set"/> null the object stays and its content is replaced, for readonly statics.</summary>
    public static Field Prop<T, F>(string name, Func<T, F> get, Action<T, F>? set) where T : class? => new PropField<T, F>(get, set) { Name = name };
    /// <summary>The same field, as one that belongs to this computer.</summary>
    public static Field Local(Field f) { f.Local = true; return f; }
    public static Part<S> Part<S, F>(string name, Getter<S, F> get) => new Part<S, F>(get) { Name = name };

    public static void Raw<T>(string name) where T : unmanaged => Codec<T>.I ??= new RawCodec<T>(name);
    public static void Struct<S>(string name, params Part<S>[] parts) where S : struct => Codec<S>.I ??= new StructCodec<S>(name, parts);
    public static void Nullable<T>() where T : struct => Codec<T?>.I ??= new NullableCodec<T>();
    /// <summary>A type held by reference that needs nothing else: node types, interfaces, abstract classes.</summary>
    public static void Ref<T>() where T : class => Codec<T?>.I ??= new RefCodec<T>();
    public static void Class<[System.Diagnostics.CodeAnalysis.DynamicallyAccessedMembers(System.Diagnostics.CodeAnalysis.DynamicallyAccessedMemberTypes.PublicConstructors | System.Diagnostics.CodeAnalysis.DynamicallyAccessedMemberTypes.NonPublicConstructors)] T>(string name, Func<T>? make, Type? baseType, bool keepsNotSaved, params Field[] fields) where T : class =>
        Put<T>(new ClassHeap(typeof(T), name, make, baseType, fields, keepsNotSaved));

    static void Put<C>(Heap h) where C : class { Ref<C>(); Heap.ByType.TryAdd(typeof(C), h); }
    public static void List<T>() => Put<List<T>>(new ListHeap<T>());
    public static void Array<T>() => Put<T[]>(new ArrayHeap<T>());
    public static void Array2<T>() => Put<T[,]>(new GridHeap<T>(2));
    public static void Array3<T>() => Put<T[,,]>(new GridHeap<T>(3));
    public static void HashSet<T>() => Put<HashSet<T>>(new HashSetHeap<T>());
    public static void SortedSet<T>() => Put<SortedSet<T>>(new SortedSetHeap<T>());
    public static void Queue<T>() => Put<Queue<T>>(new QueueHeap<T>());
    public static void Stack<T>() => Put<Stack<T>>(new StackHeap<T>());
    public static void Dictionary<K, V>() where K : notnull => Put<Dictionary<K, V>>(new MapHeap<K, V>(false));
    public static void SortedDictionary<K, V>() where K : notnull => Put<SortedDictionary<K, V>>(new MapHeap<K, V>(true));

    static Gen()
    {
        Raw<bool>("bool"); Raw<byte>("byte"); Raw<sbyte>("sbyte"); Raw<short>("short"); Raw<ushort>("ushort"); Raw<int>("int"); Raw<uint>("uint");
        Raw<long>("long"); Raw<ulong>("ulong"); Raw<float>("float"); Raw<double>("double"); Raw<decimal>("decimal"); Raw<char>("char"); Raw<TimeSpan>("TimeSpan");
        Raw<Vector2>("Vector2"); Raw<Vector2I>("Vector2I"); Raw<Vector3>("Vector3"); Raw<Vector3I>("Vector3I"); Raw<Vector4>("Vector4");
        Raw<Quaternion>("Quaternion"); Raw<Color>("Color"); Raw<Rect2>("Rect2"); Raw<Basis>("Basis"); Raw<Transform2D>("Transform2D"); Raw<Transform3D>("Transform3D");
        Codec<string?>.I = new StringCodec();
        Codec<PackedScene?>.I = new SceneCodec();
        Codec<Variant>.I = new VariantCodec();
        Ref<Node>();
        List<Variant>();
        Dictionary<string, Variant>();
    }

    /// <summary>Argument of a call by name, converted to the parameter's type.</summary>
    public static T Arg<T>(Variant[] a, int i) => Arg(a, i, static v => v.To<T>());
    public static T Arg<T>(Variant[] a, int i, Func<Variant, T> to)
    {
        if (i >= a.Length) throw new ArgumentException($"argument {i + 1} is missing");
        try { return to(a[i]); }
        catch (FormatException e) { throw new ArgumentException($"argument {i + 1}: {e.Message}"); }
    }
    public static List<T> Items<T>(Variant v, Func<Variant, T> to)
    {
        var l = v.To<List<Variant>>();
        var r = new List<T>(l.Count);
        foreach (var x in l) r.Add(to(x));
        return r;
    }
    public static Dictionary<string, T> Map<T>(Variant v, Func<Variant, T> to)
    {
        var r = new Dictionary<string, T>();
        foreach (var (k, x) in v.To<Dictionary<string, Variant>>()) r[k] = to(x);
        return r;
    }
    public static Variant FromNullable<T>(T? v, Func<T, Variant> from) where T : struct => v is { } x ? from(x) : default;
    public static Variant FromItems<T>(IEnumerable<T>? items, Func<T, Variant> from)
    {
        if (items == null) return default;
        var r = new List<Variant>();
        foreach (var x in items) r.Add(from(x));
        return r;
    }
    public static Variant FromMap<T>(IEnumerable<KeyValuePair<string, T>>? items, Func<T, Variant> from)
    {
        if (items == null) return default;
        var r = new Dictionary<string, Variant>();
        foreach (var (k, x) in items) r[k] = from(x);
        return r;
    }
    /// <summary>Check an exported number against <c>[Export(Min = ..., Max = ...)]</c>.</summary>
    public static T InRange<T>(T v, double min, double max)
    {
        var x = Variant.From(v).AsDouble();
        return x >= min && x <= max ? v : throw new FormatException($"must be between {min} and {max}, got {x}");
    }
    /// <summary>A node given by path, as scene files do, or by handle.</summary>
    public static T? NodeRef<T>(Node self, Variant v) where T : class
    {
        if (v.IsNil || (v.VariantType == Variant.Type.String && v.AsString() == "")) return null;
        return v.VariantType == Variant.Type.String ? self.GetNode<T>(v.AsString()) : v.To<T>();
    }
    public static void AddSignal(Node n, string signal, Delegate d, Func<Delegate, Variant[], Variant> invoke) => Signals.Add(n, signal, new Callable(d, invoke), false);
    public static void RemoveSignal(Node n, string signal, Delegate d) => Signals.Remove(n, signal, new Callable(d, null));
}
