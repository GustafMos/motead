using System;

namespace Mote
{
    /// <summary>
    /// Show a field or property to scenes and tools: <c>[Export] public float Speed = 300;</c> is set in a
    /// scene file with <c>speed = 250</c>.
    /// </summary>
    [AttributeUsage(AttributeTargets.Field | AttributeTargets.Property)]
    public sealed class ExportAttribute : Attribute
    {
        public ExportAttribute() { }
        /// <summary>Godot's form: <c>[Export(PropertyHint.Range, "0,100")]</c>. Only Range is checked.</summary>
        public ExportAttribute(PropertyHint hint, string hintString = "") { }
        /// <summary>Smallest accepted number.</summary>
        public double Min { get; set; } = double.NegativeInfinity;
        /// <summary>Largest accepted number.</summary>
        public double Max { get; set; } = double.PositiveInfinity;
    }

    public enum PropertyHint { None, Range, File, Enum, MultilineText }

    /// <summary>
    /// Declare a signal: <c>[Signal] public delegate void DiedEventHandler(int score);</c> gives the event
    /// <c>Died</c>, <c>EmitSignalDied(score)</c> and <c>SignalName.Died</c>. In scene files it is <c>died</c>.
    /// </summary>
    [AttributeUsage(AttributeTargets.Delegate)]
    public sealed class SignalAttribute : Attribute { }

    /// <summary>
    /// Leave a field out of snapshots. Rewind and saved games then do not restore it, so use it only for
    /// caches that the script can work out again.
    /// </summary>
    [AttributeUsage(AttributeTargets.Field | AttributeTargets.Property | AttributeTargets.Event)]
    public sealed class NotSavedAttribute : Attribute { }

    /// <summary>
    /// Belongs to the computer it is on, not to the game that players share: what is selected, where the
    /// camera looks, which panel is open. Such a field may differ between players. A method with it may
    /// use such fields and must not change the shared game; it gives orders instead. See MULTIPLAYER.md.
    /// </summary>
    [AttributeUsage(AttributeTargets.Field | AttributeTargets.Property | AttributeTargets.Method | AttributeTargets.Class | AttributeTargets.Struct)]
    public sealed class LocalAttribute : Attribute { }

    /// <summary>
    /// Means something else for each player, by <c>Net.By</c> or the seat of this computer: whoever is chosen,
    /// for example. Orders and [Local] methods may use it; what runs by itself has no player to go by.
    /// </summary>
    [AttributeUsage(AttributeTargets.Property | AttributeTargets.Method)]
    public sealed class PerPlayerAttribute : Attribute { }

    /// <summary>
    /// What a player may want from the shared game: <c>[Order] void Build(string what, Vector3 at)</c> also gives
    /// <c>SendBuild(what, at)</c>, which runs <c>Build</c> on every computer in the same beat, with the
    /// player's seat in <c>Net.By</c>. Alone it runs at once. See MULTIPLAYER.md.
    /// </summary>
    [AttributeUsage(AttributeTargets.Method)]
    public sealed class OrderAttribute : Attribute { }

    /// <summary>Accepted for Godot code; has no effect.</summary>
    [AttributeUsage(AttributeTargets.Class)]
    public sealed class GlobalClassAttribute : Attribute { }
    /// <summary>Accepted for Godot code; has no effect.</summary>
    [AttributeUsage(AttributeTargets.Class)]
    public sealed class ToolAttribute : Attribute { }
}

namespace Godot
{
    /// <summary>Exists so that <c>using Godot;</c> compiles in scripts brought over from Godot.</summary>
    public static class MovedToMote { }
}
