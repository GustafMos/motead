// Compiled into the game for NativeAOT: the two symbols that the engine looks up.
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Mote.Generated;

internal static class NativeExports
{
    [UnmanagedCallersOnly(EntryPoint = "mote_script_start", CallConvs = [typeof(CallConvCdecl)])]
    static int Start(nint engineCall)
    {
        try
        {
            GameScripts.Register();
            Mote.Interop.Host.Start(engineCall);
            return 0;
        }
        catch (System.Exception) { return -1; }
    }

    [UnmanagedCallersOnly(EntryPoint = "mote_script_dispatch", CallConvs = [typeof(CallConvCdecl)])]
    static int Dispatch(int op, nint input, int len, nint output, int cap) => Mote.Interop.Host.Dispatch(op, input, len, output, cap);
}
