using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Text;
using System.Threading;
using Mote.State;

namespace Mote.Interop;

/// <summary>Entry points for the engine. Protocol: mote-script/src/ops.rs.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static unsafe class Host
{
    static byte[]? _waiting;
    static int _depth;

    /// <summary>Desktop and consoles: the engine gives the address of its function.</summary>
    public static void Start(nint engineCall) => Native.Direct = (delegate* unmanaged[Cdecl]<int, byte*, int, byte*, int, int>)engineCall;
    /// <summary>Browsers: calls go through a C# method that calls JavaScript.</summary>
    public static void Start(delegate*<int, byte*, int, byte*, int, int> engineCall) => Native.Managed = engineCall;

    /// <summary>The one function that the engine calls. Never throws.</summary>
    public static int Dispatch(int op, nint input, int len, nint output, int cap)
    {
        try
        {
            if (op == ScriptOp.Take)
            {
                var w = _waiting ?? Array.Empty<byte>();
                if (w.Length > cap) return -w.Length - 2;
                w.CopyTo(new Span<byte>((void*)output, cap));
                _waiting = null;
                return w.Length;
            }
            if (op == ScriptOp.Init) Buf.Thread = Environment.CurrentManagedThreadId;
            if (SynchronizationContext.Current != GameContext.Instance) SynchronizationContext.SetSynchronizationContext(GameContext.Instance);
            using Buf i = Buf.Rent(), o = Buf.Rent();
            i.Bytes(new ReadOnlySpan<byte>((void*)input, len));
            _depth++;
            try { Handle(op, i, o); }
            finally
            {
                if (--_depth == 0 && op is ScriptOp.Callback or ScriptOp.Call or ScriptOp.Input or ScriptOp.Order) GameContext.Drain();
            }
            if (o.Len <= cap)
            {
                o.Span.CopyTo(new Span<byte>((void*)output, cap));
                return o.Len;
            }
            _waiting = o.Span.ToArray();
            return -o.Len - 2;
        }
        catch (Exception e)
        {
            string text;
            try { text = e is ScriptError or EngineException or InvalidOperationException or FormatException or ArgumentException ? e.Message : Errors.Describe(e, "Mote.Sdk"); }
            catch (Exception) { text = e.Message; }
            _waiting = Encoding.UTF8.GetBytes(text);
            return -1;
        }
    }

    static void Handle(int op, Buf i, Buf o)
    {
        switch (op)
        {
            case ScriptOp.Init:
                var (abi, hash) = (i.Get<uint>(), i.Get<ulong>());
                if (abi != Abi.Version || hash != Abi.RegistryHash)
                    throw new InvalidOperationException("the C# classes do not fit this engine. In an engine checkout run `cargo run -p mote-script --example generate_csharp`, then build the scripts again.");
                Table.Slots = new Node?[256];
                Signals.Clear();
                Waits.Clear();
                Scripts.Current = null;
                break;
            case ScriptOp.Classes: o.Value(Scripts.Describe()); break;
            case ScriptOp.Attach: Scripts.Attach(i.Get<ulong>(), i.Get<ushort>(), i.GetStr()); break;
            case ScriptOp.Detach: Table.Forget(i.Get<ulong>()); break;
            case ScriptOp.Callback: { var cb = i.Get<byte>(); Scripts.Run(cb, i.Get<double>(), null, i); break; }
            case ScriptOp.Input: Scripts.Run(7, 0, InputEvent.Read(i.GetValue()), i); break;
            case ScriptOp.Call: { var id = i.Get<ulong>(); var m = i.GetStr(); o.Value(Scripts.Call(id, m, i.GetValues())); break; }
            case ScriptOp.Get: { var id = i.Get<ulong>(); o.Value(Scripts.Get(id, i.GetStr())); break; }
            case ScriptOp.Set: { var id = i.Get<ulong>(); var f = i.GetStr(); Scripts.Set(id, f, i.GetValue()); break; }
            case ScriptOp.State: o.Value(Scripts.State(i.Get<ulong>())); break;
            case ScriptOp.Field: { var id = i.Get<ulong>(); o.Value(Scripts.Field(id, i.GetStr())); break; }
            case ScriptOp.Save: Saver.Save(o, i.Get<bool>()); break;
            case ScriptOp.Load: LoadState(i, false); break;
            case ScriptOp.LoadShared: LoadState(i, true); break;
            case ScriptOp.Shared: Saver.Shared(i, o); break;
            case ScriptOp.Order: { var id = i.Get<ulong>(); var by = i.Get<byte>(); var m = i.GetStr(); Scripts.Order(id, by, m, i.GetValues()); break; }
            case ScriptOp.Waiting: o.Value(Waits.Describe()); break;
            default: throw new InvalidOperationException($"unknown operation {op}");
        }
    }
    static void LoadState(Buf i, bool foreign)
    {
        i.Take(1);
        // Offsets in the data count from its own start.
        using var b = Buf.Rent();
        b.Bytes(i.Span[i.Pos..]);
        Loader.Load(b, foreign);
    }
}
