using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using Mote.State;

namespace Mote.Interop;

/// <summary>Script classes, and running their code.</summary>
internal static class Scripts
{
    static readonly Dictionary<string, ScriptInfo> _byName = new();
    static readonly Dictionary<Type, ScriptInfo> _byType = new();
    internal static readonly List<StaticInfo> Statics = new();
    /// <summary>What empties the static [Cache] fields.</summary>
    internal static readonly List<System.Action> Forget = new();
    /// <summary>Node whose code runs now; named in log lines.</summary>
    internal static Node? Current;

    internal static void Add(ScriptInfo i)
    {
        if (_byType.TryAdd(i.Type, i)) _byName[i.Name] = i;
    }
    internal static ScriptInfo? Find(Type t) => _byType.GetValueOrDefault(t);
    internal static ScriptInfo? Find(string name) => _byName.GetValueOrDefault(name) is { New: not null } i ? i : null;

    /// <summary>The node for an object made with <c>new</c>.</summary>
    internal static void CreateNode(Node n)
    {
        var info = Find(n.GetType());
        if (info == null && n.GetType().Assembly != typeof(Node).Assembly)
            throw new InvalidOperationException($"{n.GetType().Name} is not a script class that can be created; it must be a non-generic `public partial class`");
        var outer = Table.Making;
        Table.Making = n;
        try
        {
            using var b = Buf.Rent();
            b.Str(NodeTypes.Names[n.TypeId]);
            b.Str(info?.Name ?? "");
            Native.Call(EngineOp.Create, b);
            n._id = b.Get<ulong>();
            Table.Put(n);
        }
        finally { Table.Making = outer; }
    }

    internal static void Attach(ulong id, int type, string name)
    {
        var info = Find(name) ?? throw new InvalidOperationException($"class {name} is abstract; use a class that derives from it");
        if (Table.Peek(id) is { } there && there.GetType() == info.Type) return;
        if (Table.Making is { } m && m._id == 0 && m.GetType() == info.Type)
        {
            m._id = id;
            Table.Put(m);
            return;
        }
        int needs = ((Node?)info.Pristine)?.TypeId ?? 0;
        if (!Table.IsA(type, needs))
            throw new InvalidOperationException($"class {name} is for a {NodeTypes.Names[needs]}, but this node is a {NodeTypes.Names[type]}. Change the node type in the scene or the base class of {name}.");
        var outer = Current;
        try
        {
            Current = null;
            Table.Put(info.Make(id));
        }
        catch (Exception e) { throw new InvalidOperationException($"the constructor of {name} failed: {Errors.Describe(e, name + "()")}"); }
        finally { Current = outer; }
    }

    static readonly string[] CallbackNames = ["_EnterTree", "_Ready", "_PhysicsProcess", "_Process", "_ExitTree", "", "", "_Input"];

    /// <summary>One callback on many nodes. An exception ends it for its node only.</summary>
    internal static void Run(int cb, double dt, InputEvent? e, Buf b)
    {
        var outer = Current;
        if (cb == 3) Waits.Advance();
        var n = b.Get<int>();
        for (var i = 0; i < n;)
        {
            try
            {
                // One `try` around the loop costs less than one per node.
                for (; i < n; i++)
                {
                    if (Table.Peek(b.Get<ulong>()) is not { } node || (node._off >> cb & 1) != 0) continue;
                    Current = node;
                    switch (cb)
                    {
                        case 0: node._EnterTree(); break;
                        case 1: node._Ready(); break;
                        case 2: node._PhysicsProcess(dt); break;
                        case 3: node._Process(dt); break;
                        case 4: node._ExitTree(); break;
                        case 7: node._Input(e!); break;
                    }
                }
            }
            catch (Exception x)
            {
                i++;
                Errors.Report(x, Current, CallbackNames[cb]);
            }
        }
        Current = outer;
    }

    internal static Variant Call(ulong id, string method, Variant[] args)
    {
        var node = Table.Peek(id) ?? throw new InvalidOperationException("the script object is gone");
        var outer = Current;
        Current = node;
        try
        {
            if (method[0] == '@') return Signals.Handle(node, method, args);
            return node.__Call(method, args, out var r) ? r : throw new MissingMethodException($"{node.GetType().Name} has no method {method} that takes {args.Length} arguments");
        }
        catch (Exception e) when (e is not ScriptError) { throw new ScriptError(Errors.Describe(e, $"{node.GetType().Name}.{method}")); }
        finally { Current = outer; }
    }

    /// <summary>What a player asked for, from any computer: only methods marked [Order] can be reached this way.</summary>
    internal static void Order(ulong id, int by, string method, Variant[] args)
    {
        var node = Table.Peek(id) ?? throw new InvalidOperationException("the script object is gone");
        var known = false;
        for (var t = node.GetType(); t != null && Find(t) is { } i; t = i.BaseType) known |= Array.IndexOf(i.Orders, method) >= 0;
        if (!known) throw new InvalidOperationException($"{node.GetType().Name}.{method} is not marked [Order]");
        var outer = Net.By;
        Net.By = by;
        try { Call(id, method, args); }
        finally { Net.By = outer; }
    }

    static ExportInfo? Export(Type? t, string name)
    {
        for (; t != null && Find(t) is { } i; t = i.BaseType)
            if (Array.Find(i.Exports, e => e.Name == name) is { } x) return x;
        return null;
    }
    internal static Variant Get(ulong id, string field) => Table.Peek(id) is { } n && Export(n.GetType(), field) is { } e ? e.Get(n) : throw new MissingFieldException(field);
    internal static void Set(ulong id, string field, Variant v)
    {
        var n = Table.Peek(id) ?? throw new InvalidOperationException("the script object is gone");
        if (Export(n.GetType(), field) is { } e) e.Set(n, v);
        // Tools and tests also reach fields that are not exported.
        else (Array.Find(Find(n.GetType())?.AllFields ?? [], f => f.Name == field) ?? throw new MissingFieldException(field)).Assign(n, v);
    }
    internal static Dictionary<string, Variant> State(ulong id) =>
        Table.Peek(id) is { } n && Find(n.GetType()) is { } i ? ClassHeap.InspectFields(i.AllFields, n, 0) : new();

    /// <summary>One field without reading the others, which can be the whole world of a game.</summary>
    internal static List<Variant> Field(ulong id, string name)
    {
        if (Table.Peek(id) is not { } n || Find(n.GetType()) is not { } i) return [];
        static string Plain(string s) => s.Replace("_", "").ToLowerInvariant();
        var f = Array.FindLast(i.AllFields, f => f.Name == name) ?? Array.Find(i.AllFields, f => Plain(f.Name) == Plain(name));
        return f == null ? [] : [f.Inspect(n, 0)];
    }

    internal static List<Variant> Describe()
    {
        var l = new List<Variant>();
        foreach (var i in _byName.Values)
        {
            if (i.New == null) continue;
            // Members of script base classes count as the class's own.
            var chain = new List<ScriptInfo>();
            for (ScriptInfo? c = i; c != null; c = c.BaseType != null ? Find(c.BaseType) : null) chain.Insert(0, c);
            static Dictionary<string, Variant> Member(string name, string ty, string doc) => new() { ["name"] = name, ["ty"] = ty, ["doc"] = doc };
            List<Variant> Members(Func<ScriptInfo, MemberInfo[]> of) => chain.SelectMany(of).GroupBy(m => m.Name).Select(g => (Variant)Member(g.Key, g.Last().Type, g.Last().Doc)).ToList();
            var exports = chain.SelectMany(c => c.Exports).Select(e =>
            {
                var m = Member(e.Name, e.Type, e.Doc);
                try { if (i.Pristine is { } p) m["default"] = e.Get(p); }
                catch (Exception) { }
                return (Variant)m;
            }).ToList();
            l.Add(new Dictionary<string, Variant>
            {
                ["name"] = i.Name, ["base"] = i.Base, ["doc"] = i.Doc, ["file"] = i.File,
                ["callbacks"] = chain.Aggregate(0, (a, c) => a | c.Callbacks),
                ["exports"] = exports, ["methods"] = Members(c => c.Methods), ["signals"] = Members(c => c.Signals),
            });
        }
        return l;
    }
}

/// <summary>An exception of a script that was already described, on its way through the engine.</summary>
internal sealed class ScriptError(string text) : Exception(text);

/// <summary>Turns exceptions into one line that names the place in the script.</summary>
internal static class Errors
{
    internal static void Report(Exception e, Node? node, string where)
    {
        var text = Describe(e, node != null ? $"{node.GetType().Name}.{where}" : where);
        using var b = Buf.Rent();
        b.Raw((byte)3);
        b.Raw(node?._id ?? 0);
        b.Str(text);
        Native.Call(EngineOp.Log, b);
    }

    /// <summary><c>NullReferenceException in Player.Shoot (Player.cs:33): ...</c></summary>
    internal static string Describe(Exception e, string where)
    {
        while (e is AggregateException or System.Reflection.TargetInvocationException && e.InnerException != null) e = e.InnerException;
        if (e is ScriptError) return e.Message;
        var place = "";
        var trace = new StackTrace(e, true);
        for (var i = 0; i < trace.FrameCount; i++)
        {
            var f = trace.GetFrame(i)!;
            var m = DiagnosticMethodInfo.Create(f);
            var type = m?.DeclaringTypeName ?? "";
            if (m == null || type.StartsWith("Mote.", StringComparison.Ordinal) && m.DeclaringAssemblyName.StartsWith("Mote.Sdk", StringComparison.Ordinal) || type.StartsWith("System.", StringComparison.Ordinal)
                // On ARM the runtime throws some errors, such as a division by zero, from a helper of its own.
                || type.StartsWith("Internal.", StringComparison.Ordinal)) continue;
            // The caller already said which method it called.
            if (m.Name != "__Call") where = Pretty(type, m.Name);
            // On ARM the error of an inlined method can lie outside its lines, in the generated file.
            if (m.Name == "__Call" && f.GetFileName()?.EndsWith(".g.cs", StringComparison.Ordinal) == true
                && Array.Find(Scripts.Find(type.Split('.')[^1])?.Methods ?? [], x => where.EndsWith("." + x.Name, StringComparison.Ordinal)) is { At: not "" } x) place = $" ({x.At})";
            else if (f.GetFileName() is { } file) place = $" ({Path.GetFileName(file)}:{f.GetFileLineNumber()})";
            break;
        }
        return $"{e.GetType().Name} in {where}{place}: {e.Message}";
    }

    /// <summary>Undo the compiler's names for async methods and lambdas: <c>Player+&lt;Attack&gt;d__5.MoveNext</c>.</summary>
    static string Pretty(string type, string method)
    {
        static string? Inner(string s) => s.IndexOf('<') is >= 0 and var a && s.IndexOf('>', a) is > 0 and var b && b > a + 1 ? s[(a + 1)..b] : null;
        var name = Inner(method) ?? Inner(type) ?? method;
        var cut = type.IndexOfAny(['<']);
        if (cut > 0) type = type[..cut].TrimEnd('+', '.');
        return $"{type.Split('.')[^1].Replace('+', '.')}.{name}";
    }
}
