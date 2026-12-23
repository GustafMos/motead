using Mote;
using System.Collections.Generic;

/// <summary>Moves the sun and mixes sky, fog and light. `Time` runs from 0 (midnight) to 1.</summary>
public partial class DayNight : Node3D
{
    [Export(Min = 0, Max = 1)] public float Time = 0.35f;
    /// <summary>Seconds from one midnight to the next.</summary>
    [Export] public float DayLength = 540;
    public float Night { get; private set; }

    // time, sky top, horizon, ground, fog, light colour, light energy, ambient, fog density, exposure
    static readonly (float T, string Top, string Hor, string Gnd, string Fog, string Sun, float E, float Amb, float Den, float Exp)[] Keys =
    {
        (0.00f, "#0c1636", "#27406b", "#14202e", "#1f3458", "#8fb0ff", 0.75f, 0.85f, 0.006f, 1.15f),
        (0.21f, "#16264f", "#51638f", "#22303f", "#3f5179", "#8fb0ff", 0.55f, 0.85f, 0.007f, 1.10f),
        (0.255f, "#3c5a94", "#f2a57a", "#5a4a46", "#d99a80", "#ffb27a", 0.0f, 0.85f, 0.008f, 1.05f),
        (0.31f, "#4b8fcb", "#e9dcc4", "#7a6a52", "#e3c4a4", "#ffd19a", 2.4f, 0.62f, 0.0024f, 0.92f),
        (0.45f, "#3f8fd0", "#cfe6ea", "#7d7a60", "#c4dde2", "#fff0d2", 2.35f, 0.6f, 0.0018f, 0.86f),
        (0.62f, "#3f8fd0", "#d6e6e0", "#7d7a60", "#cbdfdc", "#ffedc8", 2.35f, 0.6f, 0.0018f, 0.86f),
        (0.70f, "#4a7ab8", "#ffc787", "#7a6048", "#f0bd8c", "#ffba70", 2.5f, 0.62f, 0.0024f, 0.92f),
        (0.745f, "#38467f", "#e59b7c", "#4e3a40", "#a97a72", "#ff8f5a", 0.0f, 0.85f, 0.007f, 1.05f),
        (0.80f, "#16264f", "#4d5c8c", "#22303f", "#37497a", "#8fb0ff", 0.6f, 0.85f, 0.006f, 1.12f),
        (1.00f, "#0c1636", "#27406b", "#14202e", "#1f3458", "#8fb0ff", 0.75f, 0.85f, 0.006f, 1.15f),
    };
    int _tick;

    public override void _Ready() => Apply();

    public override void _Process(double delta)
    {
        Time = Mathf.PosMod(Time + (float)delta / DayLength, 1);
        if (++_tick % 6 == 0) Apply();
    }

    void Apply()
    {
        var i = 0;
        while (i < Keys.Length - 2 && Time >= Keys[i + 1].T) i++;
        var (a, b) = (Keys[i], Keys[i + 1]);
        var k = Mathf.Clamp((Time - a.T) / (b.T - a.T), 0, 1);
        Color Mix(string x, string y) => new Color(x).Lerp(new Color(y), k);
        float Num(float x, float y) => Mathf.Lerp(x, y, k);
        var up = Mathf.Sin((Time - 0.25f) * Mathf.Tau);                 // height of the sun
        Night = Mathf.Clamp(-up * 4 + 0.3f, 0, 1);

        var sun = GetNode<DirectionalLight3D>("Sun");
        var day = Time is > 0.255f and < 0.745f;
        var phase = day ? (Time - 0.25f) * 2 : Mathf.PosMod(Time - 0.75f, 1) * 2;
        // low enough at noon for long shadows
        sun.RotationDegrees = new Vector3(-10 - 42 * Mathf.Sin(phase * Mathf.Pi), 75 - 150 * phase, 0);
        sun.LightColor = Mix(a.Sun, b.Sun);
        sun.LightEnergy = Num(a.E, b.E);

        GetNode<WorldEnvironment>("Env").Environment = new Dictionary<string, Variant>
        {
            ["background"] = "gradient",
            ["sky_top"] = Mix(a.Top, b.Top), ["sky_horizon"] = Mix(a.Hor, b.Hor), ["ground_color"] = Mix(a.Gnd, b.Gnd),
            ["ambient_energy"] = Num(a.Amb, b.Amb),
            ["fog_enabled"] = true, ["fog_color"] = Mix(a.Fog, b.Fog), ["fog_density"] = Num(a.Den, b.Den),
            ["fog_height"] = 1.5f, ["fog_height_density"] = 0.004f,
            ["tonemap"] = "aces", ["exposure"] = Num(a.Exp, b.Exp),
            ["bloom_intensity"] = 0.18f, ["bloom_threshold"] = 1.0f,
            ["vignette"] = 0.28f, ["ssao_intensity"] = 0.5f, ["contrast"] = 1.04f, ["saturation"] = 0.96f,
        };
    }
}
