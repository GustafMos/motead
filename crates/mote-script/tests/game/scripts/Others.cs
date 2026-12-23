public partial class Level : Node2D
{
    public override void _Ready() => GD.Print("level ready, hero says: ", GetNode<Hero>("Hero").Trace);
}

/// <summary>Counts hits; connected from the scene file.</summary>
public partial class Counter : Node
{
    public int Hits, Sum;
    void OnHurt(int damage, Node2D by) { Hits++; Sum += damage; }
    // `Action<Node>` is also an `Action<Node2D>`: generated code must tell them apart.
    public void OnAnything(Node what) { }

    /// <summary>Everything that can go wrong during a callback.</summary>
    public void FreeEverything()
    {
        var hero = GetNode<Hero>("../Hero");
        hero.Free();
        GD.Print("valid: ", IsInstanceValid(hero));
        try { hero.Position = Vector2.Zero; } catch (Exception e) { GD.Print("caught: ", e.Message); }
        GetParent().Free();
        GD.Print("still running, valid: ", IsInstanceValid(this));
    }
}

public abstract partial class Projectile : Node2D
{
    [Export] public float Speed = 60;
    public Vector2 Direction = Vector2.Right;
    public bool IsReady;
    int _age;
    public override void _Ready() => IsReady = true;
    public override void _Process(double delta)
    {
        Position += Direction * Speed * (float)delta;
        if (++_age > 30) QueueFree();
    }
}
public partial class Bullet : Projectile
{
    readonly List<string> _notes = new();
    public override void _Ready()
    {
        base._Ready();
        AddToGroup("bullets");
        GetNode<Node2D>("Tail").Visible = false;
        // A node made by code, set up before it is added.
        var t = new Timer { Name = "Fuse", WaitTime = 0.1, OneShot = true, Autostart = true };
        t.Timeout += OnFuse;
        AddChild(t);
        _notes.Add(GetPath());
    }
    void OnFuse() { _notes.Add("fuse"); Speed *= 2; }
}

public partial class Faulty : Node
{
    [Export] public int Before = 3;
    public int Ticks;
    Node2D? _nothing;
    public override void _Process(double delta)
    {
        Ticks++;
        _nothing!.Position = Vector2.Zero;
    }
    public int Divide(int a, int b) => a / b;
    public int ReadDoc(string same) => Doc == same ? Doc.Length + same.Length : 0;
    public async void Later()
    {
        await NextTick();
        throw new InvalidOperationException("late");
    }
}

public partial class Waiter : Node
{
    [Signal] public delegate void GoEventHandler(string word);
    public List<string> Trace = new();
    ulong _start;
    void Note(string s) => Trace.Add($"{Engine.GetPhysicsFrames() - _start}:{s}");
    public async void Run()
    {
        _start = Engine.GetPhysicsFrames();
        await NextTick();
        Note("tick");
        await Seconds(0.5);
        Note("half");
        await ToSignal(GetTree().CreateTimer(0.1), "timeout");
        Note("timer");
        var args = await ToSignal(this, SignalName.Go);
        Note("go " + args[0]);
        Note("sub " + await Sub(3));
    }
    async Task<int> Sub(int n)
    {
        for (var i = 0; i < n; i++) await NextTick();
        return n * 2;
    }
    public void Shout(string word) => EmitSignalGo(word);
    public void Plan() { After(0.25, OnPlan); }
    void OnPlan() => Note("plan");
}
