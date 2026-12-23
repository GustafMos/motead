namespace Deep.Down;

using System.Runtime.InteropServices;

public interface IItem { int Weight { get; } }
public abstract class Item : IItem
{
    public string Name = "";
    readonly int _weight;
    protected Item(int w) => _weight = w;
    public int Weight => _weight;
}
public sealed class Sword : Item
{
    public Sword() : base(5) { }
    public float Sharpness { get; private set; } = 1;
    public Item? Paired;
    public void Use() => Sharpness *= 0.99f;
}
public sealed class Potion(int size) : Item(1)
{
    public int Size => size;
}
public record Quest(string Title, int Steps) { public int Done { get; set; } }
public record struct Cell(int X, int Y);
public struct Slot { public Item? Item; public int Count; Cell _at; public void Put(Cell c) => _at = c; }
public class Pool<T> where T : new()
{
    readonly Stack<T> _free = new();
    public int Made;
    public T Take() { if (_free.Count > 0) return _free.Pop(); Made++; return new T(); }
    public void Give(T x) => _free.Push(x);
}
public class Noise { public int Seed; }

public static partial class World2
{
    public static int Level = 1;
    static readonly Dictionary<string, int> _best = new() { ["a"] = 1 };
    public static List<int> History { get; } = new();
    static string? _last;
    public static void Remember(string k, int v) { _best[k] = v; History.Add(v); _last = k; Level++; }
    public static string Text => $"{Level} {string.Join(",", _best.Select(p => p.Key + p.Value))} {History.Count} {_last}";
}

/// <summary>Holds every kind of state and stirs it with random numbers.</summary>
public partial class Bag : Node
{
    enum Phase : byte { A, B, C }
    class Link { public Link? Next; public Phase P; public required int N { get; init; } }

    byte _b; sbyte _sb; short _s; ushort _us; uint _u; long _l; ulong _ul; float _f; double _d; decimal _m; char _c = 'x'; bool _t;
    string? _text; int? _maybe; Phase _phase;
    Vector2 _v2; Vector3 _v3; Color _color; Quaternion _q = Quaternion.Identity; Transform3D _tr = Transform3D.Identity;
    int[] _numbers = new int[4]; int[,] _grid = new int[3, 4]; int[][] _jagged = { new[] { 1 }, new[] { 2, 3 } };
    List<Item> _items = new(); IItem? _favourite; readonly Dictionary<Cell, Slot> _slots = new();
    Dictionary<string, List<int>> _lists = new(); HashSet<int> _set = new(); SortedSet<string> _sorted = new(); Queue<Quest> _quests = new();
    Stack<Phase> _phases = new(); SortedDictionary<int, string> _names = new();
    Dictionary<Node, int> _hits = new(); List<Node2D?> _nodes = new(); Link? _ring;
    (int A, string B) _tuple = (1, "one"); Variant _any; Dictionary<string, Variant> _map = new();
    Pool<Noise> _pool = new(); List<Noise> _out = new(); IReadOnlyList<int> _view = new[] { 1, 2 };
    TimeSpan _span; Action? _unused = null;
    [NotSaved] int _cache;
    public int Steps;

    public override void _Ready()
    {
        var s = new Sword { Name = "one" };
        _items.Add(s);
        _items.Add(new Potion(3) { Name = "p" });
        s.Paired = new Sword { Name = "two", Paired = s };
        _favourite = s;
        var a = new Link { N = 1 };
        _ring = a; a.Next = new Link { N = 2, Next = a };
        _quests.Enqueue(new("find", 3));
        _tuple.B = "start";
    }

    public override void _Process(double delta)
    {
        Steps++;
        int R(int n) => (int)(GD.Randi() % (uint)n);
        _b += 3; _sb -= 3; _s += 100; _us += 100; _u += 7; _l -= 9; _ul += 11; _f += GD.Randf(); _d = Mathf.Sin((float)_d + 0.1f); _m += 0.1m; _c++; _t = !_t;
        _text = R(3) == 0 ? null : $"t{R(9)}"; _maybe = R(2) == 0 ? null : R(5); _phase = (Phase)R(3);
        _v2 += new Vector2(GD.Randf(), 1); _v3 += Vector3.Up; _color = new Color(GD.Randf(), 0, 0); _q = _q * new Quaternion(Vector3.Up, 0.1f);
        _numbers[R(4)]++; _grid[R(3), R(4)] += 2; _jagged[1][0]++;
        var c = new Cell(R(6), R(6));
        if (_slots.Remove(c, out var old)) _items.Remove(old.Item!);
        else { var p = new Potion(R(9)); var slot = new Slot { Item = p, Count = R(4) }; slot.Put(c); _slots[c] = slot; _items.Add(p); }
        // The order of a dictionary with holes must survive as well.
        foreach (var (k, v) in _slots) _d += k.X * 0.001 + v.Count * 0.01 * _d;
        if (!_set.Add(R(20))) _set.Remove(R(20));
        foreach (var x in _set) _l = _l * 31 + x;
        (_lists.TryGetValue($"k{R(3)}", out var l) ? l : _lists[$"k{R(3)}"] = new()).Add(R(100));
        _sorted.Add($"s{R(30)}"); _names[R(9)] = $"n{R(9)}";
        if (R(4) == 0) _quests.Enqueue(new($"q{R(9)}", R(9))); else if (_quests.Count > 1) _quests.Dequeue();
        foreach (var q in _quests) q.Done++;
        _phases.Push((Phase)R(3)); if (_phases.Count > 5) _phases.Pop();
        ((Sword)_favourite!).Use();
        _ring = _ring!.Next; _ring!.P = (Phase)R(3);
        _tuple = (_tuple.A + 1, _tuple.B); _any = R(2) == 0 ? _v2 : new List<Variant> { R(3), "x" }; _map["n"] = R(9);
        if (R(2) == 0) _out.Add(_pool.Take()); else if (_out.Count > 0) { _pool.Give(_out[^1]); _out.RemoveAt(_out.Count - 1); }
        _span += TimeSpan.FromSeconds(1); _cache++;
        World2.Remember($"b{R(3)}", R(9));
        if (Steps % 7 == 0)
        {
            var n = new Node2D { Name = "Extra", Position = _v2 };
            AddChild(n); _nodes.Add(n); _hits[n] = R(9);
            if (_nodes.Count > 3) { _nodes[0]!.QueueFree(); _nodes.RemoveAt(0); }
        }
        if (Steps % 10 == 0) GetNode<Hero>("../Hero").Fire(1);
        foreach (var (n, h) in _hits) if (IsInstanceValid(n)) ((Node2D)n).Rotation += h * 0.01f;
    }
    public string Text() => $"{Steps} {_f} {_d} {_l} {_items.Count} {_slots.Count} {World2.Text} {_favourite!.Weight} {_items.OfType<Potion>().Sum(p => p.Size)} {ReferenceEquals(((Sword)((Sword)_favourite).Paired!).Paired, _favourite)} {ReferenceEquals(_ring!.Next!.Next, _ring)}";
}
