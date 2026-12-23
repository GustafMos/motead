/// <summary>Loops for the speed report; run the tests with <c>--nocapture</c> to see it.</summary>
public partial class Bench : Node2D
{
    float _sum;
    public float Gets(int n) { for (var i = 0; i < n; i++) _sum += Rotation; return _sum; }
    public float VectorGets(int n) { for (var i = 0; i < n; i++) _sum += Position.X; return _sum; }
    public void Sets(int n) { for (var i = 0; i < n; i++) Position = new Vector2(i, 1); }
    public void Calls(int n) { for (var i = 0; i < n; i++) Translate(Vector2.Right); }
    public int Finds(int n) { var c = 0; for (var i = 0; i < n; i++) c += GetNode<Node2D>("Child").ZIndex; return c; }
}
public partial class Ticker : Node2D
{
    public override void _Process(double delta) => Rotation += (float)delta;
}
public partial class Garbage : Node
{
    public long Bytes() => GC.GetAllocatedBytesForCurrentThread();
}
