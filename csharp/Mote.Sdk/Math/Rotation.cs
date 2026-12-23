using System;
using System.Runtime.InteropServices;

namespace Mote;

/// <summary>Rotation in 3D.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct Quaternion : IEquatable<Quaternion>
{
    public float X, Y, Z, W;

    public Quaternion(float x, float y, float z, float w) { X = x; Y = y; Z = z; W = w; }
    /// <summary>Turn around an axis of length 1 by an angle in radians.</summary>
    public Quaternion(Vector3 axis, float angle)
    {
        var (s, c) = Mathf.SinCos(angle / 2);
        X = axis.X * s; Y = axis.Y * s; Z = axis.Z * s; W = c;
    }
    /// <summary>Shortest turn from one direction to another.</summary>
    public Quaternion(Vector3 from, Vector3 to)
    {
        from = from.Normalized();
        to = to.Normalized();
        var d = from.Dot(to);
        if (d < -0.999999f)
        {
            var axis = Mathf.Abs(from.X) < 0.9f ? Vector3.Right.Cross(from) : Vector3.Up.Cross(from);
            this = new Quaternion(axis.Normalized(), Mathf.Pi);
            return;
        }
        var c = from.Cross(to);
        this = new Quaternion(c.X, c.Y, c.Z, 1 + d).Normalized();
    }
    public static Quaternion Identity => new(0, 0, 0, 1);
    /// <summary>From rotations around x, y and z in radians, applied in YXZ order.</summary>
    public static Quaternion FromEuler(Vector3 e) =>
        new Quaternion(Vector3.Up, e.Y) * new Quaternion(Vector3.Right, e.X) * new Quaternion(new Vector3(0, 0, 1), e.Z);
    public readonly Vector3 GetEuler() => new Basis(this).GetEuler();

    public static Quaternion operator *(Quaternion a, Quaternion b) => new(
        a.W * b.X + a.X * b.W + a.Y * b.Z - a.Z * b.Y,
        a.W * b.Y - a.X * b.Z + a.Y * b.W + a.Z * b.X,
        a.W * b.Z + a.X * b.Y - a.Y * b.X + a.Z * b.W,
        a.W * b.W - a.X * b.X - a.Y * b.Y - a.Z * b.Z);
    public static Vector3 operator *(Quaternion q, Vector3 v)
    {
        var u = new Vector3(q.X, q.Y, q.Z);
        var t = u.Cross(v) * 2;
        return v + t * q.W + u.Cross(t);
    }
    public static bool operator ==(Quaternion a, Quaternion b) => a.X == b.X && a.Y == b.Y && a.Z == b.Z && a.W == b.W;
    public static bool operator !=(Quaternion a, Quaternion b) => !(a == b);
    public readonly float Dot(Quaternion b) => X * b.X + Y * b.Y + Z * b.Z + W * b.W;
    public readonly float Length() => MathF.Sqrt(Dot(this));
    public readonly Quaternion Normalized() { var l = Length(); return l > 0 ? new(X / l, Y / l, Z / l, W / l) : Identity; }
    public readonly Quaternion Inverse() => new(-X, -Y, -Z, W);
    public readonly float AngleTo(Quaternion to) => 2 * Mathf.Acos(Mathf.Min(1, Mathf.Abs(Dot(to))));
    /// <summary>Blend along the shortest way at constant speed.</summary>
    public readonly Quaternion Slerp(Quaternion to, float weight)
    {
        var d = Dot(to);
        if (d < 0) { to = new(-to.X, -to.Y, -to.Z, -to.W); d = -d; }
        float a = 1 - weight, b = weight;
        if (d < 0.9995f)
        {
            var angle = Mathf.Acos(d);
            var s = Mathf.Sin(angle);
            a = Mathf.Sin(a * angle) / s;
            b = Mathf.Sin(b * angle) / s;
        }
        return new Quaternion(X * a + to.X * b, Y * a + to.Y * b, Z * a + to.Z * b, W * a + to.W * b).Normalized();
    }
    public override readonly bool Equals(object? o) => o is Quaternion q && this == q;
    public readonly bool Equals(Quaternion q) => this == q;
    public override readonly int GetHashCode() => new Vector4(X, Y, Z, W).GetHashCode();
    public override readonly string ToString() => $"({X}, {Y}, {Z}, {W})";
}

/// <summary>Rotation and scale in 3D as three axes. <c>-basis.Z</c> is forward.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct Basis
{
    public Vector3 X, Y, Z;

    public Basis(Vector3 x, Vector3 y, Vector3 z) { X = x; Y = y; Z = z; }
    public Basis(Quaternion q) { X = q * new Vector3(1, 0, 0); Y = q * new Vector3(0, 1, 0); Z = q * new Vector3(0, 0, 1); }
    public Basis(Vector3 axis, float angle) : this(new Quaternion(axis, angle)) { }
    public static Basis Identity => new(new(1, 0, 0), new(0, 1, 0), new(0, 0, 1));
    public static Basis FromEuler(Vector3 e) => new(Quaternion.FromEuler(e));
    /// <summary>Basis whose -z points along <paramref name="direction"/>.</summary>
    public static Basis LookingAt(Vector3 direction, Vector3? up = null)
    {
        var z = -direction.Normalized();
        var u = up ?? Vector3.Up;
        if (u.Cross(z).LengthSquared() < 1e-6f) u = Mathf.Abs(z.X) < 0.9f ? Vector3.Right : Vector3.Back;
        var x = u.Cross(z).Normalized();
        return new(x, z.Cross(x), z);
    }
    public static Vector3 operator *(Basis b, Vector3 v) => b.X * v.X + b.Y * v.Y + b.Z * v.Z;
    public static Basis operator *(Basis a, Basis b) => new(a * b.X, a * b.Y, a * b.Z);
    public readonly Vector3 Scale => new(X.Length(), Y.Length(), Z.Length());
    public readonly Basis Scaled(Vector3 s) => new(X * s, Y * s, Z * s);
    public readonly Basis Rotated(Vector3 axis, float angle) => new Basis(axis, angle) * this;
    /// <summary>Axes at right angles with length 1.</summary>
    public readonly Basis Orthonormalized()
    {
        var x = X.Normalized();
        var y = (Y - x * x.Dot(Y)).Normalized();
        return new(x, y, x.Cross(y));
    }
    public readonly Basis Transposed() => new(new(X.X, Y.X, Z.X), new(X.Y, Y.Y, Z.Y), new(X.Z, Y.Z, Z.Z));
    public readonly float Determinant() => X.Dot(Y.Cross(Z));
    public readonly Basis Inverse()
    {
        var d = 1 / Determinant();
        return new Basis(Y.Cross(Z) * d, Z.Cross(X) * d, X.Cross(Y) * d).Transposed();
    }
    public readonly Quaternion GetRotationQuaternion()
    {
        var b = Orthonormalized();
        var t = b.X.X + b.Y.Y + b.Z.Z;
        if (t > 0)
        {
            var s = MathF.Sqrt(t + 1) * 2;
            return new Quaternion((b.Y.Z - b.Z.Y) / s, (b.Z.X - b.X.Z) / s, (b.X.Y - b.Y.X) / s, s / 4).Normalized();
        }
        if (b.X.X > b.Y.Y && b.X.X > b.Z.Z)
        {
            var s = MathF.Sqrt(1 + b.X.X - b.Y.Y - b.Z.Z) * 2;
            return new Quaternion(s / 4, (b.Y.X + b.X.Y) / s, (b.Z.X + b.X.Z) / s, (b.Y.Z - b.Z.Y) / s).Normalized();
        }
        if (b.Y.Y > b.Z.Z)
        {
            var s = MathF.Sqrt(1 + b.Y.Y - b.X.X - b.Z.Z) * 2;
            return new Quaternion((b.Y.X + b.X.Y) / s, s / 4, (b.Z.Y + b.Y.Z) / s, (b.Z.X - b.X.Z) / s).Normalized();
        }
        else
        {
            var s = MathF.Sqrt(1 + b.Z.Z - b.X.X - b.Y.Y) * 2;
            return new Quaternion((b.Z.X + b.X.Z) / s, (b.Z.Y + b.Y.Z) / s, s / 4, (b.X.Y - b.Y.X) / s).Normalized();
        }
    }
    /// <summary>Rotation around x, y and z in radians, for YXZ order.</summary>
    public readonly Vector3 GetEuler()
    {
        var b = Orthonormalized();
        var sx = -b.Z.Y;
        return Mathf.Abs(sx) < 0.99999f
            ? new(Mathf.Asin(sx), Mathf.Atan2(b.Z.X, b.Z.Z), Mathf.Atan2(b.X.Y, b.Y.Y))
            : new(Mathf.Sign(sx) * Mathf.Pi / 2, Mathf.Atan2(-b.X.Z, b.X.X), 0);
    }
    public override readonly string ToString() => $"[X: {X}, Y: {Y}, Z: {Z}]";
}

/// <summary>Position, rotation and scale in 3D.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct Transform3D
{
    public Basis Basis;
    public Vector3 Origin;

    public Transform3D(Basis basis, Vector3 origin) { Basis = basis; Origin = origin; }
    public static Transform3D Identity => new(Basis.Identity, default);
    public static Vector3 operator *(Transform3D t, Vector3 v) => t.Basis * v + t.Origin;
    public static Transform3D operator *(Transform3D a, Transform3D b) => new(a.Basis * b.Basis, a * b.Origin);
    public readonly Transform3D AffineInverse() { var i = Basis.Inverse(); return new(i, -(i * Origin)); }
    public readonly Transform3D LookingAt(Vector3 target, Vector3? up = null) => new(Basis.LookingAt(target - Origin, up), Origin);
    public readonly Transform3D Translated(Vector3 offset) => new(Basis, Origin + offset);
    public override readonly string ToString() => $"[{Basis}, Origin: {Origin}]";
}

/// <summary>Position, rotation and scale in 2D as two axes and an origin.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct Transform2D
{
    public Vector2 X, Y, Origin;

    public Transform2D(Vector2 x, Vector2 y, Vector2 origin) { X = x; Y = y; Origin = origin; }
    public Transform2D(float rotation, Vector2 origin)
    {
        var (s, c) = Mathf.SinCos(rotation);
        X = new(c, s); Y = new(-s, c); Origin = origin;
    }
    public static Transform2D Identity => new(new(1, 0), new(0, 1), default);
    public readonly float Rotation => X.Angle();
    public readonly Vector2 Scale => new(X.Length(), Y.Length() * Mathf.Sign(X.Cross(Y)));
    public static Vector2 operator *(Transform2D t, Vector2 v) => t.X * v.X + t.Y * v.Y + t.Origin;
    public static Transform2D operator *(Transform2D a, Transform2D b) => new(a.BasisXform(b.X), a.BasisXform(b.Y), a * b.Origin);
    /// <summary>Turn and scale a direction, without moving it.</summary>
    public readonly Vector2 BasisXform(Vector2 v) => X * v.X + Y * v.Y;
    public readonly Transform2D AffineInverse()
    {
        var d = 1 / X.Cross(Y);
        var i = new Transform2D(new(Y.Y * d, -X.Y * d), new(-Y.X * d, X.X * d), default);
        i.Origin = -i.BasisXform(Origin);
        return i;
    }
    public override readonly string ToString() => $"[X: {X}, Y: {Y}, Origin: {Origin}]";
}
