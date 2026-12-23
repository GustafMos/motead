using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.CompilerServices;
using System.Threading;
using Mote.Interop;

namespace Mote
{
    /// <summary>Something to <c>await</c>: a signal, a time, the next tick. Continues at a fixed point of the tick, on the game thread.</summary>
    public sealed class Wait : ICriticalNotifyCompletion
    {
        internal enum Kind : byte { Signal, Time, Tick, Call }
        internal readonly string Key;
        internal readonly Node Owner;
        internal readonly Kind What;
        internal readonly string Place;
        internal readonly double Due;
        /// <summary>Method that <see cref="Node.After"/> calls.</summary>
        internal string Method = "";
        internal Action? Continue;
        Variant[] _result = Array.Empty<Variant>();

        internal Wait(string key, Node owner, Kind what, double due, string place) => (Key, Owner, What, Due, Place) = (key, owner, what, due, place);
        public Wait GetAwaiter() => this;
        public bool IsCompleted => false;
        /// <summary>Arguments of the signal; empty for times.</summary>
        public Variant[] GetResult() => _result;
        public void OnCompleted(Action continuation) => Continue = continuation;
        public void UnsafeOnCompleted(Action continuation) => Continue = continuation;

        internal void Resume(Variant[]? args = null)
        {
            if (args != null) _result = args;
            var outer = Scripts.Current;
            Scripts.Current = Owner;
            try
            {
                if (What != Kind.Call) Continue?.Invoke();
                else if (Method[0] == '@') Signals.Handle(Owner, Method, Array.Empty<Variant>());
                else Owner.Call(Method);
            }
            catch (Exception e) { Errors.Report(e, Owner, Place); }
            finally { Scripts.Current = outer; }
        }
    }
}

namespace Mote.Interop
{
    /// <summary>
    /// Pending waits. The rest of an async method cannot be written down, so a snapshot only names it.
    /// When a snapshot is loaded, waits that have not continued since are kept; the others are lost
    /// and reported. <see cref="Node.After"/> is stored completely.
    /// </summary>
    internal static class Waits
    {
        static List<Wait> _all = new();
        static readonly List<string> _lost = new();

        internal static void Clear() { _all.Clear(); _lost.Clear(); }
        internal static IEnumerable<Node?> Owners() => _all.Select(w => w.Owner);
        internal static List<Variant> Describe() => _all.Where(w => w.What != Wait.Kind.Call && Alive(w)).Select(w => (Variant)w.Place).ToList();
        static bool Alive(Wait w) => ReferenceEquals(Table.Peek(w.Owner._id), w.Owner);

        static Wait Add(Node owner, Wait.Kind kind, double due, string place)
        {
            var w = new Wait(Keys.Next("@await"), owner, kind, due, place);
            _all.Add(w);
            return w;
        }
        static string Place(Node n, string member, string file, int line) => $"{n.GetType().Name}.{member} ({file[(file.LastIndexOfAny(['/', '\\']) + 1)..]}:{line})";

        internal static Wait Signal(Node owner, Node source, string signal, string member, string file, int line)
        {
            var w = Add(owner, Wait.Kind.Signal, 0, Place(owner, member, file, line));
            // Plain nodes have no script object in the engine's eyes, so the script that waits is the target.
            Signals.ConnectWait(source, signal, owner, w.Key);
            return w;
        }
        internal static Wait Seconds(Node owner, double s, string member, string file, int line) =>
            Add(owner, Wait.Kind.Time, SceneTree.Read().Time + s, Place(owner, member, file, line));
        internal static Wait Ticks(Node owner, int n, string member, string file, int line) =>
            Add(owner, Wait.Kind.Tick, SceneTree.Read().Tick + (ulong)n, Place(owner, member, file, line));
        internal static void After(Node owner, double s, Action method)
        {
            var name = Signals.Name(method) is { } n && n.Item1 == owner ? n.Item2 : Signals.Register(method, static (d, _) => { ((Action)d)(); return default; }, owner, owner, "");
            Add(owner, Wait.Kind.Call, SceneTree.Read().Time + s, $"{owner.GetType().Name}.After").Method = name;
        }

        internal static void Signalled(string key, Variant[] args)
        {
            var i = _all.FindIndex(w => w.Key == key);
            if (i < 0) return;
            var w = _all[i];
            _all.RemoveAt(i);
            w.Resume(args);
        }

        /// <summary>Continue what is due, in the order in which it was started.</summary>
        internal static void Advance()
        {
            if (_all.Count > 0 && SceneTree.Read() is { Paused: false } t) Advance(t);
        }
        // Apart, so that ticks without waits allocate no closure.
        static void Advance(SceneTree.State t)
        {
            _all.RemoveAll(w => !Alive(w));
            // The tolerance keeps 0.5 s at exactly 30 ticks.
            var due = _all.Where(w => w.What == Wait.Kind.Tick ? t.Tick >= w.Due : w.What != Wait.Kind.Signal && t.Time >= w.Due - 1e-9).ToList();
            foreach (var w in due)
                if (_all.Remove(w) && Alive(w)) w.Resume();
        }

        // ------------------------------------------------------------ snapshots

        internal static void Save(State.Saver s)
        {
            var list = _all.Where(Alive).ToList();
            s.B.Raw(Keys.Tick);
            s.B.Raw(Keys.Count);
            s.B.Raw(list.Count);
            foreach (var w in list)
            {
                s.B.Str(w.Key);
                s.B.Raw(w.Owner._id);
                s.B.Raw((byte)w.What);
                s.B.Raw(w.Due);
                s.B.Str(w.Place);
                s.B.Str(w.Method);
            }
        }
        internal static void Skip(Buf b) => Read(b, (_, _, _, _, _, _) => { });
        static void Read(Buf b, Action<string, ulong, Wait.Kind, double, string, string> f)
        {
            Keys.Tick = b.Get<ulong>();
            Keys.Count = b.Get<int>();
            for (var n = b.Get<int>(); n > 0; n--) f(b.GetStr(), b.Get<ulong>(), (Wait.Kind)b.Get<byte>(), b.Get<double>(), b.GetStr(), b.GetStr());
        }
        internal static void Load(State.Loader l)
        {
            var old = _all.ToDictionary(w => w.Key);
            _all = new();
            Read(l.B, (key, owner, kind, due, place, method) =>
            {
                if (Table.Peek(owner) is not { } n) return;
                if (kind == Wait.Kind.Call) _all.Add(new(key, n, kind, due, place) { Method = method });
                else if (old.TryGetValue(key, out var w) && ReferenceEquals(w.Owner, n)) _all.Add(w);
                else _lost.Add(place);
            });
        }
        internal static void ReportLost()
        {
            foreach (var g in _lost.GroupBy(p => p))
                GD.PushWarning($"the restored moment was inside an `await` in {g.Key}, which cannot be restored, so the code after it will not run. Use After(seconds, Method), a Timer, or a state field where rewind matters.");
            _lost.Clear();
        }
    }

    /// <summary>
    /// Runs what .NET itself posts: exceptions of `async void` methods, and continuations of real tasks
    /// such as web requests. Everything runs on the game thread, at the end of the current engine call
    /// or the start of the next.
    /// </summary>
    internal sealed class GameContext : SynchronizationContext
    {
        internal static readonly GameContext Instance = new();
        static readonly ConcurrentQueue<(SendOrPostCallback, object?, Node?)> _queue = new();

        public override void Post(SendOrPostCallback d, object? state) =>
            _queue.Enqueue((d, state, Environment.CurrentManagedThreadId == Buf.Thread ? Scripts.Current : null));
        public override void Send(SendOrPostCallback d, object? state) => d(state);

        internal static void Drain()
        {
            // Not more than were there at the start, so tasks that repeat cannot hold up the tick.
            for (var n = _queue.Count; n > 0 && _queue.TryDequeue(out var x); n--)
            {
                var outer = Scripts.Current;
                Scripts.Current = x.Item3;
                try { x.Item1(x.Item2); }
                catch (Exception e) { Errors.Report(e, x.Item3, "async method"); }
                finally { Scripts.Current = outer; }
            }
        }
    }
}
