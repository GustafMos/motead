using System;

namespace Mote;

/// <summary>
/// Maths with the same results on every platform. Sin, Exp and friends are computed here in
/// plain double arithmetic, because the ones in <see cref="Math"/> and <see cref="MathF"/>
/// come from the operating system and differ in the last digits, which would break replays.
/// </summary>
public static class Mathf
{
    public const float Pi = MathF.PI;
    public const float Tau = MathF.Tau;
    public const float E = MathF.E;
    public const float Sqrt2 = 1.4142135623730951f;
    public const float Inf = float.PositiveInfinity;
    public const float NaN = float.NaN;
    public const float Epsilon = 1e-6f;

    public static float Abs(float x) => MathF.Abs(x);
    public static double Abs(double x) => Math.Abs(x);
    public static int Abs(int x) => Math.Abs(x);
    public static int Sign(float x) => x > 0 ? 1 : x < 0 ? -1 : 0;
    public static int Sign(int x) => Math.Sign(x);
    public static float Min(float a, float b) => MathF.Min(a, b);
    public static double Min(double a, double b) => Math.Min(a, b);
    public static int Min(int a, int b) => Math.Min(a, b);
    public static float Max(float a, float b) => MathF.Max(a, b);
    public static double Max(double a, double b) => Math.Max(a, b);
    public static int Max(int a, int b) => Math.Max(a, b);
    public static float Clamp(float x, float min, float max) => x < min ? min : x > max ? max : x;
    public static double Clamp(double x, double min, double max) => x < min ? min : x > max ? max : x;
    public static int Clamp(int x, int min, int max) => x < min ? min : x > max ? max : x;
    public static float Floor(float x) => MathF.Floor(x);
    public static float Ceil(float x) => MathF.Ceiling(x);
    /// <summary>Round halves away from zero.</summary>
    public static float Round(float x) => MathF.Round(x, MidpointRounding.AwayFromZero);
    public static int FloorToInt(float x) => (int)MathF.Floor(x);
    public static int CeilToInt(float x) => (int)MathF.Ceiling(x);
    public static int RoundToInt(float x) => (int)Round(x);
    public static float Sqrt(float x) => MathF.Sqrt(x);
    public static float Lerp(float from, float to, float weight) => from + (to - from) * weight;
    public static double Lerp(double from, double to, double weight) => from + (to - from) * weight;
    public static float InverseLerp(float from, float to, float x) => (x - from) / (to - from);
    public static float Remap(float x, float inFrom, float inTo, float outFrom, float outTo) => Lerp(outFrom, outTo, InverseLerp(inFrom, inTo, x));
    /// <summary>Move towards a value by at most <paramref name="delta"/>.</summary>
    public static float MoveToward(float from, float to, float delta) => Abs(to - from) <= delta ? to : from + Sign(to - from) * delta;
    public static double MoveToward(double from, double to, double delta) => Abs(to - from) <= delta ? to : from + Math.Sign(to - from) * delta;
    public static float SmoothStep(float from, float to, float x)
    {
        var t = Clamp((x - from) / (to - from), 0f, 1f);
        return t * t * (3f - 2f * t);
    }
    /// <summary>Remainder with the sign of <paramref name="b"/>: PosMod(-1, 3) is 2.</summary>
    public static float PosMod(float a, float b) { var c = a % b; return (c < 0 && b > 0) || (c > 0 && b < 0) ? c + b : c; }
    public static int PosMod(int a, int b) { var c = a % b; return (c < 0 && b > 0) || (c > 0 && b < 0) ? c + b : c; }
    public static float Wrap(float x, float min, float max) => max - min == 0 ? min : min + PosMod(x - min, max - min);
    public static int Wrap(int x, int min, int max) => max == min ? min : min + PosMod(x - min, max - min);
    public static float PingPong(float x, float length) => length == 0 ? 0 : Abs(PosMod(x - length, length * 2) - length);
    public static float Snapped(float x, float step) => step == 0 ? x : Floor(x / step + 0.5f) * step;
    public static float DegToRad(float deg) => deg * (Pi / 180f);
    public static float RadToDeg(float rad) => rad * (180f / Pi);
    public static bool IsEqualApprox(float a, float b) => a == b || Abs(a - b) < Max(Epsilon * Abs(a), Epsilon);
    public static bool IsZeroApprox(float x) => Abs(x) < Epsilon;
    public static bool IsFinite(float x) => float.IsFinite(x);
    /// <summary>Shortest turn between two angles.</summary>
    public static float AngleDifference(float from, float to) { var d = (to - from) % Tau; return 2f * d % Tau - d; }
    public static float LerpAngle(float from, float to, float weight) => from + AngleDifference(from, to) * weight;
    public static float RotateToward(float from, float to, float delta)
    {
        var d = AngleDifference(from, to);
        return Abs(d) <= delta ? to : from + Sign(d) * delta;
    }
    public static float DbToLinear(float db) => Exp(db * 0.11512925464970228f);
    public static float LinearToDb(float x) => Log(x) * 8.685889638065037f;

    // ------------------------------------------------ same bits everywhere

    static double Reduce(double x, out int quadrant)
    {
        if (!double.IsFinite(x)) { quadrant = 0; return double.NaN; }
        // Two-part pi/2 keeps float precision up to about 1e8; beyond that, angles mean nothing.
        var n = Math.Round(x * 0.6366197723675814);
        quadrant = (int)((long)n & 3);
        return x - n * 1.5707963109016418 - n * 1.5893254773528196e-8;
    }
    static double KSin(double x)
    {
        var z = x * x;
        return x + x * z * (-0.166666666416265235595 + z * (0.0083333293858894631756 + z * (-0.000198393348360966317347 + z * 0.0000027183114939898219064)));
    }
    static double KCos(double x)
    {
        var z = x * x;
        return 1 + z * (-0.499999997251031003120 + z * (0.0416666233237390631894 + z * (-0.00138867637746099294692 + z * 0.0000243904487962774090654)));
    }
    public static float Sin(float x)
    {
        var r = Reduce(x, out var q);
        return (float)(q switch { 0 => KSin(r), 1 => KCos(r), 2 => -KSin(r), _ => -KCos(r) });
    }
    public static float Cos(float x)
    {
        var r = Reduce(x, out var q);
        return (float)(q switch { 0 => KCos(r), 1 => -KSin(r), 2 => -KCos(r), _ => KSin(r) });
    }
    public static (float Sin, float Cos) SinCos(float x) => (Sin(x), Cos(x));
    public static float Tan(float x)
    {
        var r = Reduce(x, out var q);
        return (float)((q & 1) == 0 ? KSin(r) / KCos(r) : -KCos(r) / KSin(r));
    }
    static double AtanD(double x)
    {
        if (double.IsNaN(x)) return x;
        var a = Math.Abs(x);
        double add = 0;
        if (a > 1) { a = -1 / a; add = Math.PI / 2; }
        // Turn by pi/8 twice at most, so the series converges quickly.
        const double t = 0.41421356237309503;
        if (a > 0.2) { a = (a - t) / (1 + a * t); add += Math.PI / 8; }
        else if (a < -0.2) { a = (a + t) / (1 - a * t); add -= Math.PI / 8; }
        var z = a * a;
        double s = 0;
        for (var i = 21; i >= 1; i -= 2) s = 1.0 / i - z * s;
        var r = add + a * s;
        return x < 0 ? -r : r;
    }
    public static float Atan(float x) => (float)AtanD(x);
    /// <summary>Angle of the vector (x, y).</summary>
    public static float Atan2(float y, float x)
    {
        if (x == 0 && y == 0) return 0;
        if (x == 0) return y > 0 ? Pi / 2 : -Pi / 2;
        var r = float.IsInfinity(x) && float.IsInfinity(y) ? AtanD(Sign(y) * Sign(x)) : AtanD((double)y / x);
        return (float)(x > 0 ? r : y >= 0 ? r + Math.PI : r - Math.PI);
    }
    /// <summary>Values outside -1..1 are clamped.</summary>
    public static float Asin(float x) { double c = Clamp(x, -1f, 1f); return Math.Abs(c) == 1 ? (float)(c * (Math.PI / 2)) : (float)AtanD(c / Math.Sqrt((1 - c) * (1 + c))); }
    /// <summary>Values outside -1..1 are clamped.</summary>
    public static float Acos(float x) => (float)(Math.PI / 2 - AsinD(Clamp(x, -1f, 1f)));
    static double AsinD(double c) => Math.Abs(c) == 1 ? c * (Math.PI / 2) : AtanD(c / Math.Sqrt((1 - c) * (1 + c)));

    static double ExpD(double x)
    {
        if (double.IsNaN(x)) return x;
        if (x > 709) return double.PositiveInfinity;
        if (x < -745) return 0;
        var k = Math.Round(x * 1.4426950408889634);
        var r = x - k * 0.6931471803691238 - k * 1.9082149292705877e-10;
        double s = 1;
        for (var i = 13; i >= 1; i--) s = 1 + s * r / i;
        return Math.ScaleB(s, (int)k);
    }
    static double LogD(double x)
    {
        if (x < 0 || double.IsNaN(x)) return double.NaN;
        if (x == 0) return double.NegativeInfinity;
        if (double.IsInfinity(x)) return x;
        var k = Math.ILogB(x);
        var m = Math.ScaleB(x, -k);
        if (m > Sqrt2) { m /= 2; k++; }
        var f = (m - 1) / (m + 1);
        var z = f * f;
        double s = 0;
        for (var i = 21; i >= 1; i -= 2) s = 1.0 / i + z * s;
        return k * 0.6931471805599453 + 2 * f * s;
    }
    public static float Exp(float x) => (float)ExpD(x);
    public static float Log(float x) => (float)LogD(x);
    public static float Pow(float x, float y)
    {
        if (y == 0 || x == 1) return 1;
        if (x == 0) return y > 0 ? 0 : Inf;
        if (y == 2) return x * x;
        var whole = y == MathF.Floor(y);
        if (x < 0 && !whole) return NaN;
        var r = (float)ExpD(y * LogD(Math.Abs(x)));
        return x < 0 && y % 2 != 0 ? -r : r;
    }
    /// <summary>
    /// Share of the way to go this tick for smooth following at any tick rate:
    /// <c>pos = pos.Lerp(target, Mathf.Damp(10, delta))</c>.
    /// </summary>
    public static float Damp(float speed, double delta) => (float)(1 - ExpD(-speed * delta));
}
