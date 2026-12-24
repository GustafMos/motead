using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.CompilerServices;
using Mote.Interop;

namespace Mote.State;

/// <summary>
/// How a field of type <typeparamref name="T"/> is written. Generated code fills in <see cref="I"/>
/// for each type that a script field can hold, so nothing is looked up by reflection.
/// </summary>
internal abstract class Codec<T>
{
    internal static Codec<T>? I;
    internal static Codec<T> Need => I ?? throw new InvalidOperationException($"{typeof(T)} cannot be saved");
    /// <summary>Text that says how many bytes follow and what they mean; see <see cref="Loader.Skip"/>.</summary>
    public abstract string Sig { get; }
    public abstract void Write(Saver s, T v);
    /// <summary><paramref name="old"/> is the value now in the field; only a hint, for comparers.</summary>
    public abstract T Read(Loader l, T old);
    public abstract Variant Inspect(T v, int depth);
    /// <summary>A value that a tool gives; simple types and nodes, no collections.</summary>
    public virtual T Parse(Variant v) => v.To<T>();
}

/// <summary>Numbers, vectors and enums: their bytes.</summary>
internal sealed unsafe class RawCodec<T>(string name) : Codec<T> where T : unmanaged
{
    public override string Sig { get; } = $"{name}:{sizeof(T)}";
    public override void Write(Saver s, T v) => s.B.Raw(v);
    public override T Read(Loader l, T old) => l.B.Get<T>();
    public override Variant Inspect(T v, int depth) => Variant.From(v);
    public override T Parse(Variant v)
    {
        if (!typeof(T).IsEnum) return v.To<T>();
        if (Enum.TryParse(typeof(T), v.VariantType == Variant.Type.Int ? v.AsInt64().ToString() : v.AsString(), true, out var x)) return (T)x!;
        throw new ArgumentException($"expected one of {string.Join(", ", Enum.GetNames(typeof(T)))}");
    }
}
internal sealed class StringCodec : Codec<string?>
{
    public override string Sig => "string";
    public override void Write(Saver s, string? v)
    {
        if (v == null) s.B.Raw(-1);
        else s.B.Str(v);
    }
    public override string? Read(Loader l, string? old)
    {
        if (l.B.Get<int>() == -1) return null;
        l.B.Pos -= 4;
        return l.B.GetStr();
    }
    public override Variant Inspect(string? v, int depth) => v;
}
internal sealed class SceneCodec : Codec<PackedScene?>
{
    public override string Sig => "string";
    public override void Write(Saver s, PackedScene? v) => Codec<string?>.Need.Write(s, v?.ResourcePath);
    public override PackedScene? Read(Loader l, PackedScene? old) => Codec<string?>.Need.Read(l, null) is { } p ? new(p) : null;
    public override Variant Inspect(PackedScene? v, int depth) => v;
}
internal sealed class VariantCodec : Codec<Variant>
{
    public override string Sig => "any";
    public override void Write(Saver s, Variant v)
    {
        s.B.Raw((byte)v.VariantType);
        if (v.VariantType == Variant.Type.String) s.B.Str((string)v.O!);
        else if (v.O != null) s.Ref(v.O);
        else s.B.Raw(v.V);
    }
    public override Variant Read(Loader l, Variant old)
    {
        var t = (Variant.Type)l.B.Get<byte>();
        if (t == Variant.Type.String) return l.B.GetStr();
        if (t is Variant.Type.List or Variant.Type.Map or Variant.Type.Node) return Variant.From(l.Ref(null, out _));
        var v = l.B.Get<Vector4>();
        return new Variant(t, v.X, v.Y, v.Z, v.W);
    }
    public override Variant Inspect(Variant v, int depth) => v;
}
internal sealed class NullableCodec<T> : Codec<T?> where T : struct
{
    public override string Sig => "?" + Codec<T>.Need.Sig;
    public override void Write(Saver s, T? v)
    {
        s.B.Raw(v.HasValue);
        if (v is { } x) Codec<T>.Need.Write(s, x);
    }
    public override T? Read(Loader l, T? old) => l.B.Get<bool>() ? Codec<T>.Need.Read(l, default) : null;
    public override Variant Inspect(T? v, int depth) => v is { } x ? Codec<T>.Need.Inspect(x, depth) : default;
    public override T? Parse(Variant v) => v.VariantType == Variant.Type.Nil ? null : Codec<T>.Need.Parse(v);
}

/// <summary>Reference to a field of <typeparamref name="T"/>. For statics the argument is ignored.</summary>
public delegate ref F Getter<T, F>(ref T owner);

/// <summary>One saved field.</summary>
public abstract class Field
{
    internal string Name = "";
    /// <summary>Marked [Local]: no part of the game that players share.</summary>
    internal bool Local;
    internal abstract string Sig { get; }
    internal abstract void Save(Saver s, object? o);
    internal abstract void Load(Loader l, object? o);
    /// <summary>Give <paramref name="to"/> the value that <paramref name="from"/> has.</summary>
    internal abstract void Copy(object? from, object? to);
    internal abstract Variant Inspect(object? o, int depth);
    internal abstract void Assign(object? o, Variant v);
}
internal sealed class Field<T, F>(Getter<T, F> get) : Field where T : class?
{
    internal override string Sig => Codec<F>.Need.Sig;
    ref F At(ref object? o) => ref get(ref Unsafe.As<object?, T>(ref o));
    internal override void Save(Saver s, object? o) => Codec<F>.Need.Write(s, At(ref o));
    internal override void Load(Loader l, object? o)
    {
        ref var f = ref At(ref o);
        f = Codec<F>.Need.Read(l, f);
    }
    internal override void Copy(object? from, object? to) => At(ref to) = At(ref from);
    internal override Variant Inspect(object? o, int depth) => Codec<F>.Need.Inspect(At(ref o), depth);
    internal override void Assign(object? o, Variant v) => At(ref o) = Codec<F>.Need.Parse(v);
}
/// <summary>An auto property, or a static readonly field with <paramref name="set"/> null.</summary>
internal sealed class PropField<T, F>(Func<T, F> get, Action<T, F>? set) : Field where T : class?
{
    internal override string Sig => Codec<F>.Need.Sig;
    internal override void Save(Saver s, object? o) => Codec<F>.Need.Write(s, get(Unsafe.As<T>(o)!));
    internal override void Load(Loader l, object? o)
    {
        var old = get(Unsafe.As<T>(o)!);
        if (set == null) l.RefInto(old);
        else set(Unsafe.As<T>(o)!, Codec<F>.Need.Read(l, old));
    }
    internal override void Copy(object? from, object? to) => set?.Invoke(Unsafe.As<T>(to)!, get(Unsafe.As<T>(from)!));
    internal override Variant Inspect(object? o, int depth) => Codec<F>.Need.Inspect(get(Unsafe.As<T>(o)!), depth);
    internal override void Assign(object? o, Variant v)
    {
        if (set == null) throw new InvalidOperationException("it is read only");
        set(Unsafe.As<T>(o)!, Codec<F>.Need.Parse(v));
    }
}
/// <summary>One field of a struct.</summary>
public abstract class Part<S>
{
    internal string Name = "";
    internal abstract string Sig { get; }
    internal abstract void Save(Saver s, ref S o);
    internal abstract void Load(Loader l, ref S o);
    internal abstract Variant Inspect(ref S o, int depth);
}
internal sealed class Part<S, F>(Getter<S, F> get) : Part<S>
{
    internal override string Sig => Codec<F>.Need.Sig;
    internal override void Save(Saver s, ref S o) => Codec<F>.Need.Write(s, get(ref o));
    internal override void Load(Loader l, ref S o) => get(ref o) = Codec<F>.Need.Read(l, get(ref o));
    internal override Variant Inspect(ref S o, int depth) => Codec<F>.Need.Inspect(get(ref o), depth);
}
internal sealed class StructCodec<S>(string name, Part<S>[] parts) : Codec<S> where S : struct
{
    string? _sig;
    public override string Sig => _sig ??= $"{name}{{{string.Join(";", parts.Select(p => p.Name + " " + p.Sig))}}}";
    public override void Write(Saver s, S v) { foreach (var p in parts) p.Save(s, ref v); }
    public override S Read(Loader l, S old) { foreach (var p in parts) p.Load(l, ref old); return old; }
    public override Variant Inspect(S v, int depth)
    {
        var m = new Dictionary<string, Variant>();
        foreach (var p in parts) m[p.Name] = p.Inspect(ref v, depth + 1);
        return m;
    }
}

/// <summary>Anything held by reference: nodes, collections, plain objects, interfaces.</summary>
internal sealed class RefCodec<T> : Codec<T?> where T : class
{
    public override string Sig => "ref";
    public override void Write(Saver s, T? v) => s.Ref(v);
    public override T? Read(Loader l, T? old)
    {
        var o = l.Ref(old, out var gone);
        if (o is T t) return t;
        if (o == null && !gone) return null;
        if (o != null) l.Note($"a {o.GetType().Name} no longer fits a field of type {typeof(T).Name}");
        l.Lost = true;
        return old;
    }
    public override Variant Inspect(T? v, int depth) => Heap.InspectRef(v, depth);
}

/// <summary>How the content of one class of objects is written.</summary>
internal abstract class Heap
{
    internal static readonly Dictionary<Type, Heap> ByType = new();
    static readonly Dictionary<string, Heap> _byName = new();
    static int _named;

    string? _name;
    internal string Name => _name ??= MakeName();
    protected abstract string MakeName();
    /// <summary>Fields of a class; null for collections.</summary>
    internal virtual Field[]? Fields => null;
    /// <summary>Filled after everything else, because its order depends on the content of its keys.</summary>
    internal virtual bool Late => false;
    internal abstract void Save(Saver s, object o);
    internal abstract object Create(Loader l, object? old, bool exact);
    internal abstract void Fill(Loader l, object o);
    internal abstract Variant Inspect(object o, int depth);

    internal static Heap? Find(string name)
    {
        if (_named != ByType.Count)
        {
            foreach (var h in ByType.Values) _byName[h.Name] = h;
            _named = ByType.Count;
        }
        return _byName.GetValueOrDefault(name);
    }
    internal static Heap Of(object o) => ByType.GetValueOrDefault(o.GetType()) ??
        throw new InvalidOperationException($"an object of type {o.GetType()} cannot be saved; keep such objects in fields marked [NotSaved]");

    internal static Variant InspectRef(object? v, int depth) => v switch
    {
        null => default,
        Node n => n,
        _ when depth > 5 => "...",
        _ => ByType.TryGetValue(v.GetType(), out var h) ? h.Inspect(v, depth + 1) : v.ToString(),
    };
}

internal sealed class ClassHeap(
    [System.Diagnostics.CodeAnalysis.DynamicallyAccessedMembers(System.Diagnostics.CodeAnalysis.DynamicallyAccessedMemberTypes.PublicConstructors | System.Diagnostics.CodeAnalysis.DynamicallyAccessedMemberTypes.NonPublicConstructors)]
    Type type, string name, Func<object>? make, Type? baseType, Field[] own, bool keepsNotSaved) : Heap
{
    Field[]? _all;
    protected override string MakeName() => name;
    internal override Field[] Fields => _all ??= baseType != null && ByType.TryGetValue(baseType, out var b) ? b.Fields!.Concat(own).ToArray() : own;
    internal override void Save(Saver s, object o) => s.Fields(Fields, o, null);
    internal override object Create(Loader l, object? old, bool exact)
    {
        // Initialisers only matter for fields that the data does not cover.
        if (make != null && (keepsNotSaved || !exact || l.Foreign && Array.Exists(Fields, f => f.Local)))
            try { return make(); } catch (Exception) { }
        return RuntimeHelpers.GetUninitializedObject(type);
    }
    internal override void Fill(Loader l, object o) => l.Fields(Fields, o, name, make);
    internal override Variant Inspect(object o, int depth) => InspectFields(Fields, o, depth);
    internal static Dictionary<string, Variant> InspectFields(Field[] fields, object? o, int depth)
    {
        var m = new Dictionary<string, Variant>();
        foreach (var f in fields) m[f.Name] = f.Inspect(o, depth);
        return m;
    }
}

/// <summary>Base for collections: a count, then the items.</summary>
internal abstract class ItemsHeap<C, T>(string kind) : Heap where C : class
{
    protected static Codec<T> Item => Codec<T>.Need;
    protected override string MakeName() => $"{kind}<{Item.Sig}|{typeof(T)}>";
    protected abstract int Count(C c);
    protected abstract IEnumerable<T> Items(C c);
    protected abstract C Make(int count, C? old);
    protected abstract void Clear(C c);
    protected abstract void Add(C c, T item);
    protected virtual void Extra(Saver s, C c) { }
    protected virtual void Finish(Loader l, C c) { }

    internal override void Save(Saver s, object o)
    {
        var c = (C)o;
        s.B.Raw(Count(c));
        foreach (var x in Items(c)) Item.Write(s, x);
        Extra(s, c);
    }
    internal override object Create(Loader l, object? old, bool exact) => Make(Math.Clamp(l.B.Get<int>(), 0, l.B.Len), old as C);
    internal override void Fill(Loader l, object o)
    {
        var c = (C)o;
        Clear(c);
        var n = l.B.Get<int>();
        for (var i = 0; i < n; i++) Add(c, Item.Read(l, default!));
        Finish(l, c);
    }
    internal override Variant Inspect(object o, int depth) => Items((C)o).Take(200).Select(x => Item.Inspect(x, depth)).ToList();
}
internal sealed class ListHeap<T>() : ItemsHeap<List<T>, T>("List")
{
    protected override int Count(List<T> c) => c.Count;
    protected override IEnumerable<T> Items(List<T> c) => c;
    protected override List<T> Make(int n, List<T>? old) => new(n);
    protected override void Clear(List<T> c) => c.Clear();
    protected override void Add(List<T> c, T x) => c.Add(x);
}
internal sealed class QueueHeap<T>() : ItemsHeap<Queue<T>, T>("Queue")
{
    protected override int Count(Queue<T> c) => c.Count;
    protected override IEnumerable<T> Items(Queue<T> c) => c;
    protected override Queue<T> Make(int n, Queue<T>? old) => new(n);
    protected override void Clear(Queue<T> c) => c.Clear();
    protected override void Add(Queue<T> c, T x) => c.Enqueue(x);
}
internal sealed class StackHeap<T>() : ItemsHeap<Stack<T>, T>("Stack")
{
    protected override int Count(Stack<T> c) => c.Count;
    protected override IEnumerable<T> Items(Stack<T> c) => c.Reverse();
    protected override Stack<T> Make(int n, Stack<T>? old) => new(n);
    protected override void Clear(Stack<T> c) => c.Clear();
    protected override void Add(Stack<T> c, T x) => c.Push(x);
}
internal sealed class SortedSetHeap<T>() : ItemsHeap<SortedSet<T>, T>("SortedSet")
{
    internal override bool Late => true;
    protected override int Count(SortedSet<T> c) => c.Count;
    protected override IEnumerable<T> Items(SortedSet<T> c) => c;
    protected override SortedSet<T> Make(int n, SortedSet<T>? old) => new(old?.Comparer);
    protected override void Clear(SortedSet<T> c) => c.Clear();
    protected override void Add(SortedSet<T> c, T x) => c.Add(x);
}
internal sealed class HashSetHeap<T>() : ItemsHeap<HashSet<T>, T>("HashSet")
{
    internal override bool Late => true;
    protected override int Count(HashSet<T> c) => c.Count;
    protected override IEnumerable<T> Items(HashSet<T> c) => c;
    protected override HashSet<T> Make(int n, HashSet<T>? old) => new(n, old?.Comparer);
    protected override void Clear(HashSet<T> c) { c.Clear(); c.TrimExcess(); }
    protected override void Add(HashSet<T> c, T x) => c.Add(x);
    protected override void Extra(Saver s, HashSet<T> c) => s.Gaps(HashLayout.Gaps(c));
    protected override void Finish(Loader l, HashSet<T> c)
    {
        if (l.Gaps() is { } g && g.Length > 0) { c.EnsureCapacity(c.Count + g.Length); HashLayout.Open(c, g); }
    }
}
internal sealed class ArrayHeap<T>() : Heap
{
    protected override string MakeName() => $"Array<{Codec<T>.Need.Sig}|{typeof(T)}>";
    internal override void Save(Saver s, object o)
    {
        var a = (T[])o;
        s.B.Raw(a.Length);
        var c = Codec<T>.Need;
        foreach (var x in a) c.Write(s, x);
    }
    internal override object Create(Loader l, object? old, bool exact) => new T[Math.Clamp(l.B.Get<int>(), 0, l.B.Len)];
    internal override void Fill(Loader l, object o)
    {
        var a = (T[])o;
        var n = l.B.Get<int>();
        var c = Codec<T>.Need;
        for (var i = 0; i < n && i < a.Length; i++) a[i] = c.Read(l, default!);
    }
    internal override Variant Inspect(object o, int depth) => ((T[])o).Take(200).Select(x => Codec<T>.Need.Inspect(x, depth)).ToList();
}
/// <summary>Arrays with two or three dimensions.</summary>
internal sealed class GridHeap<T>(int rank) : Heap
{
    protected override string MakeName() => $"Array{rank}<{Codec<T>.Need.Sig}|{typeof(T)}>";
    internal override void Save(Saver s, object o)
    {
        var a = (Array)o;
        for (var d = 0; d < rank; d++) s.B.Raw(a.GetLength(d));
        var c = Codec<T>.Need;
        if (o is T[,] a2) foreach (var x in a2) c.Write(s, x);
        else foreach (var x in (T[,,])o) c.Write(s, x);
    }
    internal override object Create(Loader l, object? old, bool exact)
    {
        int Side() => Math.Clamp(l.B.Get<int>(), 0, l.B.Len);
        int a = Side(), b = Side();
        return rank == 2 ? new T[a, b] : new T[a, b, Side()];
    }
    internal override void Fill(Loader l, object o)
    {
        l.B.Skip(4 * rank);
        var c = Codec<T>.Need;
        if (o is T[,] a) { for (var i = 0; i < a.GetLength(0); i++) for (var j = 0; j < a.GetLength(1); j++) a[i, j] = c.Read(l, default!); }
        else { var b = (T[,,])o; for (var i = 0; i < b.GetLength(0); i++) for (var j = 0; j < b.GetLength(1); j++) for (var k = 0; k < b.GetLength(2); k++) b[i, j, k] = c.Read(l, default!); }
    }
    internal override Variant Inspect(object o, int depth)
    {
        if (o is not T[,] a) return $"{typeof(T).Name}[{string.Join(", ", Enumerable.Range(0, rank).Select(((Array)o).GetLength))}]";
        return Enumerable.Range(0, Math.Min(200, a.GetLength(0))).Select(i => (Variant)Enumerable.Range(0, Math.Min(200, a.GetLength(1))).Select(j => Codec<T>.Need.Inspect(a[i, j], depth)).ToList()).ToList();
    }
}
/// <summary>Dictionary and SortedDictionary.</summary>
internal sealed class MapHeap<K, V>(bool sorted) : Heap where K : notnull
{
    protected override string MakeName() => $"{(sorted ? "Sorted" : "")}Dictionary<{Codec<K>.Need.Sig}|{typeof(K)},{Codec<V>.Need.Sig}|{typeof(V)}>";
    internal override bool Late => true;
    internal override void Save(Saver s, object o)
    {
        s.B.Raw(((ICollection<KeyValuePair<K, V>>)o).Count);
        var (k, v) = (Codec<K>.Need, Codec<V>.Need);
        if (o is Dictionary<K, V> d)
        {
            foreach (var p in d) { k.Write(s, p.Key); v.Write(s, p.Value); }
            s.Gaps(HashLayout.Gaps(d));
        }
        else foreach (var p in (SortedDictionary<K, V>)o) { k.Write(s, p.Key); v.Write(s, p.Value); }
    }
    internal override object Create(Loader l, object? old, bool exact) => sorted
        ? new SortedDictionary<K, V>((old as SortedDictionary<K, V>)?.Comparer)
        : new Dictionary<K, V>(Math.Clamp(l.B.Get<int>(), 0, l.B.Len), (old as Dictionary<K, V>)?.Comparer);
    internal override void Fill(Loader l, object o)
    {
        var m = (IDictionary<K, V>)o;
        m.Clear();
        (o as Dictionary<K, V>)?.TrimExcess();
        var (k, v) = (Codec<K>.Need, Codec<V>.Need);
        for (var n = l.B.Get<int>(); n > 0; n--)
        {
            var key = k.Read(l, default!);
            var value = v.Read(l, default!);
            if (key != null) m[key] = value;
        }
        if (o is Dictionary<K, V> d && l.Gaps() is { Length: > 0 } g) { d.EnsureCapacity(d.Count + g.Length); HashLayout.Open(d, g); }
    }
    internal override Variant Inspect(object o, int depth)
    {
        var m = new Dictionary<string, Variant>();
        foreach (var (k, v) in (IDictionary<K, V>)o)
        {
            if (m.Count == 200) break;
            m[k is Node n ? n.GetPath() : Codec<K>.Need.Inspect(k, depth).ToString()] = Codec<V>.Need.Inspect(v, depth);
        }
        return m;
    }
}
