// Compiled into the game for browsers. mote-script.js copies payloads between the memories of the
// engine and .NET; addresses are plain numbers.
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.JavaScript;

namespace Mote.Generated;

public static unsafe partial class BrowserExports
{
    [JSImport("engineCall", "mote")]
    private static partial int EngineCall(int op, int input, int len, int output, int cap);
    static int Engine(int op, byte* input, int len, byte* output, int cap) => EngineCall(op, (int)input, len, (int)output, cap);

    [JSExport]
    internal static void Start()
    {
        GameScripts.Register();
        Mote.Interop.Host.Start(&Engine);
    }
    [JSExport]
    internal static int Dispatch(int op, int input, int len, int output, int cap) => Mote.Interop.Host.Dispatch(op, input, len, output, cap);
    [JSExport]
    internal static int Alloc(int size) => (int)NativeMemory.Alloc((nuint)size);
    [JSExport]
    internal static void Free(int p) => NativeMemory.Free((void*)p);

    // .NET for browsers starts at Main; the page then calls Start.
    static void Main() { }
}
