using System.Collections.Generic;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;

namespace Mote.Generators;

/// <summary>Facts about types, and C# text that converts them from and to <c>Variant</c>.</summary>
internal static class Values
{
    static readonly SymbolDisplayFormat Annotated = SymbolDisplayFormat.FullyQualifiedFormat.AddMiscellaneousOptions(SymbolDisplayMiscellaneousOptions.IncludeNullableReferenceTypeModifier);
    /// <summary>Full name as code.</summary>
    internal static string Code(this ITypeSymbol t) => t.WithNullableAnnotation(NullableAnnotation.None).ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
    internal static string Annotate(this ITypeSymbol t) => t.ToDisplayString(Annotated);
    /// <summary>Name for people and for snapshots.</summary>
    internal static string Plain(this ISymbol t) => t.ToDisplayString(SymbolDisplayFormat.CSharpErrorMessageFormat);

    internal static bool InSdk(this ITypeSymbol t) => t.ContainingAssembly?.Name == "Mote.Sdk";
    internal static bool IsSdk(this ITypeSymbol t, string name) => t.Name == name && t.InSdk() && t.ContainingNamespace.Name == "Mote";
    internal static bool IsNode(this ITypeSymbol? t)
    {
        for (; t != null; t = t.BaseType) if (t.IsSdk("Node")) return true;
        return false;
    }
    internal static bool Has(this ISymbol s, string attribute) => s.GetAttributes().Any(a => a.AttributeClass?.Name == attribute && a.AttributeClass.InSdk());
    internal static IEnumerable<INamedTypeSymbol> Bases(this INamedTypeSymbol t)
    {
        for (var b = t.BaseType; b != null; b = b.BaseType) yield return b;
    }
    /// <summary>Name such as <c>System.Collections.Generic.List</c>, without type arguments.</summary>
    internal static string Definition(this ITypeSymbol t) => t is INamedTypeSymbol n ? $"{n.ContainingNamespace?.ToDisplayString()}.{n.Name}" : "";
    internal static string Quote(string s) => Microsoft.CodeAnalysis.CSharp.SymbolDisplay.FormatLiteral(s, true);

    static bool IsList(ITypeSymbol t, out ITypeSymbol item, out bool array)
    {
        (item, array) = (t, false);
        if (t is IArrayTypeSymbol { Rank: 1 } a) { (item, array) = (a.ElementType, true); return true; }
        if (t is not INamedTypeSymbol { TypeArguments.Length: 1 } n) return false;
        item = n.TypeArguments[0];
        return t.Definition() is "System.Collections.Generic.List" or "System.Collections.Generic.IList" or "System.Collections.Generic.IReadOnlyList" or "System.Collections.Generic.IEnumerable" or "System.Collections.Generic.IReadOnlyCollection";
    }
    static bool IsMap(ITypeSymbol t, out ITypeSymbol item)
    {
        item = t;
        if (t is not INamedTypeSymbol { TypeArguments.Length: 2 } n || n.TypeArguments[0].SpecialType != SpecialType.System_String) return false;
        item = n.TypeArguments[1];
        return t.Definition() is "System.Collections.Generic.Dictionary" or "System.Collections.Generic.IReadOnlyDictionary";
    }
    static ITypeSymbol? Nullable(ITypeSymbol t) => t is INamedTypeSymbol { OriginalDefinition.SpecialType: SpecialType.System_Nullable_T } n ? n.TypeArguments[0] : null;

    /// <summary>The engine's name of a type, or null when no value of it can cross.</summary>
    internal static string? TypeName(ITypeSymbol t)
    {
        if (Nullable(t) is { } u) return TypeName(u);
        if (t.TypeKind == TypeKind.Enum) return "enum(" + string.Join("|", t.GetMembers().OfType<IFieldSymbol>().Where(f => f.HasConstantValue).Select(f => f.Name)) + ")";
        if (IsList(t, out var item, out _)) return TypeName(item) is { } n ? $"list<{n}>" : null;
        if (IsMap(t, out item)) return TypeName(item) is { } m ? m == "any" ? "map" : $"map<{m}>" : null;
        if (t.IsNode()) return t.Name;
        if (t.TypeKind == TypeKind.Interface && !t.Definition().StartsWith("System", System.StringComparison.Ordinal)) return t.Name;
        switch (t.SpecialType)
        {
            case SpecialType.System_Boolean: return "bool";
            case SpecialType.System_Single or SpecialType.System_Double: return "float";
            case SpecialType.System_String or SpecialType.System_Char: return "string";
            case >= SpecialType.System_SByte and <= SpecialType.System_UInt64: return "int";
        }
        if (!t.InSdk() || t.ContainingType != null) return null;
        return t.Name switch
        {
            "Vector2" or "Vector2I" => "vec2", "Vector3" or "Vector3I" => "vec3", "Vector4" => "vec4",
            "Quaternion" => "quat", "Color" => "color", "Variant" => "any", "PackedScene" => "asset", _ => null,
        };
    }

    /// <summary>Code that turns the Variant <paramref name="e"/> into a <paramref name="t"/>. The type must have a <see cref="TypeName"/>.</summary>
    internal static string From(ITypeSymbol t, string e, string? self = null)
    {
        if (t.IsSdk("Variant")) return e;
        if (Nullable(t) is { } u) return $"({e}.IsNil ? ({u.Code()}?)null : {From(u, e, self)})";
        if (t.TypeKind == TypeKind.Enum) return $"{e}.ToEnum<{t.Code()}>()";
        // Scenes name nodes by path; only a node can look one up.
        if (self != null && (t.IsNode() || t.TypeKind == TypeKind.Interface && !IsList(t, out _, out _) && !IsMap(t, out _))) return $"Gen.NodeRef<{t.Code()}>({self}, {e})!";
        if (IsList(t, out var item, out var array) && !(item.IsSdk("Variant") && t.Name == "List"))
            return $"Gen.Items<{item.Code()}>({e}, x{e} => {From(item, "x" + e, self)}){(array ? ".ToArray()" : "")}";
        if (IsMap(t, out item) && !item.IsSdk("Variant")) return $"Gen.Map<{item.Code()}>({e}, x{e} => {From(item, "x" + e, self)})";
        return $"{e}.To<{t.Code()}>()";
    }
    /// <summary>Code that turns the value <paramref name="e"/> into a Variant.</summary>
    internal static string ToVariant(ITypeSymbol t, string e)
    {
        if (t.IsSdk("Variant")) return e;
        if (Nullable(t) is { } u) return $"Gen.FromNullable<{u.Code()}>({e}, static i_ => {ToVariant(u, "i_")})";
        if (t.TypeKind == TypeKind.Enum) return $"Variant.FromEnum({e})";
        if (IsList(t, out var item, out _) && !(item.IsSdk("Variant") && t.Name == "List")) return $"Gen.FromItems<{item.Code()}>({e}, static i_ => {ToVariant(item, "i_")})";
        if (IsMap(t, out item) && !item.IsSdk("Variant")) return $"Gen.FromMap<{item.Code()}>({e}, static i_ => {ToVariant(item, "i_")})";
        return $"Variant.From<{t.Code()}>({e})";
    }

    /// <summary>Summary of a doc comment as one line.</summary>
    internal static string Doc(ISymbol s)
    {
        var xml = s.GetDocumentationCommentXml();
        if (string.IsNullOrEmpty(xml)) return "";
        try
        {
            var root = System.Xml.Linq.XElement.Parse(xml!.StartsWith("<member", System.StringComparison.Ordinal) ? xml : $"<doc>{xml}</doc>");
            var summary = root.Element("summary") ?? root;
            foreach (var e in summary.Descendants().Where(e => e.IsEmpty).ToList())
                e.Value = (e.Attribute("cref")?.Value ?? e.Attribute("name")?.Value ?? "").Split(':').Last().Split('.').Last();
            return string.Join(" ", summary.Value.Split((char[]?)null, System.StringSplitOptions.RemoveEmptyEntries));
        }
        catch (System.Xml.XmlException) { return ""; }
    }

    /// <summary>`MaxHealth` to `max_health`; the same rules as in mote-script/src/host.rs.</summary>
    internal static string Snake(string s)
    {
        s = s.TrimStart('_');
        var o = new StringBuilder();
        for (var i = 0; i < s.Length; i++)
        {
            if (char.IsUpper(s[i]) && i > 0 && s[i - 1] != '_' && (!char.IsUpper(s[i - 1]) || i + 1 < s.Length && char.IsLower(s[i + 1]))) o.Append('_');
            o.Append(char.ToLowerInvariant(s[i]));
        }
        return o.ToString();
    }
}
