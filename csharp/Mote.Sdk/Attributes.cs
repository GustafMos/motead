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
