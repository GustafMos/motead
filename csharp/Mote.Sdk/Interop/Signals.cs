using System;
using System.Collections.Generic;
using System.Linq;
using Mote.Interop;

namespace Mote
{
    /// <summary>
    /// A handler for a signal: a method of a node by name, or any delegate. Named methods of scripts
    /// survive rewind, saved games and hot reload; lambdas survive only rewind in the running game.
    /// </summary>
    public readonly struct Callable
    {
        internal readonly Node? Target;
        internal readonly string? Method;
        internal readonly Delegate? D;
        internal readonly Func<Delegate, Variant[], Variant>? Invoke;

        public Callable(Node target, string method) { Target = target; Method = method; }
        internal Callable(Delegate d, Func<Delegate, Variant[], Variant>? invoke) { D = d; Invoke = invoke; }

        public static Callable From(Action a) => new(a, static (d, _) => { ((Action)d)(); return default; });
        public static Callable From<T1>(Action<T1> a) => new(a, static (d, v) => { ((Action<T1>)d)(Gen.Arg<T1>(v, 0)); return default; });
        public static Callable From<T1, T2>(Action<T1, T2> a) => new(a, static (d, v) => { ((Action<T1, T2>)d)(Gen.Arg<T1>(v, 0), Gen.Arg<T2>(v, 1)); return default; });
        public static Callable From<T1, T2, T3>(Action<T1, T2, T3> a) => new(a, static (d, v) => { ((Action<T1, T2, T3>)d)(Gen.Arg<T1>(v, 0), Gen.Arg<T2>(v, 1), Gen.Arg<T3>(v, 2)); return default; });
        public static implicit operator Callable(Action a) => From(a);
        public static implicit operator Callable(Action<Node> a) => From(a);
        public static implicit operator Callable(Action<string> a) => From(a);
    }
}

namespace Mote.Interop
{
    /// <summary>
    /// Connections live in the engine as (signal, target node, method name). A delegate is turned into
    /// that form by asking its target for the name; handlers without one get a key here.
    /// </summary>
    internal static class Signals
    {
        sealed record Handler(Delegate D, Func<Delegate, Variant[], Variant> Invoke, Node Owner, ulong Source, string Signal);
        static readonly Dictionary<string, Handler> _lambdas = new();
        static readonly Queue<string> _order = new();
        /// <summary>Handlers kept for rewind after their node is gone.</summary>
        const int Keep = 4096;

        internal static void Add(Node n, string signal, Action a) => Add(n, signal, Callable.From(a), false);
        internal static void Add<T1>(Node n, string signal, Action<T1> a) => Add(n, signal, Callable.From(a), false);
        internal static void Add<T1, T2>(Node n, string signal, Action<T1, T2> a) => Add(n, signal, Callable.From(a), false);
        internal static void Add<T1, T2, T3>(Node n, string signal, Action<T1, T2, T3> a) => Add(n, signal, Callable.From(a), false);
        internal static void RemoveHandler(Node n, string signal, Delegate a) => Remove(n, signal, new Callable(a, null));

        internal static void Clear() { _lambdas.Clear(); _order.Clear(); }
        internal static IEnumerable<Node?> Owners() => _lambdas.Values.Select(h => h.Owner);

        internal static void Add(Node source, string signal, Callable c, bool once)
        {
            if (c.D == null) { Connect(source, signal, c.Target!, c.Method!, once); return; }
            foreach (var d in c.D.GetInvocationList())
            {
                var (owner, name) = Name(d) ?? (d.Target as Node ?? Scripts.Current ?? source, Register(d, c.Invoke!, d.Target as Node ?? Scripts.Current ?? source, source, signal));
                Connect(source, signal, owner, name, once);
            }
        }
        /// <summary>Node and method name behind a delegate, when it is a method of a node.</summary>
        internal static (Node, string)? Name(Delegate d) => d.Target is Node n && n.__Handler(d) is { } m ? (n, m) : null;
        /// <summary>Store a delegate without a name and give it a key that is the same in every replay.</summary>
        internal static string Register(Delegate d, Func<Delegate, Variant[], Variant> invoke, Node owner, Node source, string signal)
        {
            var key = Keys.Next("@lambda");
            _lambdas[key] = new(d, invoke, owner, source._id, signal);
            _order.Enqueue(key);
            for (var i = _order.Count; i > 0 && _order.Count > Keep; i--)
            {
                var k = _order.Dequeue();
                if (_lambdas.TryGetValue(k, out var h) && Table.Peek(h.Owner._id) == h.Owner) _order.Enqueue(k);
                else _lambdas.Remove(k);
            }
            return key;
        }

        static void Connect(Node source, string signal, Node target, string method, bool once)
        {
            using var b = Buf.Rent();
            b.Raw(source._id);
            b.Str(signal);
            b.Raw(target._id);
            b.Str(method);
            b.Raw(once);
            b.Raw(0);
            Native.Call(EngineOp.Connect, b, source);
        }
        internal static void ConnectWait(Node source, string signal, Node owner, string key) => Connect(source, signal, owner, key, true);

        internal static void Remove(Node source, string signal, Callable c)
        {
            if (c.D == null) { Disconnect(source, signal, c.Target!, c.Method!); return; }
            foreach (var d in c.D.GetInvocationList())
            {
                if (Name(d) is { } n) { Disconnect(source, signal, n.Item1, n.Item2); continue; }
                foreach (var (k, h) in _lambdas)
                    if (h.D == d && h.Source == source._id && h.Signal == signal) { Disconnect(source, signal, h.Owner, k); break; }
            }
        }
        static void Disconnect(Node source, string signal, Node target, string method)
        {
            using var b = Buf.Rent();
            b.Raw(source._id);
            b.Str(signal);
            b.Raw(target._id);
            b.Str(method);
            Native.Call(EngineOp.Disconnect, b, source);
        }

        /// <summary>A call to a key: a lambda, or an `await` that a signal ends.</summary>
        internal static Variant Handle(Node node, string key, Variant[] args)
        {
            if (key.StartsWith("@await", StringComparison.Ordinal)) { Waits.Signalled(key, args); return default; }
            if (_lambdas.TryGetValue(key, out var h)) return h.Invoke(h.D, args);
            throw new InvalidOperationException("this handler was a lambda, and lambdas are lost when code is reloaded or a saved game is loaded. Connect a named method instead");
        }
    }

    /// <summary>Names for things without one. They depend only on the tick and the order, so replays agree.</summary>
    internal static class Keys
    {
        internal static ulong Tick;
        internal static int Count;
        internal static string Next(string kind)
        {
            var t = SceneTree.Read().Tick;
            if (t != Tick) (Tick, Count) = (t, 0);
            return $"{kind}:{t}:{Count++}";
        }
    }
}
