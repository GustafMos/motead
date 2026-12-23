using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Linq;
using System.Runtime.CompilerServices;
using Mote.Interop;

namespace Mote;

public partial class Node
{
    internal ulong _id;
    /// <summary>Callbacks switched off by SetProcess and friends: a bit per callback number.</summary>
    internal byte _off;

    /// <summary>
    /// A new node outside the tree. Set it up, then give it to <see cref="AddChild"/>. In a script
    /// class the engine calls this; do not use other nodes before <see cref="_Ready"/>.
    /// </summary>
    public Node()
    {
        if (Table.BindId != 0 && (Table.BindType == null || Table.BindType == GetType()))
        {
            _id = Table.BindId;
            Table.BindId = 0;
        }
        else if (!Native.Quiet) Scripts.CreateNode(this);
    }

    // ------------------------------------------------------------ callbacks

    /// <summary>The node was added to the tree; its children are not ready yet.</summary>
    public virtual void _EnterTree() { }
    /// <summary>The node and all its children are ready. Runs once.</summary>
    public virtual void _Ready() { }
    /// <summary>Every tick, before physics moves. Move bodies here.</summary>
    /// <param name="delta">Seconds per tick; constant.</param>
    public virtual void _PhysicsProcess(double delta) { }
    /// <summary>Every tick, after physics. Runs exactly as often as <see cref="_PhysicsProcess"/>.</summary>
    public virtual void _Process(double delta) { }
    /// <summary>Every input event. For held keys and actions ask <see cref="Input"/> instead.</summary>
    public virtual void _Input(InputEvent @event) { }
    /// <summary>The node leaves the tree.</summary>
    public virtual void _ExitTree() { }

    void Switch(int callback, bool on) => _off = (byte)(on ? _off & ~(1 << callback) : _off | 1 << callback);
    /// <summary>Turn <see cref="_PhysicsProcess"/> of this script on or off.</summary>
    public void SetPhysicsProcess(bool on) => Switch(2, on);
    /// <summary>Turn <see cref="_Process"/> of this script on or off.</summary>
    public void SetProcess(bool on) => Switch(3, on);
    /// <summary>Turn <see cref="_Input"/> of this script on or off.</summary>
    public void SetProcessInput(bool on) => Switch(7, on);

    // ------------------------------------------------------------ identity

    /// <summary>Name in the tree. Setting it may add a number to keep it unique among siblings.</summary>
    public string Name
    {
        get => Table.Info(_id).Name;
        set
        {
            using var b = Buf.Rent();
            b.Raw(_id);
            b.Str(value);
            Native.Call(EngineOp.Rename, b, this);
        }
    }
    /// <summary>Handle in the engine. Printed as <c>#slot:generation</c> by the tools.</summary>
    public ulong GetInstanceId() => _id;
    /// <summary>The node exists. Use it before touching a node that was stored earlier.</summary>
    public static bool IsInstanceValid([System.Diagnostics.CodeAnalysis.NotNullWhen(true)] Node? node) => node != null && node._id != 0 && Table.Info(node._id).Alive;
    public bool IsQueuedForDeletion() => Table.Info(_id).Freeing;
    public bool IsInsideTree() => Table.Info(_id).InTree;
    /// <summary>Path from the root, such as <c>/root/Level/Player</c>.</summary>
    public string GetPath()
    {
        using var b = Buf.Rent();
        b.Raw(_id);
        Native.Call(EngineOp.Path, b, this);
        return System.Text.Encoding.UTF8.GetString(b.Span[b.Pos..]);
    }
    public override string ToString() => _id == 0 ? GetType().Name : Table.Info(_id) is { Alive: true } i ? $"{i.Name}:<{GetType().Name}#{(uint)_id}:{_id >> 32}>" : $"<freed {GetType().Name}>";
    public override int GetHashCode() => _id.GetHashCode();
    public override bool Equals(object? o) => ReferenceEquals(this, o);

    // ------------------------------------------------------------ tree

    /// <summary>The running game: scene changes, groups, pause, timers.</summary>
    public SceneTree GetTree() => SceneTree.Instance;
    public Viewport GetViewport() => Viewport.Instance;
    public Node? GetParentOrNull() => Table.Get(Table.Info(_id).Parent);
    public Node GetParent() => GetParentOrNull() ?? throw new InvalidOperationException($"{this} has no parent");
    public T GetParent<T>() where T : class => Cast<T>(GetParent(), "..");
    public T? GetParentOrNull<T>() where T : class => GetParentOrNull() as T;

    ulong Find(string path)
    {
        using var b = Buf.Rent();
        b.Raw(_id);
        b.Str(path);
        Native.Call(EngineOp.Find, b, this);
        return b.Get<ulong>();
    }
    /// <summary>Node at <c>Child/Name</c>, <c>../Sibling</c>, <c>/root/Level</c> or <c>%NameAtAnyDepth</c>; null when missing.</summary>
    public Node? GetNodeOrNull(string path) => Table.Get(Find(path));
    public T? GetNodeOrNull<T>(string path) where T : class => GetNodeOrNull(path) as T;
    /// <summary>Like <see cref="GetNodeOrNull(string)"/>, but a missing node is an error.</summary>
    public Node GetNode(string path) => GetNodeOrNull(path) ?? throw Missing(path);
    public T GetNode<T>(string path) where T : class => Cast<T>(GetNode(path), path);
    public bool HasNode(string path) => Find(path) != 0;

    Exception Missing(string path)
    {
        var names = string.Join(", ", GetChildren().Select(c => c.Name));
        return new InvalidOperationException($"no node `{path}` from {GetPath()}. Its children: {(names == "" ? "none" : names)}");
    }
    T Cast<T>(Node n, string path) where T : class => n as T ?? throw new InvalidCastException(
        $"`{path}` from {GetPath()} is a {n.GetType().Name}, not a {typeof(T).Name}{(typeof(T).IsSubclassOf(typeof(Node)) && Scripts.Find(typeof(T)) != null ? $"; does the node have `script = \"{typeof(T).Name}\"`?" : "")}");

    ulong[] ChildIds()
    {
        using var b = Buf.Rent();
        b.Raw(_id);
        Native.Call(EngineOp.Children, b, this);
        var ids = new ulong[b.Get<int>()];
        for (var i = 0; i < ids.Length; i++) ids[i] = b.Get<ulong>();
        return ids;
    }
    /// <summary>The children now, as a list that later changes do not touch.</summary>
    public List<Node> GetChildren()
    {
        var ids = ChildIds();
        var l = new List<Node>(ids.Length);
        foreach (var id in ids) l.Add(Table.Get(id)!);
        return l;
    }
    /// <summary>Children of one type.</summary>
    public List<T> GetChildren<T>() where T : class => GetChildren().OfType<T>().ToList();
    public int GetChildCount() => ChildIds().Length;
    /// <summary>Child by position; negative counts from the end.</summary>
    public Node GetChild(int index)
    {
        var ids = ChildIds();
        var i = index < 0 ? ids.Length + index : index;
        return (uint)i < (uint)ids.Length ? Table.Get(ids[i])! : throw new ArgumentOutOfRangeException(nameof(index), $"{GetPath()} has {ids.Length} children, not a child {index}");
    }
    public T GetChild<T>(int index) where T : class => Cast<T>(GetChild(index), $"child {index}");
    public int GetIndex() => GetParentOrNull() is { } p ? Array.IndexOf(p.ChildIds(), _id) : 0;
    /// <summary>First node below this one with a name.</summary>
    public Node? FindChild(string name)
    {
        foreach (var c in GetChildren())
            if ((c.Name == name ? c : c.FindChild(name)) is { } found) return found;
        return null;
    }

    /// <summary>
    /// Put a node made with <c>new</c> or <see cref="PackedScene.Instantiate"/> under this one. When this
    /// node is in the tree, the child's _EnterTree and _Ready run before the call returns.
    /// </summary>
    public void AddChild(Node node) { using var c = new Call(this, "add_child"u8, 1); c.Add(node); c.Run(); }
    /// <summary>Take a child out of the tree without freeing it.</summary>
    public void RemoveChild(Node node) { using var c = new Call(this, "remove_child"u8, 1); c.Add(node); c.Run(); }
    /// <summary>Change the position of a child among its siblings.</summary>
    public void MoveChild(Node child, int index) { using var c = new Call("tree.move_child"u8, 2); c.Add(child); c.Add(index); c.Run(); }
    /// <summary>Move this node under another parent.</summary>
    public void Reparent(Node parent, bool keepGlobalTransform = true) { using var c = new Call("tree.reparent"u8, 3); c.Add(this); c.Add(parent); c.Add(keepGlobalTransform); c.Run(); }
    /// <summary>Free now. <see cref="QueueFree"/> waits until the end of the tick and is the safer choice.</summary>
    public void Free()
    {
        using var b = Buf.Rent();
        b.Raw(_id);
        Native.Call(EngineOp.Free, b, this);
    }

    public bool IsInGroup(string group) => Groups.Contains(group);
    public List<string> GetGroups() => Groups;
    public Variant GetMeta(string key, Variant @default = default) => Meta.TryGetValue(key, out var v) ? v : @default;
    public bool HasMeta(string key) => Meta.ContainsKey(key);
    public void SetMeta(string key, Variant value) { var m = Meta; m[key] = value; Meta = m; }
    public void RemoveMeta(string key) { var m = Meta; m.Remove(key); Meta = m; }

    // ------------------------------------------------------------ by name

    /// <summary><c>MaxHealth</c> to <c>max_health</c>, the engine's spelling.</summary>
    internal static string Snake(string s)
    {
        var plain = true;
        foreach (var c in s) if (char.IsUpper(c)) plain = false;
        if (plain) return s;
        var o = new System.Text.StringBuilder();
        for (var i = 0; i < s.Length; i++)
        {
            if (i > 0 && char.IsUpper(s[i]) && s[i - 1] is not ('_' or '.' or ':' or '/') && (!char.IsUpper(s[i - 1]) || (i + 1 < s.Length && char.IsLower(s[i + 1])))) o.Append('_');
            o.Append(char.ToLowerInvariant(s[i]));
        }
        return o.ToString();
    }

    /// <summary>Property or exported field by name.</summary>
    public Variant Get(string property)
    {
        using var b = Buf.Rent();
        b.Raw(_id);
        b.Str(Snake(property));
        Native.Call(EngineOp.GetNamed, b, this);
        return b.GetValue();
    }
    public void Set(string property, Variant value)
    {
        using var b = Buf.Rent();
        b.Raw(_id);
        b.Str(Snake(property));
        b.Value(value);
        Native.Call(EngineOp.SetNamed, b, this);
    }
    /// <summary>Method by name: of the script, or the engine's own in either spelling.</summary>
    public Variant Call(string method, params ReadOnlySpan<Variant> args)
    {
        using var b = Buf.Rent();
        b.Raw(_id);
        b.Raw((byte)0);
        b.Str(Spell(method));
        b.Values(args);
        Native.Call(EngineOp.Call, b, this);
        return b.GetValue();
    }
    /// <summary>Call a method after the current phase of the tick.</summary>
    public void CallDeferred(string method, params ReadOnlySpan<Variant> args)
    {
        using var b = Buf.Rent();
        b.Raw(_id);
        b.Str(Spell(method));
        b.Values(args);
        Native.Call(EngineOp.Defer, b, this);
    }
    public void SetDeferred(string property, Variant value) => CallDeferred("set", Snake(property), value);
    /// <summary>The script has a method, or the node type does.</summary>
    public bool HasMethod(string method) => Scripts.Find(GetType())?.Methods.Any(m => m.Name == method) == true || EngineHas(method);
    bool EngineHas(string method)
    {
        for (int t = TypeId; t >= 0; t = NodeTypes.Bases[t])
            if (Array.IndexOf(NodeTypes.Methods[t], Snake(method)) >= 0) return true;
        return false;
    }
    /// <summary>C# spelling for the script's own methods, the engine's spelling for built-in ones.</summary>
    string Spell(string m) => Scripts.Find(GetType())?.Methods.Any(x => x.Name == m) != true && EngineHas(m) ? Snake(m) : m;

    // ------------------------------------------------------------ signals and time

    /// <summary>Call the handlers of a signal now.</summary>
    public void EmitSignal(string signal, params ReadOnlySpan<Variant> args)
    {
        using var b = Buf.Rent();
        b.Raw(_id);
        b.Str(Snake(signal));
        b.Values(args);
        Native.Call(EngineOp.Emit, b, this);
    }
    /// <summary>Connect a signal by name. The events, as in <c>timer.Timeout += OnTimeout</c>, are checked by the compiler.</summary>
    public void Connect(string signal, Callable handler, bool oneShot = false) => Signals.Add(this, Snake(signal), handler, oneShot);
    public void Disconnect(string signal, Callable handler) => Signals.Remove(this, Snake(signal), handler);

    /// <summary>
    /// <c>await ToSignal(player, "died")</c>: continue when the signal is emitted; gives its arguments.
    /// The rest never runs when this node is freed first.
    /// </summary>
    public Wait ToSignal(Node source, string signal, [CallerMemberName] string member = "", [CallerFilePath] string file = "", [CallerLineNumber] int line = 0) =>
        Waits.Signal(this, source, Snake(signal), member, file, line);
    /// <summary>Only for <c>ToSignal(GetTree(), SceneTree.SignalName.ProcessFrame)</c>: the next tick.</summary>
    public Wait ToSignal(SceneTree tree, string signal, [CallerMemberName] string member = "", [CallerFilePath] string file = "", [CallerLineNumber] int line = 0) =>
        Snake(signal) is "process_frame" or "physics_frame" ? Waits.Ticks(this, 1, member, file, line) : throw new ArgumentException($"SceneTree has no signal `{signal}`; use process_frame");
    /// <summary><c>await Seconds(0.5)</c>: continue after game time has passed. Stops while paused.</summary>
    public Wait Seconds(double seconds, [CallerMemberName] string member = "", [CallerFilePath] string file = "", [CallerLineNumber] int line = 0) =>
        Waits.Seconds(this, seconds, member, file, line);
    /// <summary><c>await NextTick()</c>: continue in the next tick, just before _Process.</summary>
    public Wait NextTick([CallerMemberName] string member = "", [CallerFilePath] string file = "", [CallerLineNumber] int line = 0) =>
        Waits.Ticks(this, 1, member, file, line);
    /// <summary>
    /// Call a method of this script after some game time. Unlike <c>await</c>, this survives rewind and
    /// saved games when <paramref name="method"/> is a named method.
    /// </summary>
    public void After(double seconds, Action method) => Waits.After(this, seconds, method);

    /// <summary>
    /// Animate a property to a value: <c>Tween("position", target, 0.3, Ease.OutBack)</c>. Easings are named
    /// in <see cref="Ease"/>. <paramref name="finished"/> is emitted by this node at the end.
    /// </summary>
    public void Tween(string property, Variant to, double duration, string easing = Ease.Linear, double delay = 0, string finished = "")
    {
        using var c = new Call(this, "tween"u8, 6);
        c.Add(Snake(property)); c.Add(to); c.Add(duration); c.Add(easing); c.Add(delay); c.Add(finished == "" ? "" : Snake(finished));
        c.Run();
    }
    /// <summary>Stop the tweens of one property, or all of this node.</summary>
    public void StopTweens(string property = "") { using var c = new Call(this, "stop_tweens"u8, 1); c.Add(Snake(property)); c.Run(); }

    // ------------------------------------------------------------ filled in by the source generator

    /// <summary>Generated: name of the method behind a handler.</summary>
    [EditorBrowsable(EditorBrowsableState.Never)] protected internal virtual string? __Handler(Delegate d) => d is Action a && a == QueueFree ? "queue_free" : null;
    /// <summary>Generated: call a method by name.</summary>
    [EditorBrowsable(EditorBrowsableState.Never)] protected internal virtual bool __Call(string method, Variant[] args, out Variant result) { result = default; return false; }
}

/// <summary>Easing names for <see cref="Node.Tween"/>.</summary>
public static class Ease
{
    public const string Linear = "linear";
    public const string InSine = "in_sine", OutSine = "out_sine", InOutSine = "inout_sine";
    public const string InQuad = "in_quad", OutQuad = "out_quad", InOutQuad = "inout_quad";
    public const string InCubic = "in_cubic", OutCubic = "out_cubic", InOutCubic = "inout_cubic";
    public const string InBack = "in_back", OutBack = "out_back", InOutBack = "inout_back";
    public const string InElastic = "in_elastic", OutElastic = "out_elastic", InOutElastic = "inout_elastic";
    public const string InBounce = "in_bounce", OutBounce = "out_bounce", InOutBounce = "inout_bounce";
    public const string InExpo = "in_expo", OutExpo = "out_expo", InOutExpo = "inout_expo";
}
