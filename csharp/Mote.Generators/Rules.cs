using Microsoft.CodeAnalysis;

namespace Mote.Generators;

/// <summary>Every diagnostic, with the way out in its text. Listed for people in docs/SCRIPTING.md.</summary>
internal static class Rules
{
    static DiagnosticDescriptor Rule(string id, DiagnosticSeverity severity, string text) =>
        new(id, "Mote", text, "Mote", severity, true, helpLinkUri: "docs/SCRIPTING.md");
    const DiagnosticSeverity Error = DiagnosticSeverity.Error, Warning = DiagnosticSeverity.Warning;

    internal static readonly DiagnosticDescriptor
        NotPartial = Rule("MOTE001", Error, "Script class {0} must be partial: write `public partial class {0}`, because the engine adds code to it"),
        SameName = Rule("MOTE002", Error, "Two script classes are named {0}; scenes find classes by name alone, so rename one"),
        Generic = Rule("MOTE003", Error, "Script class {0} cannot be generic; put the shared code in a generic helper object or an abstract base class without type parameters"),
        Constructor = Rule("MOTE004", Error, "Script class {0} needs a constructor without parameters; pass values through properties before AddChild"),
        Export = Rule("MOTE005", Error, "{0} cannot be exported: {1}"),
        SignalName = Rule("MOTE006", Error, "The signal delegate {0} must be named {0}EventHandler; the event is then called {0}"),
        SignalType = Rule("MOTE007", Error, "Signal {0}: the engine cannot pass a {1}; use numbers, text, enums, vectors, colors, nodes, Variant, or lists of them"),
        NotSaved = Rule("MOTE010", Warning, "{0} has type {1}, which snapshots cannot hold, so rewind and saved games would lose it. {2}"),
        Hidden = Rule("MOTE011", Warning, "{0} cannot be saved because generated code cannot reach {1}; make {2} partial, or mark the field [NotSaved]"),
        Event = Rule("MOTE012", Warning, "Subscribers of the C# event {0} are lost by rewind and saved games; declare it as a signal: `[Signal] public delegate void {0}EventHandler(...)`"),
        Random = Rule("MOTE101", Warning, "{0} gives other values in every run, which breaks replays; use GD.Randf(), GD.RandRange(a, b) or GD.Pick(list)"),
        Clock = Rule("MOTE102", Warning, "{0} reads the real clock, which breaks replays; add up `delta`, use Time.GetTicks(), or a Timer"),
        Threads = Rule("MOTE103", Warning, "{0} runs code beside the game, in an order that no replay can repeat, and does not work in browsers; spread the work over ticks with `await NextTick()`"),
        Delay = Rule("MOTE104", Warning, "{0} waits in real time; use `await Seconds(x)`, which follows game time and pause"),
        Hash = Rule("MOTE105", Warning, "{0} gives other values in every run; combine the numbers yourself, as in `a * 31 + b`"),
        Maths = Rule("MOTE106", Warning, "{0} differs in the last digits between systems, which breaks replays from another computer; use Mathf.{1}"),
        Console = Rule("MOTE107", Warning, "{0} is not shown in the game log; use GD.Print"),
        Files = Rule("MOTE108", Warning, "{0} does not work in browsers and on consoles; read project files with GD.LoadText or GD.LoadJson"),
        Lambda = Rule("MOTE110", Warning, "This handler of {0} has no name that a snapshot can store, so saved games and hot reload lose the connection; use a method of a script: `{0} += On{0}`"),
        Order = Rule("MOTE120", Error, "{0} cannot be an order: {1}"),
        ReadsLocal = Rule("MOTE121", Warning, "{0} differs between the computers of a shared game, but {1} runs on all of them, so their games would part. Send the value with an order, or mark the method [Local] if it only shows something."),
        WritesShared = Rule("MOTE122", Warning, "{0} belongs to the game that all players share, but {1} runs on one computer only, so their games would part. Change it in a method marked [Order] and call that with Send, or mark {0} [Local]."),
        SendsShared = Rule("MOTE123", Warning, "{0} would be sent once by every computer, because {1} runs on all of them; call the method itself"),
        ReadsPlayer = Rule("MOTE124", Warning, "{0} means something else for each player, but {1} runs by itself, with no player to go by. Go through all players, or do it in an order.");
}
