using System;
using System.IO;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Runtime.Loader;
using System.Text;

namespace Mote.Host;

/// <summary>
/// Loads game assemblies for mote-script's `CoreClr`. Each load gets its own collectible context with
/// its own copy of Mote.Sdk, so dropping the context drops all code and state of that version. This
/// assembly itself knows nothing about the SDK. In a release (`Mote.Release` in the runtime's settings)
/// nothing is ever replaced, so files are mapped as they are and the machine code inside them is used. The
/// same goes for scripts that a developer's release was delivered with (a file `delivered` beside them);
/// they stay in memory when others take their place.
/// </summary>
public static unsafe class Loader
{
    delegate int DispatchFn(int op, nint input, int len, nint output, int cap);

    sealed class Game(string path, bool stays) : AssemblyLoadContext(Path.GetFileName(path), isCollectible: !stays)
    {
        readonly AssemblyDependencyResolver _resolver = new(path);
        internal DispatchFn? Dispatch;

        /// <summary>Read into memory, so that a build can replace the files while they are in use.</summary>
        internal Assembly LoadFile(string file)
        {
            if (stays) return LoadFromAssemblyPath(file);
            using var dll = new MemoryStream(File.ReadAllBytes(file));
            var pdb = Path.ChangeExtension(file, ".pdb");
            using var symbols = File.Exists(pdb) ? new MemoryStream(File.ReadAllBytes(pdb)) : null;
            return LoadFromStream(dll, symbols);
        }
        internal void Drop()
        {
            if (!stays) Unload();
        }
        protected override Assembly? Load(AssemblyName name) => _resolver.ResolveAssemblyToPath(name) is { } p ? LoadFile(p) : null;
        protected override nint LoadUnmanagedDll(string name) => _resolver.ResolveUnmanagedDllToPath(name) is { } p ? LoadUnmanagedDllFromPath(p) : 0;
    }

    static readonly bool Release = AppContext.TryGetSwitch("Mote.Release", out var on) && on;
    static readonly object _lock = new();
    static Game?[] _games = new Game?[4];

    /// <summary>Returns a handle, or -1 - length of the error text in <paramref name="error"/>.</summary>
    [UnmanagedCallersOnly]
    public static int Load(byte* path, int len, nint engineCall, byte* error, int cap)
    {
        Game? g = null;
        try
        {
            var file = Encoding.UTF8.GetString(path, len);
            g = new Game(file, Release || File.Exists(Path.Combine(Path.GetDirectoryName(file)!, "delivered")));
            var game = g.LoadFile(file);
            var register = game.GetType("Mote.Generated.GameScripts")?.GetMethod("Register") ?? throw new InvalidOperationException("this is not a Mote game; its project does not import Game.targets");
            register.Invoke(null, null);
            var host = g.LoadFromAssemblyName(new AssemblyName("Mote.Sdk")).GetType("Mote.Interop.Host", true)!;
            host.GetMethod("Start", [typeof(nint)])!.Invoke(null, [engineCall]);
            g.Dispatch = host.GetMethod("Dispatch")!.CreateDelegate<DispatchFn>();
            lock (_lock)
            {
                var i = Array.IndexOf(_games, null);
                if (i < 0) { i = _games.Length; Array.Resize(ref _games, i * 2); }
                _games[i] = g;
                return i;
            }
        }
        catch (Exception e)
        {
            while (e is TargetInvocationException or TypeInitializationException && e.InnerException != null) e = e.InnerException;
            g?.Drop();
            var text = Encoding.UTF8.GetBytes($"{e.GetType().Name}: {e.Message}");
            var n = Math.Min(text.Length, cap);
            Marshal.Copy(text, 0, (nint)error, n);
            return -1 - n;
        }
    }

    [UnmanagedCallersOnly]
    public static int Dispatch(int handle, int op, byte* input, int len, byte* output, int cap) =>
        _games[handle]!.Dispatch!(op, (nint)input, len, (nint)output, cap);

    [UnmanagedCallersOnly]
    public static void Unload(int handle)
    {
        lock (_lock)
        {
            // The delegate would keep the whole context alive.
            var g = _games[handle];
            _games[handle] = null;
            if (g == null) return;
            g.Dispatch = null;
            g.Drop();
        }
    }
}
