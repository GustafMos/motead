using System;
using System.Collections.Generic;
using Mote.Interop;

namespace Mote;

// Godot conveniences on top of the generated classes.

/// <summary>What a moving character touched.</summary>
public abstract class KinematicCollision<TVector>
{
    readonly Variant _v;
    private protected KinematicCollision(Variant v) => _v = v;
    /// <summary>The body that was hit.</summary>
    public Node? GetCollider() => _v["collider"].AsNode();
    public TVector GetPosition() => _v["position"].To<TVector>();
    /// <summary>Direction of the surface.</summary>
    public TVector GetNormal() => _v["normal"].To<TVector>();
    /// <summary>Motion that was left when the obstacle was hit.</summary>
    public TVector GetRemainder() => _v["remainder"].IsNil ? default! : _v["remainder"].To<TVector>();
}
public sealed class KinematicCollision2D : KinematicCollision<Vector2> { internal KinematicCollision2D(Variant v) : base(v) { } }
public sealed class KinematicCollision3D : KinematicCollision<Vector3> { internal KinematicCollision3D(Variant v) : base(v) { } }

/// <summary>First thing on a line: what, where, the direction of its surface, and how far from the start.</summary>
public readonly record struct RayHit2D(Node2D Collider, Vector2 Position, Vector2 Normal, float Distance)
{
    internal static RayHit2D? Read(Variant v) => v.IsNil ? null : new(v["collider"].To<Node2D>(), v["position"].To<Vector2>(), v["normal"].To<Vector2>(), v["distance"].AsSingle());
}
/// <inheritdoc cref="RayHit2D"/>
public readonly record struct RayHit3D(Node3D Collider, Vector3 Position, Vector3 Normal, float Distance)
{
    internal static RayHit3D? Read(Variant v) => v.IsNil ? null : new(v["collider"].To<Node3D>(), v["position"].To<Vector3>(), v["normal"].To<Vector3>(), v["distance"].AsSingle());
}
public static partial class Physics2D
{
    /// <summary><c>if (Physics2D.Raycast(from, to, exclude: [this]) is { } hit) ...</c></summary>
    public static RayHit2D? Raycast(Vector2 from, Vector2 to, uint mask = uint.MaxValue, IEnumerable<Node>? exclude = null, bool areas = false)
    {
        using var c = new Call("physics2d.raycast"u8, 5);
        c.Add(from); c.Add(to); c.Add(mask); c.Add(Variant.FromList(exclude)); c.Add(areas);
        return RayHit2D.Read(c.Run());
    }
}
public static partial class Physics3D
{
    /// <summary><c>if (Physics3D.Raycast(from, to, exclude: [this]) is { } hit) ...</c></summary>
    public static RayHit3D? Raycast(Vector3 from, Vector3 to, uint mask = uint.MaxValue, IEnumerable<Node>? exclude = null, bool areas = false)
    {
        using var c = new Call("physics3d.raycast"u8, 5);
        c.Add(from); c.Add(to); c.Add(mask); c.Add(Variant.FromList(exclude)); c.Add(areas);
        return RayHit3D.Read(c.Run());
    }
    /// <summary>First body that a moving sphere meets; <c>Distance</c> is how far it moves freely.</summary>
    public static RayHit3D? ShapeCast(Vector3 from, Vector3 to, double radius, uint mask = uint.MaxValue, IEnumerable<Node>? exclude = null)
    {
        using var c = new Call("physics3d.shape_cast"u8, 5);
        c.Add(from); c.Add(to); c.Add(radius); c.Add(mask); c.Add(Variant.FromList(exclude));
        return RayHit3D.Read(c.Run());
    }
}

public partial class Node2D
{
    /// <summary>Position, rotation and scale in the world.</summary>
    public unsafe Transform2D GlobalTransform
    {
        get
        {
            using var b = Buf.Rent();
            b.Raw(_id);
            Native.Call(EngineOp.Xform, b, this);
            return b.Get<Transform2D>();
        }
        set
        {
            using var b = Buf.Rent();
            b.Raw(_id);
            b.Raw(value);
            Native.Call(EngineOp.SetXform, b, this);
        }
    }
    public Transform2D Transform
    {
        get { var t = new Transform2D(Rotation, Position); return new(t.X * Scale.X, t.Y * Scale.Y, t.Origin); }
        set { Position = value.Origin; Rotation = value.Rotation; Scale = value.Scale; }
    }
    public void Translate(Vector2 offset) => Position += offset;
    /// <summary>Turn by an angle in radians.</summary>
    public void Rotate(float angle) => Rotation += angle;
    /// <summary>Mouse position in the 2D world, seen through the active camera.</summary>
    public Vector2 GetGlobalMousePosition()
    {
        using var b = Buf.Rent();
        Native.Call(EngineOp.MouseWorld, b);
        return b.Get<Vector2>();
    }
    public Vector2 GetLocalMousePosition() => ToLocal(GetGlobalMousePosition());
    /// <summary>The window in UI pixels, from (0, 0).</summary>
    public Rect2 GetViewportRect() => GetViewport().GetVisibleRect();
}

public partial class Node3D
{
    /// <summary>Position, rotation and scale in the world. Forward is <c>-GlobalTransform.Basis.Z</c>.</summary>
    public unsafe Transform3D GlobalTransform
    {
        get
        {
            using var b = Buf.Rent();
            b.Raw(_id);
            Native.Call(EngineOp.Xform, b, this);
            Vector3 V() { var v = b.Get<Vector3>(); b.Take(4); return v; }
            return new(new Basis(V(), V(), V()), V());
        }
        set
        {
            using var b = Buf.Rent();
            b.Raw(_id);
            void V(Vector3 v, float w) { b.Raw(v); b.Raw(w); }
            V(value.Basis.X, 0); V(value.Basis.Y, 0); V(value.Basis.Z, 0); V(value.Origin, 1);
            Native.Call(EngineOp.SetXform, b, this);
        }
    }
    public Transform3D Transform
    {
        get => new(Basis, Position);
        set { Position = value.Origin; Basis = value.Basis; }
    }
    public Basis Basis
    {
        get { var b = new Basis(Quaternion); var s = Scale; return new(b.X * s.X, b.Y * s.Y, b.Z * s.Z); }
        set { Quaternion = value.GetRotationQuaternion(); Scale = value.Scale; }
    }
    /// <summary>Move along the node's own axes.</summary>
    public void Translate(Vector3 offset) => Position += Basis * offset;
    public void RotateX(float angle) => Quaternion = (new Quaternion(Vector3.Right, angle) * Quaternion).Normalized();
    public void RotateZ(float angle) => Quaternion = (new Quaternion(Vector3.Back, angle) * Quaternion).Normalized();
}

public partial class CharacterBody2D
{
    /// <summary>Gravity of the world, without the effect of areas.</summary>
    public Vector2 GetGravity() => Physics2D.GetGravity();
    public bool IsOnFloor() => OnFloor;
    public bool IsOnWall() => OnWall;
    public bool IsOnCeiling() => OnCeiling;
    public Vector2 GetFloorNormal() => FloorNormal;
    public Vector2 GetWallNormal() => WallNormal;
    /// <summary>Move until something is touched; null when the way was free.</summary>
    public KinematicCollision2D? MoveAndCollide(Vector2 motion)
    {
        using var c = new Call(this, "move_and_collide"u8, 1);
        c.Add(motion);
        var v = c.Run();
        return v.IsNil ? null : new(v);
    }
    /// <summary>What the last <see cref="MoveAndSlide"/> touched.</summary>
    public List<KinematicCollision2D> GetSlideCollisions() => Get("slide_collisions").AsList().ConvertAll(v => new KinematicCollision2D(v));
    public int GetSlideCollisionCount() => Get("slide_collisions").AsList().Count;
    public KinematicCollision2D GetSlideCollision(int i) => GetSlideCollisions()[i];
}

public partial class CharacterBody3D
{
    /// <summary>Gravity of the world, without the effect of areas.</summary>
    public Vector3 GetGravity() => Physics3D.GetGravity();
    public bool IsOnFloor() => OnFloor;
    public bool IsOnWall() => OnWall;
    public bool IsOnCeiling() => OnCeiling;
    public Vector3 GetFloorNormal() => FloorNormal;
    public Vector3 GetWallNormal() => WallNormal;
    /// <summary>Move until something is touched; null when the way was free.</summary>
    public KinematicCollision3D? MoveAndCollide(Vector3 motion)
    {
        using var c = new Call(this, "move_and_collide"u8, 1);
        c.Add(motion);
        var v = c.Run();
        return v.IsNil ? null : new(v);
    }
    /// <summary>What the last <see cref="MoveAndSlide"/> touched.</summary>
    public List<KinematicCollision3D> GetSlideCollisions() => Get("slide_collisions").AsList().ConvertAll(v => new KinematicCollision3D(v));
    public int GetSlideCollisionCount() => Get("slide_collisions").AsList().Count;
    public KinematicCollision3D GetSlideCollision(int i) => GetSlideCollisions()[i];
}

public partial class RayCast2D
{
    public bool IsColliding() => Colliding;
    public Node? GetCollider() => Collider;
    public Vector2 GetCollisionPoint() => CollisionPoint;
    public Vector2 GetCollisionNormal() => CollisionNormal;
}
public partial class RayCast3D
{
    public bool IsColliding() => Colliding;
    public Node? GetCollider() => Collider;
    public Vector3 GetCollisionPoint() => CollisionPoint;
    public Vector3 GetCollisionNormal() => CollisionNormal;
}
public partial class Timer
{
    public bool IsStopped() => !Running;
}
