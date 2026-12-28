namespace Mote;

public static partial class Audio
{
    /// <summary>
    /// Name of the microphone for the voice chat, one of <see cref="GetMicrophones"/>. Empty is the one that the system uses,
    /// which also steps in while the chosen one is unplugged.
    /// </summary>
    public static string Microphone { get => GetMicrophone(); set => SetMicrophone(value); }
}
