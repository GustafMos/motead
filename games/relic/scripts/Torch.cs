using Mote;

/// <summary>Flickers, and burns brighter at night.</summary>
public partial class Torch : Node3D
{
    float _t, _seed, _energy, _day;
    OmniLight3D _light = null!;
    DayNight? _sky;

    public override void _Ready()
    {
        _light = GetNode<OmniLight3D>("Light");
        _energy = _light.LightEnergy;
        _seed = GlobalPosition.X * 1.7f + GlobalPosition.Z;
        _sky = GetTree().GetFirstNodeInGroup<DayNight>("sky");
    }

    public override void _Process(double delta)
    {
        _t += (float)delta;
        _day = _sky?.Night ?? 0;
        var flicker = 0.86f + 0.1f * Mathf.Sin(_t * 11 + _seed) + 0.07f * Mathf.Sin(_t * 23.7f + _seed * 2);
        _light.LightEnergy = _energy * flicker * Mathf.Lerp(0.6f, 1.8f, _day);
    }
}
