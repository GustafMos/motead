using Mote;

/// <summary>Second court, lower part: a cracked wall that only the boulder can break.</summary>
public partial class BoulderCourt : Node3D
{
    public bool Solved;

    public void OnHit(Node3D body)
    {
        if (Solved || body is not Boulder b || !b.Rolling || b.LinearVelocity.Length() < 2) return;
        Solved = true;
        b.Break();
        var wall = GetNode<StaticBody3D>("Cracked");
        // the blocks fly apart as bodies of their own
        foreach (var m in wall.GetChildren<MeshInstance3D>())
        {
            if (!m.Name.StartsWith("Block")) continue;
            var r = new RigidBody3D { Mass = 6, CollisionLayer = 0, CollisionMask = 1 };
            r.AddChild(new CollisionShape3D { Size = m.Size * 0.8f });
            AddChild(r);
            r.GlobalPosition = m.GlobalPosition;
            m.Reparent(r);
            r.LinearVelocity = new((float)GD.RandRange(-3.0, 3.0), (float)GD.RandRange(1.0, 5.0), (float)GD.RandRange(2.0, 6.0));
            r.AngularVelocity = new((float)GD.RandRange(-6.0, 6.0), (float)GD.RandRange(-6.0, 6.0), (float)GD.RandRange(-6.0, 6.0));
            r.Tween("scale", Vector3.One * 0.02f, 0.8, Ease.InQuad, 2.2, "tree_exiting");
            r.After(3.1, r.QueueFree);
        }
        wall.QueueFree();
        GetNode<Particles3D>("Burst").Restart();
        Audio.PlayOnce("explosion", 0, 0.7, "SFX");
        GetTree().GetFirstNodeInGroup<CameraRig>("camera_rig")!.Camera.Shake(0.5f, 2.5f);
        Game.Of(this).Solved("boulder", GlobalPosition);
    }
}
