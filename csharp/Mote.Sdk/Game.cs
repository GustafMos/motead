using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using Mote.Interop;

namespace Mote;

/// <summary>The running game. Get it with <c>GetTree()</c>.</summary>
public sealed class SceneTree
{
    internal static readonly SceneTree Instance = new();
    SceneTree() { }

    /// <summary>Signals usable in <c>ToSignal(GetTree(), ...)</c>.</summary>
    public static class SignalName
    {
        public const string ProcessFrame = "process_frame", PhysicsFrame = "physics_frame";
    }

    internal readonly record struct State(ulong Tick, double Time, double TimeScale, uint TickRate, bool Paused, ulong Root, ulong Scene, Vector2I Window);
    internal static State Read()
    {
        using var b = Buf.Rent();
        Native.Call(EngineOp.World, b);
        return new(b.Get<ulong>(), b.Get<double>(), b.Get<double>(), b.Get<uint>(), b.Get<byte>() != 0, b.Get<ulong>(), b.Get<ulong>(), b.Get<Vector2I>());
    }

    /// <summary>The root node. Children added here in the group <c>persistent</c> outlive scene changes.</summary>
    public Node Root => Table.Get(Read().Root)!;
    /// <summary>Root node of the main scene.</summary>
    public Node CurrentScene => Table.Get(Read().Scene)!;
    /// <summary>Stop physics, timers and callbacks, except in nodes whose ProcessMode says otherwise.</summary>
    public bool Paused
    {
        get => Read().Paused;
        set { using var c = new Call("tree.set_paused"u8, 1); c.Add(value); c.Run(); }
    }
    /// <summary>Replace the main scene at the end of this tick.</summary>
    public void ChangeSceneToFile(string path) { using var c = new Call("tree.change_scene"u8, 1); c.Add(GD.Local(path)); c.Run(); }
    public void ChangeSceneToPacked(PackedScene scene) => ChangeSceneToFile(scene.ResourcePath);
    public void ReloadCurrentScene() { using var c = new Call("tree.reload_scene"u8, 0); c.Run(); }
    public void Quit() { using var c = new Call("tree.quit"u8, 0); c.Run(); }

    /// <summary>Nodes of a group in tree order.</summary>
    public List<Node> GetNodesInGroup(string group) => GetNodesInGroup<Node>(group);
    public List<T> GetNodesInGroup<T>(string group) where T : class
    {
        using var c = new Call("tree.group"u8, 1);
        c.Add(group);
        return c.Run().AsList().Select(v => v.AsNode()).OfType<T>().ToList();
    }
    public Node? GetFirstNodeInGroup(string group) => GetNodesInGroup(group).FirstOrDefault();
    public T? GetFirstNodeInGroup<T>(string group) where T : class => GetNodesInGroup<T>(group).FirstOrDefault();
    public int GetNodeCountInGroup(string group) => GetNodesInGroup(group).Count;
    /// <summary>Call a method on every node of a group.</summary>
    public void CallGroup(string group, string method, params ReadOnlySpan<Variant> args)
    {
        foreach (var n in GetNodesInGroup(group))
            if (Node.IsInstanceValid(n)) n.Call(method, args);
    }
    /// <summary>
    /// A one shot timer that frees itself: <c>await ToSignal(GetTree().CreateTimer(1), "timeout")</c> or
    /// <c>GetTree().CreateTimer(1).Timeout += OnTimeout</c>. It is a real node under the root.
    /// </summary>
    public Timer CreateTimer(double seconds, bool processAlways = false)
    {
        var t = new Timer { Name = "SceneTreeTimer", WaitTime = Math.Max(seconds, 0), OneShot = true, Autostart = true };
        if (processAlways) t.ProcessMode = Node.ProcessModeEnum.Always;
        t.AddToGroup("persistent");
        Root.AddChild(t);
        t.Connect(Timer.SignalName.Timeout, new Callable(t, "queue_free"));
        return t;
    }
}

/// <summary>The window as the game sees it.</summary>
public sealed class Viewport
{
    internal static readonly Viewport Instance = new();
    Viewport() { }
    public Vector2 GetMousePosition() => Input.MousePosition;
    public Rect2 GetVisibleRect() => new(default, SceneTree.Read().Window);
}

public static class Engine
{
    /// <summary>Slow motion below 1, fast forward above.</summary>
    public static double TimeScale
    {
        get => SceneTree.Read().TimeScale;
        set { using var c = new Call("tree.set_time_scale"u8, 1); c.Add(value); c.Run(); }
    }
    static int _detail = -1;
    /// <summary>How much of the 3D picture is drawn: 0 everything, 4 the least. -1, the default: as the computer allows.</summary>
    public static int Detail
    {
        get => _detail;
        set { using var c = new Call("tree.set_detail"u8, 1); c.Add(value); c.Run(); _detail = value; }
    }
    /// <summary>From a window to the full screen or back, as F11 does. The next start remembers it.</summary>
    public static void SwitchFullscreen() { using var c = new Call("tree.switch_fullscreen"u8, 0); c.Run(); }
    /// <summary>The player is about to wait, for a new world or a long way: if pictures then stop coming, the loading screen covers it.</summary>
    public static void ExpectLoad() { using var c = new Call("tree.expect_load"u8, 0); c.Run(); }
    public static int PhysicsTicksPerSecond => (int)SceneTree.Read().TickRate;
    /// <summary>Ticks since the game started.</summary>
    public static ulong GetPhysicsFrames() => SceneTree.Read().Tick;
    public static ulong GetProcessFrames() => SceneTree.Read().Tick;
    public static bool IsEditorHint() => false;
}

/// <summary>Game time. It stops while paused and is the same in every replay.</summary>
public static class Time
{
    public static double GetTicks() => SceneTree.Read().Time;
    public static ulong GetTicksMsec() => (ulong)(GetTicks() * 1000);
    public static ulong GetTicksUsec() => (ulong)(GetTicks() * 1e6);
}

/// <summary>Position and size.</summary>
public struct Rect2
{
    public Vector2 Position, Size;
    public Rect2(Vector2 position, Vector2 size) { Position = position; Size = size; }
    public Rect2(float x, float y, float width, float height) { Position = new(x, y); Size = new(width, height); }
    public Vector2 End { readonly get => Position + Size; set => Size = value - Position; }
    public readonly Vector2 GetCenter() => Position + Size / 2;
    public readonly bool HasPoint(Vector2 p) => p.X >= Position.X && p.Y >= Position.Y && p.X < End.X && p.Y < End.Y;
    public readonly bool Intersects(Rect2 b) => Position.X < b.End.X && b.Position.X < End.X && Position.Y < b.End.Y && b.Position.Y < End.Y;
    public readonly Rect2 Grow(float by) => new(Position - Vector2.One * by, Size + Vector2.One * (2 * by));
    public override readonly string ToString() => $"[P: {Position}, S: {Size}]";
}

/// <summary>A scene file that can be created many times.</summary>
public sealed class PackedScene
{
    public string ResourcePath { get; }
    public PackedScene(string path) => ResourcePath = GD.Local(path);
    /// <summary>
    /// Create the scene outside the tree. Set exports and properties, then call AddChild:
    /// _Ready runs then.
    /// </summary>
    public Node Instantiate()
    {
        using var b = Buf.Rent();
        b.Str(ResourcePath);
        Native.Call(EngineOp.Instantiate, b);
        return Table.Get(b.Get<ulong>())!;
    }
    public T Instantiate<T>() where T : class
    {
        var n = Instantiate();
        if (n is T t) return t;
        n.Free();
        throw new InvalidCastException($"the root of {ResourcePath} is a {n.GetType().Name}, not a {typeof(T).Name}");
    }
    public override bool Equals(object? o) => o is PackedScene p && p.ResourcePath == ResourcePath;
    public override int GetHashCode() => ResourcePath.Length;
    public override string ToString() => ResourcePath;
}

/// <summary>Printing, random numbers, files.</summary>
public static class GD
{
    internal static string Local(string path) => path.StartsWith("res://", StringComparison.Ordinal) ? path[6..] : path;

    static void Log(byte level, string text)
    {
        if (Native.Quiet) return;
        using var b = Buf.Rent();
        b.Raw(level);
        b.Raw(Scripts.Current?._id ?? 0);
        b.Str(text);
        Native.Call(EngineOp.Log, b);
    }
    static string Join(ReadOnlySpan<object?> what)
    {
        var o = new System.Text.StringBuilder();
        foreach (var x in what) o.Append(x switch { null => "null", IFormattable f => f.ToString(null, System.Globalization.CultureInfo.InvariantCulture), _ => x.ToString() });
        return o.ToString();
    }
    /// <summary>Write to the game log, which names the node that is running.</summary>
    public static void Print(params ReadOnlySpan<object?> what) => Log(1, Join(what));
    public static void PrintDebug(params ReadOnlySpan<object?> what) => Log(0, Join(what));
    public static void PushWarning(params ReadOnlySpan<object?> what) => Log(2, Join(what));
    public static void PushError(params ReadOnlySpan<object?> what) => Log(3, Join(what));
    public static void PrintErr(params ReadOnlySpan<object?> what) => Log(3, Join(what));

    // Random numbers come from the engine's one saved generator, so replays and rewind repeat them.
    static double Random(double min, double max)
    {
        if (Native.Quiet) return min;
        using var c = new Call("random.float"u8, 2);
        c.Add(min); c.Add(max);
        return c.Run().AsDouble();
    }
    /// <summary>Random number from 0 up to 1.</summary>
    public static float Randf() => Math.Min((float)Random(0, 1), 0.99999994f);
    public static double RandRange(double from, double to) => Random(from, to);
    /// <summary>Random whole number, both ends included.</summary>
    public static int RandRange(int from, int to)
    {
        if (Native.Quiet) return from;
        using var c = new Call("random.int"u8, 2);
        c.Add(from); c.Add(to);
        return c.Int();
    }
    public static uint Randi() => (uint)(Random(0, 1) * 4294967296.0);
    /// <summary>Random number around <paramref name="mean"/> with a normal distribution.</summary>
    public static float Randfn(float mean = 0, float deviation = 1) =>
        mean + deviation * Mathf.Sqrt(-2 * Mathf.Log(1 - Randf())) * Mathf.Cos(Mathf.Tau * Randf());
    /// <summary>True with this probability, 0..1.</summary>
    public static bool Chance(double probability) => Random(0, 1) < probability;
    public static T Pick<T>(IReadOnlyList<T> items) => items.Count > 0 ? items[RandRange(0, items.Count - 1)] : throw new ArgumentException("the list is empty");
    public static void Shuffle<T>(IList<T> items)
    {
        for (var i = items.Count - 1; i > 0; i--) { var j = RandRange(0, i); (items[i], items[j]) = (items[j], items[i]); }
    }
    /// <summary>Restart the random sequence.</summary>
    public static void Seed(ulong seed) { using var c = new Call("random.seed"u8, 1); c.Add((Variant)(long)seed); c.Run(); }

    /// <summary>
    /// <c>Load&lt;PackedScene&gt;("enemies/slime.scene")</c>. For images, sounds and models assign the path to the
    /// property: <c>sprite.Texture = "art/hero.png"</c>. For text and JSON see <see cref="LoadText"/> and <see cref="LoadJson"/>.
    /// </summary>
    public static T Load<T>(string path) where T : class
    {
        if (typeof(T) == typeof(PackedScene)) return (T)(object)new PackedScene(path);
        if (typeof(T) == typeof(string)) return (T)(object)LoadText(path);
        throw new NotSupportedException($"Load<{typeof(T).Name}>: only PackedScene and string can be loaded. Assign other files to a property by path, as in `sprite.Texture = \"{Local(path)}\"`.");
    }
    public static byte[] LoadBytes(string path)
    {
        using var b = Buf.Rent();
        b.Str(Local(path));
        Native.Call(EngineOp.Asset, b);
        return b.Span[b.Pos..].ToArray();
    }
    public static string LoadText(string path) => System.Text.Encoding.UTF8.GetString(LoadBytes(path));
    /// <summary>Read a JSON file of the project; comments are allowed.</summary>
    public static Variant LoadJson(string path)
    {
        try { return ParseJson(LoadText(path)); }
        catch (JsonException e) { throw new EngineException($"{Local(path)}: line {e.LineNumber + 1}: {e.Message}"); }
    }
    public static Variant ParseJson(string json)
    {
        using var d = JsonDocument.Parse(json, new() { CommentHandling = JsonCommentHandling.Skip, AllowTrailingCommas = true });
        return Convert(d.RootElement);
        static Variant Convert(JsonElement e) => e.ValueKind switch
        {
            JsonValueKind.True => true,
            JsonValueKind.False => false,
            JsonValueKind.Number => e.TryGetInt64(out var i) ? i : e.GetDouble(),
            JsonValueKind.String => e.GetString(),
            JsonValueKind.Array => e.EnumerateArray().Select(Convert).ToList(),
            JsonValueKind.Object => e.EnumerateObject().ToDictionary(p => p.Name, p => Convert(p.Value)),
            _ => default,
        };
    }
    public static bool IsInstanceValid([System.Diagnostics.CodeAnalysis.NotNullWhen(true)] Node? node) => Node.IsInstanceValid(node);
}
