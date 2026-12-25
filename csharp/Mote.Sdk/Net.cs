namespace Mote;

public static partial class Net
{
    /// <summary>
    /// Seat of the player whose order runs now, or -1 outside of orders. The connection sets it, so a player
    /// cannot pretend to be another.
    /// </summary>
    public static int By { get; internal set; } = -1;

    /// <summary>For generated code: whether an order goes out to all computers, or runs right here.</summary>
    public static bool Sends() => By < 0 && On();
    /// <summary>For generated code.</summary>
    public static int Begin()
    {
        var by = By;
        if (by < 0) By = Seat();
        return by;
    }
    /// <summary>For generated code.</summary>
    public static void End(int by) => By = by;
}
