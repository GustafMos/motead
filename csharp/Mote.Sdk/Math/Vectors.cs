using System;
using System.Runtime.InteropServices;

namespace Mote;

/// <summary>2D vector. In 2D scenes y points down.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct Vector2 : IEquatable<Vector2>
{
    public float X, Y;

    public Vector2(float x, float y) { X = x; Y = y; }
    public static Vector2 Zero => default;
    public static Vector2 One => new(1, 1);
    public static Vector2 Inf => new(float.PositiveInfinity, float.PositiveInfinity);
    public static Vector2 Up => new(0, -1);
    public static Vector2 Down => new(0, 1);
    public static Vector2 Left => new(-1, 0);
    public static Vector2 Right => new(1, 0);
    /// <summary>Unit vector at an angle in radians.</summary>
    public static Vector2 FromAngle(float angle) => new(Mathf.Cos(angle), Mathf.Sin(angle));
    public static Vector2 operator +(Vector2 a, Vector2 b) => new(a.X + b.X, a.Y + b.Y);
    public static Vector2 operator -(Vector2 a, Vector2 b) => new(a.X - b.X, a.Y - b.Y);
    public static Vector2 operator *(Vector2 a, Vector2 b) => new(a.X * b.X, a.Y * b.Y);
    public static Vector2 operator /(Vector2 a, Vector2 b) => new(a.X / b.X, a.Y / b.Y);
    public static Vector2 operator *(Vector2 a, float s) => new(a.X * s, a.Y * s);
    public static Vector2 operator *(float s, Vector2 a) => a * s;
    public static Vector2 operator /(Vector2 a, float s) => new(a.X / s, a.Y / s);
    public static Vector2 operator -(Vector2 a) => new(-a.X, -a.Y);
    public static bool operator ==(Vector2 a, Vector2 b) => a.X == b.X && a.Y == b.Y;
    public static bool operator !=(Vector2 a, Vector2 b) => !(a == b);
    public override readonly bool Equals(object? o) => o is Vector2 v && this == v;
    public readonly bool Equals(Vector2 v) => this == v;
    public override readonly int GetHashCode() { var h = 17; h = h * 31 + X.GetHashCode(); h = h * 31 + Y.GetHashCode(); return h; }
    public override readonly string ToString() => $"({X}, {Y})";
    public float this[int i]
    {
        readonly get => i switch { 0 => X, 1 => Y, _ => throw new IndexOutOfRangeException() };
        set { switch (i) { case 0: X = value; break; case 1: Y = value; break; default: throw new IndexOutOfRangeException(); } }
    }
    public readonly float Dot(Vector2 b) => X * b.X + Y * b.Y;
    public readonly float LengthSquared() => Dot(this);
    public readonly float Length() => MathF.Sqrt(Dot(this));
    /// <summary>Same direction with length 1; zero stays zero.</summary>
    public readonly Vector2 Normalized() { var l = Length(); return l > 0 ? this / l : default; }
    public readonly Vector2 Lerp(Vector2 to, float weight) => this + (to - this) * weight;
    public readonly float DistanceTo(Vector2 to) => (to - this).Length();
    public readonly float DistanceSquaredTo(Vector2 to) => (to - this).LengthSquared();
    public readonly bool IsZeroApprox() => Mathf.IsZeroApprox(X) && Mathf.IsZeroApprox(Y);
    public readonly bool IsEqualApprox(Vector2 b) => Mathf.IsEqualApprox(X, b.X) && Mathf.IsEqualApprox(Y, b.Y);
    public readonly bool IsFinite() => float.IsFinite(X) && float.IsFinite(Y);
    public readonly Vector2 Abs() => new(Mathf.Abs(X), Mathf.Abs(Y));
    public readonly Vector2 Floor() => new(Mathf.Floor(X), Mathf.Floor(Y));
    public readonly Vector2 Ceil() => new(Mathf.Ceil(X), Mathf.Ceil(Y));
    public readonly Vector2 Round() => new(Mathf.Round(X), Mathf.Round(Y));
    public readonly Vector2 Clamp(Vector2 min, Vector2 max) => new(Mathf.Clamp(X, min.X, max.X), Mathf.Clamp(Y, min.Y, max.Y));
    public readonly Vector2 Min(Vector2 b) => new(Mathf.Min(X, b.X), Mathf.Min(Y, b.Y));
    public readonly Vector2 Max(Vector2 b) => new(Mathf.Max(X, b.X), Mathf.Max(Y, b.Y));
    public readonly Vector2 DirectionTo(Vector2 to) => (to - this).Normalized();
    public readonly Vector2 LimitLength(float length = 1) { var l = Length(); return l > length && l > 0 ? this * (length / l) : this; }
    /// <summary>Move towards a point by at most <paramref name="delta"/>.</summary>
    public readonly Vector2 MoveToward(Vector2 to, float delta) { var d = to - this; var l = d.Length(); return l <= delta || l == 0 ? to : this + d / l * delta; }
    /// <summary>Part of this vector along <paramref name="b"/>.</summary>
    public readonly Vector2 Project(Vector2 b) => b * (Dot(b) / b.LengthSquared());
    /// <summary>Remove the part that points into a surface with this normal.</summary>
    public readonly Vector2 Slide(Vector2 normal) => this - normal * Dot(normal);
    /// <summary>Reflect off a surface with this normal.</summary>
    public readonly Vector2 Bounce(Vector2 normal) => this - normal * (2 * Dot(normal));
    public readonly Vector2 Snapped(Vector2 step) => new(Mathf.Snapped(X, step.X), Mathf.Snapped(Y, step.Y));
    public readonly Vector2 With(float? x = null, float? y = null) => new(x ?? X, y ?? Y);
    /// <summary>Angle in radians; 0 points right, positive turns clockwise on screen.</summary>
    public readonly float Angle() => Mathf.Atan2(Y, X);
    public readonly float AngleTo(Vector2 to) => Mathf.Atan2(Cross(to), Dot(to));
    /// <summary>Angle of the line from this point to another.</summary>
    public readonly float AngleToPoint(Vector2 to) => (to - this).Angle();
    public readonly float Cross(Vector2 b) => X * b.Y - Y * b.X;
    /// <summary>Turned by 90 degrees.</summary>
    public readonly Vector2 Orthogonal() => new(Y, -X);
    public readonly float Aspect() => X / Y;
    public readonly Vector2 Rotated(float angle) { var (s, c) = Mathf.SinCos(angle); return new(X * c - Y * s, X * s + Y * c); }
    public static implicit operator Vector2(Vector2I v) => new(v.X, v.Y);
}

/// <summary>3D vector. y points up, forward is -z.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct Vector3 : IEquatable<Vector3>
{
    public float X, Y, Z;

    public Vector3(float x, float y, float z) { X = x; Y = y; Z = z; }
    public static Vector3 Zero => default;
    public static Vector3 One => new(1, 1, 1);
    public static Vector3 Inf => new(float.PositiveInfinity, float.PositiveInfinity, float.PositiveInfinity);
    public static Vector3 Up => new(0, 1, 0);
    public static Vector3 Down => new(0, -1, 0);
    public static Vector3 Left => new(-1, 0, 0);
    public static Vector3 Right => new(1, 0, 0);
    /// <summary>-z: where cameras and lights look.</summary>
    public static Vector3 Forward => new(0, 0, -1);
    public static Vector3 Back => new(0, 0, 1);
    public static Vector3 operator +(Vector3 a, Vector3 b) => new(a.X + b.X, a.Y + b.Y, a.Z + b.Z);
    public static Vector3 operator -(Vector3 a, Vector3 b) => new(a.X - b.X, a.Y - b.Y, a.Z - b.Z);
    public static Vector3 operator *(Vector3 a, Vector3 b) => new(a.X * b.X, a.Y * b.Y, a.Z * b.Z);
    public static Vector3 operator /(Vector3 a, Vector3 b) => new(a.X / b.X, a.Y / b.Y, a.Z / b.Z);
    public static Vector3 operator *(Vector3 a, float s) => new(a.X * s, a.Y * s, a.Z * s);
    public static Vector3 operator *(float s, Vector3 a) => a * s;
    public static Vector3 operator /(Vector3 a, float s) => new(a.X / s, a.Y / s, a.Z / s);
    public static Vector3 operator -(Vector3 a) => new(-a.X, -a.Y, -a.Z);
    public static bool operator ==(Vector3 a, Vector3 b) => a.X == b.X && a.Y == b.Y && a.Z == b.Z;
    public static bool operator !=(Vector3 a, Vector3 b) => !(a == b);
    public override readonly bool Equals(object? o) => o is Vector3 v && this == v;
    public readonly bool Equals(Vector3 v) => this == v;
    public override readonly int GetHashCode() { var h = 17; h = h * 31 + X.GetHashCode(); h = h * 31 + Y.GetHashCode(); h = h * 31 + Z.GetHashCode(); return h; }
    public override readonly string ToString() => $"({X}, {Y}, {Z})";
    public float this[int i]
    {
        readonly get => i switch { 0 => X, 1 => Y, 2 => Z, _ => throw new IndexOutOfRangeException() };
        set { switch (i) { case 0: X = value; break; case 1: Y = value; break; case 2: Z = value; break; default: throw new IndexOutOfRangeException(); } }
    }
    public readonly float Dot(Vector3 b) => X * b.X + Y * b.Y + Z * b.Z;
    public readonly float LengthSquared() => Dot(this);
    public readonly float Length() => MathF.Sqrt(Dot(this));
    /// <summary>Same direction with length 1; zero stays zero.</summary>
    public readonly Vector3 Normalized() { var l = Length(); return l > 0 ? this / l : default; }
    public readonly Vector3 Lerp(Vector3 to, float weight) => this + (to - this) * weight;
    public readonly float DistanceTo(Vector3 to) => (to - this).Length();
    public readonly float DistanceSquaredTo(Vector3 to) => (to - this).LengthSquared();
    public readonly bool IsZeroApprox() => Mathf.IsZeroApprox(X) && Mathf.IsZeroApprox(Y) && Mathf.IsZeroApprox(Z);
    public readonly bool IsEqualApprox(Vector3 b) => Mathf.IsEqualApprox(X, b.X) && Mathf.IsEqualApprox(Y, b.Y) && Mathf.IsEqualApprox(Z, b.Z);
    public readonly bool IsFinite() => float.IsFinite(X) && float.IsFinite(Y) && float.IsFinite(Z);
    public readonly Vector3 Abs() => new(Mathf.Abs(X), Mathf.Abs(Y), Mathf.Abs(Z));
    public readonly Vector3 Floor() => new(Mathf.Floor(X), Mathf.Floor(Y), Mathf.Floor(Z));
    public readonly Vector3 Ceil() => new(Mathf.Ceil(X), Mathf.Ceil(Y), Mathf.Ceil(Z));
    public readonly Vector3 Round() => new(Mathf.Round(X), Mathf.Round(Y), Mathf.Round(Z));
    public readonly Vector3 Clamp(Vector3 min, Vector3 max) => new(Mathf.Clamp(X, min.X, max.X), Mathf.Clamp(Y, min.Y, max.Y), Mathf.Clamp(Z, min.Z, max.Z));
    public readonly Vector3 Min(Vector3 b) => new(Mathf.Min(X, b.X), Mathf.Min(Y, b.Y), Mathf.Min(Z, b.Z));
    public readonly Vector3 Max(Vector3 b) => new(Mathf.Max(X, b.X), Mathf.Max(Y, b.Y), Mathf.Max(Z, b.Z));
    public readonly Vector3 DirectionTo(Vector3 to) => (to - this).Normalized();
    public readonly Vector3 LimitLength(float length = 1) { var l = Length(); return l > length && l > 0 ? this * (length / l) : this; }
    /// <summary>Move towards a point by at most <paramref name="delta"/>.</summary>
    public readonly Vector3 MoveToward(Vector3 to, float delta) { var d = to - this; var l = d.Length(); return l <= delta || l == 0 ? to : this + d / l * delta; }
    /// <summary>Part of this vector along <paramref name="b"/>.</summary>
    public readonly Vector3 Project(Vector3 b) => b * (Dot(b) / b.LengthSquared());
    /// <summary>Remove the part that points into a surface with this normal.</summary>
    public readonly Vector3 Slide(Vector3 normal) => this - normal * Dot(normal);
    /// <summary>Reflect off a surface with this normal.</summary>
    public readonly Vector3 Bounce(Vector3 normal) => this - normal * (2 * Dot(normal));
    public readonly Vector3 Snapped(Vector3 step) => new(Mathf.Snapped(X, step.X), Mathf.Snapped(Y, step.Y), Mathf.Snapped(Z, step.Z));
    public readonly Vector3 With(float? x = null, float? y = null, float? z = null) => new(x ?? X, y ?? Y, z ?? Z);
    public readonly Vector3 Cross(Vector3 b) => new(Y * b.Z - Z * b.Y, Z * b.X - X * b.Z, X * b.Y - Y * b.X);
    public readonly float AngleTo(Vector3 to) => Mathf.Atan2(Cross(to).Length(), Dot(to));
    /// <summary>Turned around an axis of length 1.</summary>
    public readonly Vector3 Rotated(Vector3 axis, float angle) => new Quaternion(axis, angle) * this;
    /// <summary>Position on the ground: x and z.</summary>
    public readonly Vector2 Flat() => new(X, Z);
    public static implicit operator Vector3(Vector3I v) => new(v.X, v.Y, v.Z);
}

/// <summary>Four numbers, for example a rectangle [x, y, width, height].</summary>
[StructLayout(LayoutKind.Sequential)]
public struct Vector4 : IEquatable<Vector4>
{
    public float X, Y, Z, W;

    public Vector4(float x, float y, float z, float w) { X = x; Y = y; Z = z; W = w; }
    public static Vector4 Zero => default;
    public static Vector4 One => new(1, 1, 1, 1);
    public static Vector4 Inf => new(float.PositiveInfinity, float.PositiveInfinity, float.PositiveInfinity, float.PositiveInfinity);
    public static Vector4 operator +(Vector4 a, Vector4 b) => new(a.X + b.X, a.Y + b.Y, a.Z + b.Z, a.W + b.W);
    public static Vector4 operator -(Vector4 a, Vector4 b) => new(a.X - b.X, a.Y - b.Y, a.Z - b.Z, a.W - b.W);
    public static Vector4 operator *(Vector4 a, Vector4 b) => new(a.X * b.X, a.Y * b.Y, a.Z * b.Z, a.W * b.W);
    public static Vector4 operator /(Vector4 a, Vector4 b) => new(a.X / b.X, a.Y / b.Y, a.Z / b.Z, a.W / b.W);
    public static Vector4 operator *(Vector4 a, float s) => new(a.X * s, a.Y * s, a.Z * s, a.W * s);
    public static Vector4 operator *(float s, Vector4 a) => a * s;
    public static Vector4 operator /(Vector4 a, float s) => new(a.X / s, a.Y / s, a.Z / s, a.W / s);
    public static Vector4 operator -(Vector4 a) => new(-a.X, -a.Y, -a.Z, -a.W);
    public static bool operator ==(Vector4 a, Vector4 b) => a.X == b.X && a.Y == b.Y && a.Z == b.Z && a.W == b.W;
    public static bool operator !=(Vector4 a, Vector4 b) => !(a == b);
    public override readonly bool Equals(object? o) => o is Vector4 v && this == v;
    public readonly bool Equals(Vector4 v) => this == v;
    public override readonly int GetHashCode() { var h = 17; h = h * 31 + X.GetHashCode(); h = h * 31 + Y.GetHashCode(); h = h * 31 + Z.GetHashCode(); h = h * 31 + W.GetHashCode(); return h; }
    public override readonly string ToString() => $"({X}, {Y}, {Z}, {W})";
    public float this[int i]
    {
        readonly get => i switch { 0 => X, 1 => Y, 2 => Z, 3 => W, _ => throw new IndexOutOfRangeException() };
        set { switch (i) { case 0: X = value; break; case 1: Y = value; break; case 2: Z = value; break; case 3: W = value; break; default: throw new IndexOutOfRangeException(); } }
    }
    public readonly float Dot(Vector4 b) => X * b.X + Y * b.Y + Z * b.Z + W * b.W;
    public readonly float LengthSquared() => Dot(this);
    public readonly float Length() => MathF.Sqrt(Dot(this));
    /// <summary>Same direction with length 1; zero stays zero.</summary>
    public readonly Vector4 Normalized() { var l = Length(); return l > 0 ? this / l : default; }
    public readonly Vector4 Lerp(Vector4 to, float weight) => this + (to - this) * weight;
    public readonly float DistanceTo(Vector4 to) => (to - this).Length();
    public readonly float DistanceSquaredTo(Vector4 to) => (to - this).LengthSquared();
    public readonly bool IsZeroApprox() => Mathf.IsZeroApprox(X) && Mathf.IsZeroApprox(Y) && Mathf.IsZeroApprox(Z) && Mathf.IsZeroApprox(W);
    public readonly bool IsEqualApprox(Vector4 b) => Mathf.IsEqualApprox(X, b.X) && Mathf.IsEqualApprox(Y, b.Y) && Mathf.IsEqualApprox(Z, b.Z) && Mathf.IsEqualApprox(W, b.W);
    public readonly bool IsFinite() => float.IsFinite(X) && float.IsFinite(Y) && float.IsFinite(Z) && float.IsFinite(W);
    public readonly Vector4 Abs() => new(Mathf.Abs(X), Mathf.Abs(Y), Mathf.Abs(Z), Mathf.Abs(W));
    public readonly Vector4 Floor() => new(Mathf.Floor(X), Mathf.Floor(Y), Mathf.Floor(Z), Mathf.Floor(W));
    public readonly Vector4 Ceil() => new(Mathf.Ceil(X), Mathf.Ceil(Y), Mathf.Ceil(Z), Mathf.Ceil(W));
    public readonly Vector4 Round() => new(Mathf.Round(X), Mathf.Round(Y), Mathf.Round(Z), Mathf.Round(W));
    public readonly Vector4 Clamp(Vector4 min, Vector4 max) => new(Mathf.Clamp(X, min.X, max.X), Mathf.Clamp(Y, min.Y, max.Y), Mathf.Clamp(Z, min.Z, max.Z), Mathf.Clamp(W, min.W, max.W));
    public readonly Vector4 Min(Vector4 b) => new(Mathf.Min(X, b.X), Mathf.Min(Y, b.Y), Mathf.Min(Z, b.Z), Mathf.Min(W, b.W));
    public readonly Vector4 Max(Vector4 b) => new(Mathf.Max(X, b.X), Mathf.Max(Y, b.Y), Mathf.Max(Z, b.Z), Mathf.Max(W, b.W));
}

/// <summary>Whole numbers, for grid cells.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct Vector2I : IEquatable<Vector2I>
{
    public int X, Y;

    public Vector2I(int x, int y) { X = x; Y = y; }
    /// <summary>Rounds down.</summary>
    public Vector2I(Vector2 v) { X = Mathf.FloorToInt(v.X); Y = Mathf.FloorToInt(v.Y); }
    public static Vector2I Zero => default;
    public static Vector2I One => new(1, 1);
    public static Vector2I Up => new(0, -1);
    public static Vector2I Down => new(0, 1);
    public static Vector2I Left => new(-1, 0);
    public static Vector2I Right => new(1, 0);
    public static Vector2I operator +(Vector2I a, Vector2I b) => new(a.X + b.X, a.Y + b.Y);
    public static Vector2I operator -(Vector2I a, Vector2I b) => new(a.X - b.X, a.Y - b.Y);
    public static Vector2I operator *(Vector2I a, Vector2I b) => new(a.X * b.X, a.Y * b.Y);
    public static Vector2I operator /(Vector2I a, Vector2I b) => new(a.X / b.X, a.Y / b.Y);
    public static Vector2I operator %(Vector2I a, Vector2I b) => new(a.X % b.X, a.Y % b.Y);
    public static Vector2I operator *(Vector2I a, int s) => new(a.X * s, a.Y * s);
    public static Vector2I operator /(Vector2I a, int s) => new(a.X / s, a.Y / s);
    public static Vector2I operator -(Vector2I a) => new(-a.X, -a.Y);
    public static bool operator ==(Vector2I a, Vector2I b) => a.X == b.X && a.Y == b.Y;
    public static bool operator !=(Vector2I a, Vector2I b) => !(a == b);
    public static explicit operator Vector2I(Vector2 v) => new((int)v.X, (int)v.Y);
    public override readonly bool Equals(object? o) => o is Vector2I v && this == v;
    public readonly bool Equals(Vector2I v) => this == v;
    public override readonly int GetHashCode() { var h = 17; h = h * 31 + X; h = h * 31 + Y; return h; }
    public override readonly string ToString() => $"({X}, {Y})";
    public readonly Vector2I Abs() => new(Math.Abs(X), Math.Abs(Y));
    public readonly Vector2I Clamp(Vector2I min, Vector2I max) => new(Math.Clamp(X, min.X, max.X), Math.Clamp(Y, min.Y, max.Y));
    public readonly float Length() => ((Vector2)this).Length();
    public readonly int LengthSquared() => X * X + Y * Y;
    public readonly float DistanceTo(Vector2I to) => (to - this).Length();
    /// <summary>Steps between two cells without diagonals.</summary>
    public readonly int StepsTo(Vector2I to) => Math.Abs(to.X - X) + Math.Abs(to.Y - Y);
}

/// <summary>Whole numbers, for grid cells.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct Vector3I : IEquatable<Vector3I>
{
    public int X, Y, Z;

    public Vector3I(int x, int y, int z) { X = x; Y = y; Z = z; }
    /// <summary>Rounds down.</summary>
    public Vector3I(Vector3 v) { X = Mathf.FloorToInt(v.X); Y = Mathf.FloorToInt(v.Y); Z = Mathf.FloorToInt(v.Z); }
    public static Vector3I Zero => default;
    public static Vector3I One => new(1, 1, 1);
    public static Vector3I operator +(Vector3I a, Vector3I b) => new(a.X + b.X, a.Y + b.Y, a.Z + b.Z);
    public static Vector3I operator -(Vector3I a, Vector3I b) => new(a.X - b.X, a.Y - b.Y, a.Z - b.Z);
    public static Vector3I operator *(Vector3I a, Vector3I b) => new(a.X * b.X, a.Y * b.Y, a.Z * b.Z);
    public static Vector3I operator /(Vector3I a, Vector3I b) => new(a.X / b.X, a.Y / b.Y, a.Z / b.Z);
    public static Vector3I operator %(Vector3I a, Vector3I b) => new(a.X % b.X, a.Y % b.Y, a.Z % b.Z);
    public static Vector3I operator *(Vector3I a, int s) => new(a.X * s, a.Y * s, a.Z * s);
    public static Vector3I operator /(Vector3I a, int s) => new(a.X / s, a.Y / s, a.Z / s);
    public static Vector3I operator -(Vector3I a) => new(-a.X, -a.Y, -a.Z);
    public static bool operator ==(Vector3I a, Vector3I b) => a.X == b.X && a.Y == b.Y && a.Z == b.Z;
    public static bool operator !=(Vector3I a, Vector3I b) => !(a == b);
    public static explicit operator Vector3I(Vector3 v) => new((int)v.X, (int)v.Y, (int)v.Z);
    public override readonly bool Equals(object? o) => o is Vector3I v && this == v;
    public readonly bool Equals(Vector3I v) => this == v;
    public override readonly int GetHashCode() { var h = 17; h = h * 31 + X; h = h * 31 + Y; h = h * 31 + Z; return h; }
    public override readonly string ToString() => $"({X}, {Y}, {Z})";
    public readonly Vector3I Abs() => new(Math.Abs(X), Math.Abs(Y), Math.Abs(Z));
    public readonly Vector3I Clamp(Vector3I min, Vector3I max) => new(Math.Clamp(X, min.X, max.X), Math.Clamp(Y, min.Y, max.Y), Math.Clamp(Z, min.Z, max.Z));
    public readonly float Length() => ((Vector3)this).Length();
    public readonly int LengthSquared() => X * X + Y * Y + Z * Z;
    public readonly float DistanceTo(Vector3I to) => (to - this).Length();
    /// <summary>Steps between two cells without diagonals.</summary>
    public readonly int StepsTo(Vector3I to) => Math.Abs(to.X - X) + Math.Abs(to.Y - Y) + Math.Abs(to.Z - Z);
}
