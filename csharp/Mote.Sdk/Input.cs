using System;
using Mote.Interop;

namespace Mote;

/// <summary>State of the input actions from <c>mote.toml</c> in this tick.</summary>
public static class Input
{
    static float Ask(byte kind, string name)
    {
        using var b = Buf.Rent();
        b.Raw(kind);
        b.Str(name);
        Native.Call(EngineOp.Input, b);
        return b.Get<float>();
    }
    public static bool IsActionPressed(string action) => Ask(0, action) != 0;
    public static bool IsActionJustPressed(string action) => Ask(1, action) != 0;
    public static bool IsActionJustReleased(string action) => Ask(2, action) != 0;
    /// <summary>0..1; sticks and triggers give values in between.</summary>
    public static float GetActionStrength(string action) => Ask(3, action);
    public static float GetAxis(string negative, string positive) => Ask(3, positive) - Ask(3, negative);
    /// <summary>Movement with length at most 1. In 2D add it to the position as it is: +y is down.</summary>
    public static Vector2 GetVector(string left, string right, string up, string down) => new Vector2(GetAxis(left, right), GetAxis(up, down)).LimitLength();
    /// <summary>A key by its W3C name: <c>Space</c>, <c>ArrowLeft</c>, <c>A</c>. Prefer actions, which players can rebind.</summary>
    public static bool IsKeyPressed(string key) => Ask(4, "key:" + key.Length switch { 1 => key.ToUpperInvariant(), _ => key }) != 0;
    /// <summary><c>left</c>, <c>right</c> or <c>middle</c>.</summary>
    public static bool IsMouseButtonPressed(string button) => Ask(4, "mouse:" + button.ToLowerInvariant()) != 0;

    /// <summary>Give an action other keys, such as <c>key:W</c> or <c>pad:south</c>, for an options menu. Kept in the user data; none returns to the project's keys.</summary>
    public static void Rebind(string action, params string[] sources) { using var c = new Call("input.rebind"u8, 2); c.Add(action); c.Add(Variant.FromList(sources)); c.Run(); }
    /// <summary>Keys and buttons of an action, such as <c>key:Space</c>.</summary>
    public static System.Collections.Generic.List<string> Bindings(string action) { using var c = new Call("input.bindings"u8, 1); c.Add(action); return c.Run().ToList<string>(); }

    readonly record struct Pointer(Vector2 Position, Vector2 Motion, Vector2 Wheel, bool Captured);
    static Pointer Read()
    {
        using var b = Buf.Rent();
        Native.Call(EngineOp.Pointer, b);
        return new(b.Get<Vector2>(), b.Get<Vector2>(), b.Get<Vector2>(), b.Get<byte>() != 0);
    }
    /// <summary>In window pixels. For the 2D world use <see cref="Node2D.GetGlobalMousePosition"/>.</summary>
    public static Vector2 MousePosition => Read().Position;
    /// <summary>Movement during this tick, also while the mouse is captured.</summary>
    public static Vector2 MouseMotion => Read().Motion;
    public static Vector2 MouseWheel => Read().Wheel;

    public enum MouseModeEnum { Visible, Captured }
    /// <summary>Captured hides and locks the mouse, for first person cameras.</summary>
    public static MouseModeEnum MouseMode
    {
        get => Read().Captured ? MouseModeEnum.Captured : MouseModeEnum.Visible;
        set { using var c = new Call("input.capture_mouse"u8, 1); c.Add(value == MouseModeEnum.Captured); c.Run(); }
    }
}

/// <summary>One input change, given to <see cref="Node._Input"/>.</summary>
public abstract class InputEvent
{
    /// <summary>Pressed now; false for releases and movement.</summary>
    public bool Pressed { get; private protected init; }
    public bool IsPressed() => Pressed;
    public virtual bool IsActionPressed(string action) => Pressed && Input.IsActionJustPressed(action);
    public virtual bool IsActionReleased(string action) => !Pressed && Input.IsActionJustReleased(action);

    internal static InputEvent Read(Variant v)
    {
        var on = v["pressed"].AsBool();
        return v["type"].AsString() switch
        {
            "key" => new InputEventKey { Key = v["key"].AsString(), Pressed = on },
            "mouse_move" => new InputEventMouseMotion { Position = new(v["x"].AsSingle(), v["y"].AsSingle()), Relative = new(v["dx"].AsSingle(), v["dy"].AsSingle()) },
            "mouse_button" => new InputEventMouseButton { Button = v["button"].AsString(), Pressed = on, Position = Input.MousePosition },
            "wheel" => new InputEventMouseWheel { Delta = new(v["dx"].AsSingle(), v["dy"].AsSingle()) },
            "pad_button" => new InputEventJoypadButton { Device = v["pad"].AsInt32(), Button = v["button"].AsString(), Pressure = v["value"].AsSingle(), Pressed = v["value"].AsSingle() > 0 },
            "pad_axis" => new InputEventJoypadMotion { Device = v["pad"].AsInt32(), Axis = v["axis"].AsString(), AxisValue = v["value"].AsSingle() },
            "touch" => new InputEventScreenTouch { Index = v["id"].AsInt64(), Position = new(v["x"].AsSingle(), v["y"].AsSingle()), Phase = v["phase"].AsString(), Pressed = v["phase"].AsString() != "end" },
            "text" => new InputEventText { Text = v["text"].AsString() },
            "action" => new InputEventAction { Action = v["action"].AsString(), Strength = v["strength"].AsSingle(), Pressed = v["strength"].AsSingle() > 0 },
            _ => new InputEventReleaseAll(),
        };
    }
}
public sealed class InputEventKey : InputEvent
{
    /// <summary>W3C code without prefix: <c>A</c>, <c>Space</c>, <c>ArrowLeft</c>, <c>ShiftLeft</c>, <c>Digit1</c>.</summary>
    public string Key { get; internal init; } = "";
}
public sealed class InputEventMouseMotion : InputEvent
{
    public Vector2 Position { get; internal init; }
    public Vector2 Relative { get; internal init; }
}
public sealed class InputEventMouseButton : InputEvent
{
    /// <summary><c>left</c>, <c>right</c> or <c>middle</c>.</summary>
    public string Button { get; internal init; } = "";
    public Vector2 Position { get; internal init; }
}
public sealed class InputEventMouseWheel : InputEvent
{
    /// <summary>+y is up.</summary>
    public Vector2 Delta { get; internal init; }
}
public sealed class InputEventJoypadButton : InputEvent
{
    public int Device { get; internal init; }
    public string Button { get; internal init; } = "";
    public float Pressure { get; internal init; }
}
public sealed class InputEventJoypadMotion : InputEvent
{
    public int Device { get; internal init; }
    public string Axis { get; internal init; } = "";
    public float AxisValue { get; internal init; }
}
public sealed class InputEventScreenTouch : InputEvent
{
    public long Index { get; internal init; }
    public Vector2 Position { get; internal init; }
    /// <summary><c>start</c>, <c>move</c> or <c>end</c>.</summary>
    public string Phase { get; internal init; } = "";
}
public sealed class InputEventText : InputEvent
{
    public string Text { get; internal init; } = "";
}
/// <summary>An action pressed without a device, by a test or an agent.</summary>
public sealed class InputEventAction : InputEvent
{
    public string Action { get; internal init; } = "";
    public float Strength { get; internal init; }
    public override bool IsActionPressed(string action) => Pressed && Action == action;
    public override bool IsActionReleased(string action) => !Pressed && Action == action;
}
/// <summary>The window lost focus: everything is released.</summary>
public sealed class InputEventReleaseAll : InputEvent { }
