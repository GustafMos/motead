namespace Mote;

/// <summary>CSS color names that the engine knows.</summary>
public static class Colors
{
    public static readonly Color Transparent = new("#00000000");
    public static readonly Color White = new("#ffffff");
    public static readonly Color Black = new("#000000");
    public static readonly Color Red = new("#ff0000");
    public static readonly Color Green = new("#008000");
    public static readonly Color Lime = new("#00ff00");
    public static readonly Color Blue = new("#0000ff");
    public static readonly Color Yellow = new("#ffff00");
    public static readonly Color Cyan = new("#00ffff");
    public static readonly Color Aqua = new("#00ffff");
    public static readonly Color Magenta = new("#ff00ff");
    public static readonly Color Fuchsia = new("#ff00ff");
    public static readonly Color Orange = new("#ffa500");
    public static readonly Color Purple = new("#800080");
    public static readonly Color Pink = new("#ffc0cb");
    public static readonly Color Gray = new("#808080");
    public static readonly Color Grey = new("#808080");
    public static readonly Color Silver = new("#c0c0c0");
    public static readonly Color Gold = new("#ffd700");
    public static readonly Color Brown = new("#a52a2a");
    public static readonly Color Navy = new("#000080");
    public static readonly Color Teal = new("#008080");
    public static readonly Color Olive = new("#808000");
    public static readonly Color Maroon = new("#800000");
    public static readonly Color Coral = new("#ff7f50");
    public static readonly Color Tomato = new("#ff6347");
    public static readonly Color Salmon = new("#fa8072");
    public static readonly Color SkyBlue = new("#87ceeb");
    public static readonly Color SlateGray = new("#708090");
    public static readonly Color Crimson = new("#dc143c");
    public static readonly Color Indigo = new("#4b0082");
    public static readonly Color Violet = new("#ee82ee");

    internal static Color? Find(string name) => name.ToLowerInvariant() switch
    {
        "transparent" => Transparent,
        "white" => White,
        "black" => Black,
        "red" => Red,
        "green" => Green,
        "lime" => Lime,
        "blue" => Blue,
        "yellow" => Yellow,
        "cyan" => Cyan,
        "aqua" => Aqua,
        "magenta" => Magenta,
        "fuchsia" => Fuchsia,
        "orange" => Orange,
        "purple" => Purple,
        "pink" => Pink,
        "gray" => Gray,
        "grey" => Grey,
        "silver" => Silver,
        "gold" => Gold,
        "brown" => Brown,
        "navy" => Navy,
        "teal" => Teal,
        "olive" => Olive,
        "maroon" => Maroon,
        "coral" => Coral,
        "tomato" => Tomato,
        "salmon" => Salmon,
        "skyblue" => SkyBlue,
        "slategray" => SlateGray,
        "crimson" => Crimson,
        "indigo" => Indigo,
        "violet" => Violet,
        _ => (Color?)null,
    };
}
