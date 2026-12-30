using Godot;

/// <summary>What the player controls.</summary>
public partial class Hero : Node2D
{
    /// <summary>Someone hit the hero.</summary>
    [Signal] public delegate void HurtEventHandler(int damage, Node2D by);
    [Signal] public delegate void DiedEventHandler();

    public enum MoveMode { Idle, Walk, Run }

    /// <summary>Hit points at the start.</summary>
    [Export(Min = 1, Max = 100)] public int MaxHealth = 10;
    [Export] public MoveMode Mode { get; set; } = MoveMode.Walk;
    [Export] public Node2D? Target;
    [Export] public Color Tint = Colors.White;
    [Export] public List<Vector2> Points = new();
    [Export(PropertyHint.Range, "0,10,0.5")] public float Speed = 2.5f;
    [Export] public PackedScene? BulletScene;
    [Export] string _secret = "s";

    int _health;
    public string Trace = "";

    public override void _EnterTree() => Trace += "enter ";
    public override void _Ready()
    {
        _health = MaxHealth;
        Trace += $"ready:{GetChildCount()} ";
        var clock = GetNode<Timer>("Clock");
        clock.Timeout += OnClock;
        clock.Timeout += () => Trace += "lambda ";
        Hurt += OnOwnHurt;
    }
    public override void _PhysicsProcess(double delta) => Position += new Vector2(Speed * (float)delta, 0);
    public override void _ExitTree() => GD.Print($"exit {Name}");
    public override void _Input(InputEvent @event)
    {
        if (@event is InputEventKey { Pressed: true } k) Trace += $"key:{k.Key} ";
    }

    void OnClock() => Trace += "clock ";
    void OnOwnHurt(int damage, Node2D by) => Trace += $"hurt:{damage}:{by.Name} ";

    /// <summary>More than one method and field that may hold nothing.</summary>
    public Vector2? Seen(bool any) => any ? new Vector2(3, 4) : null;
    public int? Count(bool any) => any ? 7 : null;
    public List<int?> Gaps() => new() { 1, null };

    /// <summary>One name, two methods: a call reaches the one that takes what it passes.</summary>
    public int Held() => 1;
    public string Held(string by) => by;

    /// <summary>All 64 bits of a look arrive, and an <c>int</c> still fits.</summary>
    public string Looks()
    {
        var c = new CrowdInstance3D { Look = 1 << 4 };
        var small = c.Look;
        c.Look |= 1L << 40;
        var text = $"{small} {c.Look}";
        c.Free();
        return text;
    }

    /// <summary>Lose hit points.</summary>
    /// <returns>What is left.</returns>
    public int TakeDamage(int damage, Node2D? by = null)
    {
        _health -= damage;
        EmitSignalHurt(damage, by ?? this);
        if (_health <= 0) EmitSignal(SignalName.Died);
        return _health;
    }
    public Dictionary<string, Variant> Summary(MoveMode mode) => new() { ["mode"] = mode.ToString(), ["target"] = Target, ["secret"] = _secret };
    public void Fire(int count)
    {
        for (var i = 0; i < count; i++)
        {
            var b = GD.Load<PackedScene>("res://bullet.scene").Instantiate<Bullet>();
            b.Direction = new Vector2(1, i).Normalized();
            b.Position = Position;
            GetParent().AddChild(b);
            Trace += b.IsReady ? "fired " : "unready ";
        }
    }
}
