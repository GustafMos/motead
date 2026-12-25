using System;
using System.Collections.Generic;
using System.Linq;
using Mote.Interop;

namespace Mote.State;

/// <summary>
/// Writes all script state. Objects are numbered in the order they are met and written as separate
/// records after the scripts, so shared and circular references work and depth does not matter. Each
/// class carries its field names and types, so data can be read by name after the code has changed.
///
/// <code>
/// magic u32, reload u8, table offset u32
/// statics: count, { class name, schema, fields }
/// scripts: count, { node u64, class name, schema, switched off u8, fields }
/// waits, key counters
/// records: { kind u8, node u64 (freed scripts only), type name, schema, length, content }
/// table: record count, names, schemas { count, { field name, sig } }
/// </code>
/// </summary>
internal sealed class Saver
{
    internal const uint Magic = 0x4d53_4331;
    internal const uint NodeRef = 0xffff_ffff;

    internal Buf B = null!;
    readonly bool _reload;
    readonly Dictionary<object, uint> _ids = new(ReferenceEqualityComparer.Instance);
    readonly List<object> _records = new();
    readonly Dictionary<string, int> _names = new();
    readonly Dictionary<Field[], int> _schemas = new(ReferenceEqualityComparer.Instance);

    Saver(bool reload) => _reload = reload;

    internal static void Save(Buf o, bool reload)
    {
        var s = new Saver(reload) { B = o };
        o.Raw(Magic);
        o.Raw(reload);
        var table = o.Len;
        o.Raw(0);
        o.Raw(Scripts.Statics.Count);
        foreach (var c in Scripts.Statics)
        {
            o.Raw(s.Name(c.Name));
            o.Raw(s.Schema(c.Fields));
            s.Fields(c.Fields, null, null);
        }
        var scripts = Table.Slots.Where(n => n != null && Scripts.Find(n.GetType()) != null).ToList();
        o.Raw(scripts.Count);
        foreach (var n in scripts) s.Script(n!);
        Waits.Save(s);
        for (var i = 0; i < s._records.Count; i++) s.Record(s._records[i]);
        Patch(o, table, o.Len);
        o.Raw(s._records.Count);
        o.Raw(s._names.Count);
        foreach (var n in s._names.Keys) o.Str(n);
        o.Raw(s._schemas.Count);
        foreach (var f in s._schemas.Keys)
        {
            o.Raw(f.Length);
            foreach (var x in f) { o.Str(x.Name); o.Str(x.Sig); }
        }
    }
    static unsafe void Patch(Buf o, int at, int v) => System.Runtime.CompilerServices.Unsafe.WriteUnaligned(o.P + at, v);

    internal int Name(string n)
    {
        if (!_names.TryGetValue(n, out var i)) _names[n] = i = _names.Count;
        return i;
    }
    int Schema(Field[] f)
    {
        if (!_schemas.TryGetValue(f, out var i)) _schemas[f] = i = _schemas.Count;
        return i;
    }

    void Script(Node n)
    {
        var info = Scripts.Find(n.GetType())!;
        B.Raw(n._id);
        B.Raw(Name(info.Name));
        B.Raw(Schema(info.AllFields));
        B.Raw(n._off);
        Fields(info.AllFields, n, _reload ? info.Pristine : null);
    }

    /// <summary>With <paramref name="pristine"/>, fields that still hold their initial value are marked as absent.</summary>
    internal void Fields(Field[] fields, object? o, object? pristine)
    {
        if (_parts != null) { SharedFields(fields, o); return; }
        foreach (var f in fields)
        {
            if (_reload)
            {
                var keep = pristine == null || !Same(f, o, pristine);
                B.Raw(keep);
                if (!keep) continue;
            }
            f.Save(this, o);
        }
    }
    static bool Same(Field f, object? a, object b)
    {
        var refs = f.Sig == "ref";
        if (!refs && (f.Sig.Contains("ref", StringComparison.Ordinal) || f.Sig == "any")) return false;
        using Buf x = Buf.Rent(), y = Buf.Rent();
        var (sx, sy) = (new Saver(false) { B = x }, new Saver(false) { B = y });
        f.Save(sx, a);
        f.Save(sy, b);
        return x.Span.SequenceEqual(y.Span) && !(refs && sx._records.Count > 0);
    }

    internal void Ref(object? o)
    {
        if (o == null) { B.Raw(0u); return; }
        if (_parts != null) { SharedRef(o); return; }
        if (o is Node n)
        {
            B.Raw(NodeRef);
            B.Raw(n._id);
            B.Raw(n.TypeId);
            var info = Scripts.Find(n.GetType());
            B.Raw(info == null ? -1 : Name(info.Name));
            // A freed script that something still points to keeps its fields readable.
            if (info != null && !ReferenceEquals(Table.Peek(n._id), n) && _ids.TryAdd(n, 0)) _records.Add(n);
            return;
        }
        if (!_ids.TryGetValue(o, out var id))
        {
            _records.Add(o);
            _ids[o] = id = (uint)_records.Count;
        }
        B.Raw(id);
    }

    void Record(object o)
    {
        B.Raw((byte)(o is Node ? 1 : 0));
        if (o is Node n) B.Raw(n._id);
        var info = o is Node ? Scripts.Find(o.GetType()) : null;
        var heap = info == null ? Heap.Of(o) : null;
        var fields = info?.AllFields ?? heap!.Fields;
        B.Raw(Name(info?.Name ?? heap!.Name));
        B.Raw(fields == null ? -1 : Schema(fields));
        var at = B.Len;
        B.Raw(0);
        if (info != null) Fields(fields!, o, null);
        else heap!.Save(this, o);
        Patch(B, at, B.Len - at - 4);
    }

    // ------------------------------------------------------------ comparing computers

    /// <summary>Fingerprints by "Class.Field"; null when saving.</summary>
    Dictionary<string, ulong>? _parts;
    readonly Dictionary<Field[], (string[] Names, ulong[] Sums)> _sums = new(ReferenceEqualityComparer.Instance);
    readonly List<string> _froms = new();
    string _from = "", _class = "";

    /// <summary>
    /// A fingerprint for each field of all shared state, over every object that has it. Nodes count by the
    /// order in which they are met, because their numbers differ between computers.
    /// </summary>
    internal static void Shared(Buf i, Buf o)
    {
        using var b = Buf.Rent();
        var s = new Saver(false) { B = b, _parts = new() };
        foreach (var c in Scripts.Statics)
        {
            s._class = c.Name;
            s.SharedFields(c.Fields, null);
        }
        for (var n = i.Get<int>(); n > 0; n--)
        {
            if (Table.Peek(i.Get<ulong>()) is not { } node || Scripts.Find(node.GetType()) is not { } info) continue;
            s._class = info.Name;
            s.SharedFields(info.AllFields, node);
        }
        for (var k = 0; k < s._records.Count; k++)
        {
            var x = s._records[k];
            s._from = s._froms[k];
            var heap = Heap.Of(x);
            s._class = heap.Fields == null ? "" : heap.Name;
            var at = b.Len;
            heap.Save(s, x);
            s._parts[s._from] = Mix(s._parts.GetValueOrDefault(s._from), b.Span[at..]);
            b.Len = at;
        }
        foreach (var (names, sums) in s._sums.Values)
            for (var k = 0; k < names.Length; k++)
                if (sums[k] != 0) s._parts[names[k]] = (s._parts.GetValueOrDefault(names[k]) ^ sums[k]) * 0x9E37_79B9_7F4A_7C15;
        o.Raw(s._parts.Count);
        foreach (var (k, v) in s._parts) { o.Str(k); o.Raw(v); }
    }
    static ulong Mix(ulong h, ReadOnlySpan<byte> b)
    {
        h = (h ^ (ulong)b.Length) * 0x9E37_79B9_7F4A_7C15;
        for (; b.Length >= 8; b = b[8..]) h = ulong.RotateLeft((h ^ System.Buffers.Binary.BinaryPrimitives.ReadUInt64LittleEndian(b)) * 0xD6E8_FEB8_6659_FD93, 29);
        foreach (var x in b) h = ulong.RotateLeft((h ^ x) * 0xD6E8_FEB8_6659_FD93, 29);
        return h;
    }
    void SharedFields(Field[] fields, object? o)
    {
        if (!_sums.TryGetValue(fields, out var s)) _sums[fields] = s = (Array.ConvertAll(fields, f => $"{_class}.{f.Name}"), new ulong[fields.Length]);
        for (var i = 0; i < fields.Length; i++)
        {
            if (fields[i].Local) continue;
            var at = B.Len;
            _from = s.Names[i];
            fields[i].Save(this, o);
            s.Sums[i] = Mix(s.Sums[i], B.Span[at..]);
            B.Len = at;
        }
    }
    void SharedRef(object o)
    {
        if (!_ids.TryGetValue(o, out var id))
        {
            _ids[o] = id = (uint)_ids.Count + 1;
            if (o is not Node) { _records.Add(o); _froms.Add(_from); }
        }
        B.Raw(id);
        if (o is Node n) B.Raw(n.TypeId);
    }

    internal void Gaps(int[]? g)
    {
        B.Raw(g?.Length ?? 0);
        if (g != null) foreach (var x in g) B.Raw(x);
    }
}

/// <summary>Reads what <see cref="Saver"/> wrote, by position when the classes are unchanged and by name otherwise.</summary>
internal sealed class Loader
{
    internal readonly Buf B;
    bool _reload;
    string[] _names = null!;
    (string Name, string Sig)[][] _schemas = null!;
    readonly Dictionary<(int, Field[]), int[]?> _maps = new();
    struct Rec { public ulong Node; public int Name, Schema, At; public object? Obj; public bool Reused; }
    Rec[] _recs = null!;
    readonly Queue<int> _early = new(), _late = new();
    readonly Dictionary<ulong, Node> _freed = new();
    readonly HashSet<string> _notes = new();
    /// <summary>The data comes from another computer in the same game: what is marked [Local] stays as it is here.</summary>
    internal readonly bool Foreign;

    Loader(Buf b, bool foreign) => (B, Foreign) = (b, foreign);
    internal void Note(string text) => _notes.Add(text);
    /// <summary>Set when a saved object has no place in the code any more, so that a field could not take it.</summary>
    internal bool Lost;

    internal static void Load(Buf b, bool foreign)
    {
        var l = new Loader(b, foreign);
        Native.Quiet = true;
        if (!HashLayout.Works) l.Note($"this .NET version stores dictionaries in an unknown way, so their order may differ from the original run after items were removed ({HashLayout.Problem})");
        try { l.Run(); }
        finally { Native.Quiet = false; }
        foreach (var n in l._notes) GD.PushWarning($"scripts restored with a difference: {n}");
        Waits.ReportLost();
    }

    void Run()
    {
        if (B.Get<uint>() != Saver.Magic) throw new FormatException("this is not saved script state");
        _reload = B.Get<bool>();
        var table = B.Get<int>();
        var body = B.Pos;
        B.Pos = table;
        _recs = new Rec[Count()];
        _names = new string[Count()];
        for (var i = 0; i < _names.Length; i++) _names[i] = B.GetStr();
        _schemas = new (string, string)[Count()][];
        for (var i = 0; i < _schemas.Length; i++)
        {
            _schemas[i] = new (string, string)[Count()];
            foreach (ref var f in _schemas[i].AsSpan()) f = (B.GetStr(), B.GetStr());
        }

        // Script objects are used again where the same node and class still has one: handlers that
        // are lambdas and pending waits point to them.
        var alive = new Dictionary<ulong, Node>();
        foreach (var n in Table.Slots.Concat(Signals.Owners()).Concat(Waits.Owners()))
            if (n != null) alive.TryAdd(n._id, n);
        var slots = new Node?[Table.Slots.Length];
        (Table.Slots, var old) = (slots, Table.Slots);
        foreach (var n in old)
            if (n != null && Scripts.Find(n.GetType()) == null && Table.Info(n._id) is { Alive: true } i && i.Type == n.TypeId) Table.Put(n);

        // First pass: make every script object, so that references find them.
        B.Pos = body;
        var statics = Count();
        var starts = new List<(int Name, int Schema, int At)>();
        for (var i = 0; i < statics; i++)
        {
            starts.Add((B.Get<int>(), B.Get<int>(), B.Pos));
            SkipFields(starts[^1].Schema);
        }
        var scripts = new List<(Node? N, bool Reused, int Schema, int At)>();
        for (var n = Count(); n > 0; n--)
        {
            var id = B.Get<ulong>();
            var name = _names[B.Get<int>()];
            var schema = B.Get<int>();
            var off = B.Get<byte>();
            var info = Scripts.Find(name);
            Node? o = null;
            var reused = false;
            // A class that is gone leaves a plain node.
            if (info != null)
            {
                // Data without the fields that were untouched needs an object where they still are.
                o = _reload ? null : Mine(alive, id, info.Type);
                reused = o != null;
                o ??= info.Make(id);
                o._off = off;
                Table.Put(o);
            }
            scripts.Add((o, reused, schema, B.Pos));
            SkipFields(schema);
        }
        var waits = B.Pos;
        Waits.Skip(B);
        for (var i = 0; i < _recs.Length; i++)
        {
            ref var r = ref _recs[i];
            if (B.Get<byte>() == 1) r.Node = B.Get<ulong>();
            r.Name = B.Get<int>();
            r.Schema = B.Get<int>();
            var len = B.Get<int>();
            r.At = B.Pos;
            B.Skip(len);
            if (r.Node != 0 && Scripts.Find(_names[r.Name]) is { } info)
            {
                r.Reused = !_reload && alive.TryGetValue(r.Node, out var a) && a.GetType() == info.Type;
                var o = r.Reused ? alive[r.Node] : info.Make(r.Node);
                _freed[r.Node] = o;
                r.Obj = o;
                _early.Enqueue(i);
            }
        }

        // Second pass: contents. Statics first, because readonly ones keep their object.
        foreach (var (name, schema, at) in starts)
        {
            B.Pos = at;
            if (Scripts.Statics.Find(s => s.Name == _names[name]) is { } c) Read(c.Fields, schema, null, c.Name);
        }
        foreach (var (n, reused, schema, at) in scripts)
        {
            B.Pos = at;
            if (n != null) ReadNode(n, reused, schema, n.GetType().Name);
        }
        B.Pos = waits;
        Waits.Load(this);
        while (_early.TryDequeue(out var i) || _late.TryDequeue(out i))
        {
            ref var r = ref _recs[i];
            B.Pos = r.At;
            _schema = r.Schema;
            if (r.Node != 0) ReadNode((Node)r.Obj!, r.Reused, r.Schema, _names[r.Name]);
            else Heap.Of(r.Obj!).Fill(this, r.Obj!);
        }
        // What scripts worked out before belongs to the game that is gone.
        if (_reload) return;
        foreach (var f in Scripts.Forget) f();
        foreach (var n in Table.Slots)
            if (n != null)
                for (var i = Scripts.Find(n.GetType()); i != null; i = i.BaseType is { } b ? Scripts.Find(b) : null) i.Forget?.Invoke(n);
    }
    int _schema;

    /// <summary>
    /// The object that had this node here. On another computer the same node can have another number; then it
    /// is the only one of its class, or a new object is made.
    /// </summary>
    Node? Mine(Dictionary<ulong, Node> alive, ulong id, Type type)
    {
        if (alive.TryGetValue(id, out var a) && a.GetType() == type) return a;
        if (!Foreign) return null;
        Node? only = null;
        foreach (var n in alive.Values)
            if (n.GetType() == type)
            {
                if (only != null) return null;
                only = n;
            }
        if (only != null) only._id = id;
        return only;
    }

    int Count()
    {
        var n = B.Get<int>();
        return n >= 0 && n <= B.Len ? n : throw new FormatException("damaged data");
    }
    internal string NameAt(int i) => _names[i];
    internal int[] Gaps()
    {
        var g = new int[Count()];
        foreach (ref var x in g.AsSpan()) x = B.Get<int>();
        return g;
    }

    /// <summary>Fields of a plain object, from inside <see cref="Heap.Fill"/>.</summary>
    internal void Fields(Field[] fields, object o, string name, Func<object>? make) => Read(fields, _schema, o, name, make);

    /// <summary>Position in <paramref name="fields"/> of each saved field; null when they are the same.</summary>
    int[]? Map(Field[] fields, int schema, string name)
    {
        if (_maps.TryGetValue((schema, fields), out var map)) return map;
        var saved = _schemas[schema];
        var at = new int[saved.Length];
        var same = saved.Length == fields.Length;
        for (var i = 0; i < saved.Length; i++)
        {
            at[i] = Array.FindIndex(fields, f => f.Name == saved[i].Name);
            if (at[i] >= 0 && fields[at[i]].Sig != saved[i].Sig)
            {
                Note($"{name}.{saved[i].Name} changed its type and starts again from its initial value");
                at[i] = -1;
            }
            same &= at[i] == i;
        }
        return _maps[(schema, fields)] = same ? null : at;
    }
    void ReadNode(Node n, bool reused, int schema, string name)
    {
        var info = Scripts.Find(n.GetType())!;
        Read(info.AllFields, schema, n, name, () => info.Make(n._id), reused);
    }
    /// <summary>
    /// Fields that the data does not cover, or whose object the code no longer knows, get their initial
    /// value from <paramref name="make"/>. A <paramref name="reused"/> object holds values of the running game instead.
    /// </summary>
    void Read(Field[] fields, int schema, object? o, string name, Func<object>? make = null, bool reused = false)
    {
        object? made = null;
        object? Initial()
        {
            if (made == null && make != null)
                try { made = make(); } catch (Exception) { make = null; }
            return made;
        }

        var map = Map(fields, schema, name);
        var saved = _schemas[schema];
        if (reused && map != null)
            for (var i = 0; i < fields.Length; i++)
                if (!map.Contains(i) && !(Foreign && fields[i].Local) && Initial() is { } x) fields[i].Copy(x, o);
        for (var i = 0; i < saved.Length; i++)
        {
            if (_reload && !B.Get<bool>()) continue;
            var at = map == null ? i : map[i];
            if (at < 0 || Foreign && fields[at].Local) { Skip(saved[i].Sig); continue; }
            var start = B.Pos;
            Lost = false;
            fields[at].Load(this, o);
            if (!Lost) continue;
            Note($"{name}.{saved[i].Name} holds something that the code no longer has and {(o == null ? "keeps the value it had" : "starts again from its initial value")}");
            if (o == null || Initial() is not { } y) continue;
            // Once more, because other parts of the field may still be good.
            fields[at].Copy(y, o);
            B.Pos = start;
            fields[at].Load(this, o);
        }
    }
    void SkipFields(int schema)
    {
        foreach (var (_, sig) in _schemas[schema])
            if (!_reload || B.Get<bool>()) Skip(sig);
    }

    /// <summary>
    /// Step over a value by its signature: <c>name:bytes</c>, <c>string</c>, <c>any</c>, <c>ref</c>,
    /// <c>?inner</c>, or <c>name{field sig;field sig}</c>.
    /// </summary>
    internal void Skip(ReadOnlySpan<char> sig)
    {
        if (sig[0] == '?') { if (B.Get<bool>()) Skip(sig[1..]); }
        else if (sig[^1] == '}')
        {
            sig = sig[(sig.IndexOf('{') + 1)..^1];
            for (int i = 0, start = 0, depth = 0; i <= sig.Length && sig.Length > 0; i++)
            {
                if (i < sig.Length && sig[i] == '{') depth++;
                if (i < sig.Length && sig[i] == '}') depth--;
                if (depth != 0 || (i < sig.Length && sig[i] != ';')) continue;
                var part = sig[start..i];
                Skip(part[(part.IndexOf(' ') + 1)..]);
                start = i + 1;
            }
        }
        else if (sig is "ref") { if (B.Get<uint>() == Saver.NodeRef) B.Skip(14); }
        else if (sig is "string") B.Skip(Math.Max(B.Get<int>(), 0));
        else if (sig is "any")
        {
            var t = (Variant.Type)B.Get<byte>();
            if (t == Variant.Type.String) Skip("string");
            else if (t is Variant.Type.List or Variant.Type.Map or Variant.Type.Node) Skip("ref");
            else B.Skip(16);
        }
        else B.Skip(int.Parse(sig[(sig.LastIndexOf(':') + 1)..], System.Globalization.CultureInfo.InvariantCulture));
    }

    /// <summary>With <paramref name="gone"/>, something was saved, but the code has no type for it any more.</summary>
    internal object? Ref(object? old, out bool gone)
    {
        gone = false;
        var id = B.Get<uint>();
        if (id == 0) return null;
        if (id == Saver.NodeRef) return NodeAt(B.Get<ulong>(), B.Get<ushort>(), B.Get<int>());
        if (id > _recs.Length) throw new FormatException("damaged data");
        ref var r = ref _recs[id - 1];
        if (r.Obj != null) return r.Obj;
        var heap = Heap.Find(_names[r.Name]);
        if (heap == null)
        {
            Note($"objects of type {_names[r.Name]} no longer exist in the code");
            gone = true;
            return null;
        }
        var back = B.Pos;
        B.Pos = r.At;
        var exact = heap.Fields == null || Map(heap.Fields, r.Schema, _names[r.Name]) == null;
        r.Obj = heap.Create(this, old, exact);
        B.Pos = back;
        (heap.Late ? _late : _early).Enqueue((int)id - 1);
        return r.Obj;
    }
    /// <summary>For readonly statics: fill the object that is there instead of making another.</summary>
    internal void RefInto(object? existing)
    {
        var id = B.Get<uint>();
        if (id == 0 || id > _recs.Length || existing == null) return;
        ref var r = ref _recs[id - 1];
        if (!Heap.ByType.TryGetValue(existing.GetType(), out var heap) || heap.Name != _names[r.Name]) { Lost = true; return; }
        if (r.Obj != null) return;
        r.Obj = existing;
        (heap.Late ? _late : _early).Enqueue((int)id - 1);
    }

    internal Node? NodeAt(ulong id, int type, int name)
    {
        if (Table.Peek(id) is { } n) return n;
        if (_freed.TryGetValue(id, out n)) return n;
        // A plain object, also for freed nodes: IsInstanceValid then says false, as before.
        if (id == 0) return null;
        n = Table.Bound(id, null, () => NodeTypes.Create(type));
        if (Table.Info(id) is { Alive: true } i && i.Type == type) Table.Put(n);
        else _freed[id] = n;
        return n;
    }
}
