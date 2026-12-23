using Mote;

/// <summary>Adaptive music: calm walking, a pulse while moving, danger near foes or with little oil, warmth at lamps, and the chase.</summary>
public partial class Music : Node
{
    float _moving;

    public override void _Process(double delta)
    {
        var dt = (float)delta;
        var level = Level.Of(this);
        var player = level.Player;
        _moving = Mathf.MoveToward(_moving, Mathf.Abs(player.Velocity.X) > 40 ? 1 : 0, dt * (_moving < 1 ? 0.5f : 0.2f));
        var chase = level.Chase;
        var danger = Mathf.Max(level.Danger, player.Oil < 25 ? 1 - player.Oil / 40 : 0) * (1 - chase);
        float lamp = 0;
        foreach (var l in GetTree().GetNodesInGroup<Lamp>("lamps"))
            if (l.Lit) lamp = Mathf.Max(lamp, 1 - l.GlobalPosition.DistanceTo(player.Position) / 330);
        var quiet = player.Dead ? 0.15f : 1;
        Fade("Calm", (1 - chase) * (1 - danger * 0.45f) * quiet, dt);
        Fade("Steps", _moving * (1 - chase) * 0.9f * quiet, dt);
        Fade("Danger", danger * quiet, dt);
        Fade("Chase", chase * quiet, dt * 2);
        Fade("Lamp", Mathf.Max(0, lamp) * (1 - chase) * quiet, dt);
    }

    void Fade(string layer, float share, float dt)
    {
        var p = GetNode<AudioStreamPlayer>(layer);
        var now = Mathf.DbToLinear(p.VolumeDb);
        p.VolumeDb = Mathf.LinearToDb(Mathf.Max(0.001f, Mathf.MoveToward(now, share, dt * 1.4f)));
    }
}
