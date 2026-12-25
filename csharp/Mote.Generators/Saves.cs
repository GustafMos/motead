using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Mote.Generators;

/// <summary>Generated members and start-up statements of one place: a partial type, or the registry class.</summary>
internal sealed class Section
{
    internal readonly StringBuilder Members = new(), Start = new();
}

/// <summary>
/// Works out how every field of the scripts is saved, and writes the registrations. Fields are
/// reached with UnsafeAccessor, so they may be private and readonly. Generated code only has to be
/// able to name their types; for private nested types it therefore goes inside the enclosing class.
/// </summary>
internal sealed class Saves
{
    readonly Compilation _c;
    readonly Action<Diagnostic> _report;
    readonly Dictionary<ISymbol, Section> _sections = new(SymbolEqualityComparer.Default);
    internal readonly Section Global = new();
    /// <summary>Types seen so far, with the reason when they cannot be saved.</summary>
    readonly Dictionary<ITypeSymbol, string?> _types = new(SymbolEqualityComparer.Default);
    readonly Dictionary<ISymbol, string> _accessors = new(SymbolEqualityComparer.Default);
    readonly List<INamedTypeSymbol> _all;

    internal IReadOnlyDictionary<ISymbol, Section> Sections => _sections;

    internal Saves(Compilation c, List<INamedTypeSymbol> all, Action<Diagnostic> report) => (_c, _all, _report) = (c, all, report);

    // ------------------------------------------------------------ places

    internal static bool AllPartial(INamedTypeSymbol t)
    {
        for (INamedTypeSymbol? x = t; x != null; x = x.ContainingType)
            if (x.IsGenericType || !x.DeclaringSyntaxReferences.Any(r => r.GetSyntax() is TypeDeclarationSyntax d && d.Modifiers.Any(SyntaxKind.PartialKeyword))) return false;
        return true;
    }

    /// <summary>Section inside <paramref name="home"/>; types that the registry cannot name are started by the type around them.</summary>
    internal Section In(INamedTypeSymbol? home)
    {
        if (home == null) return Global;
        if (_sections.TryGetValue(home, out var s)) return s;
        _sections[home] = s = new();
        var caller = Reaches(home, null) ? Global : In(home.ContainingType);
        caller.Start.AppendLine($"        {home.Code()}.__MoteStart();");
        return s;
    }
    bool Reaches(ISymbol s, INamedTypeSymbol? from) => _c.IsSymbolAccessibleWithin(s, (ISymbol?)from ?? _c.Assembly) && !(s is INamedTypeSymbol { IsFileLocal: true });
    static ISymbol? Outermost(INamedTypeSymbol? t)
    {
        while (t?.ContainingType != null) t = t.ContainingType;
        return t;
    }

    /// <summary>Where all symbols can be named; false with a reason when nowhere.</summary>
    bool Place(IEnumerable<ISymbol> symbols, INamedTypeSymbol from, out Section section, out string why)
    {
        why = "";
        var l = symbols.ToList();
        section = Global;
        if (l.All(s => Reaches(s, null))) return true;
        for (INamedTypeSymbol? t = from; t != null; t = t.ContainingType)
            if (AllPartial(t) && l.All(s => Reaches(s, t))) { section = In(t); return true; }
        why = $"generated code cannot name {l.First(s => !Reaches(s, null)).Plain()}; make {Outermost(from)!.Name} and the classes in it partial";
        return false;
    }

    // ------------------------------------------------------------ types

    /// <summary>Register a type that a field in <paramref name="from"/> has. Returns why it cannot be saved, or null.</summary>
    internal string? Save(ITypeSymbol t, INamedTypeSymbol from)
    {
        t = t.WithNullableAnnotation(NullableAnnotation.None);
        if (_types.TryGetValue(t, out var known)) return known;
        _types[t] = null;
        return _types[t] = Register(t, from);
    }

    string? Register(ITypeSymbol t, INamedTypeSymbol from)
    {
        if (t.SpecialType is >= SpecialType.System_Boolean and <= SpecialType.System_String) return null;
        if (t.TypeKind == TypeKind.Error) return null;
        if (t.TypeKind == TypeKind.Delegate) return "Declare a signal for it, or keep the name of a method and use Call(name).";
        if (t.TypeKind is TypeKind.Pointer or TypeKind.FunctionPointer or TypeKind.TypeParameter or TypeKind.Dynamic || t.SpecialType == SpecialType.System_Object) return "Use a definite type, or Variant.";
        if (t.TypeKind == TypeKind.Enum) return Put(t, from, $"Gen.Raw<{t.Code()}>(\"enum {t.Name}\");");
        if (t is IArrayTypeSymbol a)
            return a.Rank > 3 ? "Use at most three dimensions." : Save(a.ElementType, from) ?? Put(t, from, $"Gen.Array{(a.Rank > 1 ? a.Rank.ToString() : "")}<{a.ElementType.Code()}>();");
        var n = (INamedTypeSymbol)t;
        if (t.IsNode()) return Put(t, from, $"Gen.Ref<{t.Code()}>();");
        if (t.InSdk())
        {
            if (t.IsUnmanagedType || t.Name is "Variant" or "PackedScene") return null;
            return t.Name switch
            {
                "Callable" => "Keep the node and the name of the method instead.",
                "Wait" => "Await it at once, or use After(seconds, Method).",
                _ => "Copy the values that you need into fields.",
            };
        }
        if (n.IsTupleType || !n.DeclaringSyntaxReferences.IsEmpty) return Own(n, from);
        return Library(n, from);
    }
    string? Put(ITypeSymbol t, INamedTypeSymbol from, string code)
    {
        if (!Place(new[] { t }, from, out var s, out var why)) return why;
        s.Start.AppendLine("        " + code);
        return null;
    }

    /// <summary>.NET's own types.</summary>
    string? Library(INamedTypeSymbol n, INamedTypeSymbol from)
    {
        var args = n.TypeArguments;
        string? Items(string method, params ITypeSymbol[] items)
        {
            foreach (var i in items) if (Save(i, from) is { } why) return why;
            return Put(n, from, $"Gen.{method}<{string.Join(", ", items.Select(i => i.Code()))}>();");
        }
        string? Concrete(string name, params ITypeSymbol[] items) => Save(_c.GetTypeByMetadataName($"System.Collections.Generic.{name}`{items.Length}")!.Construct(items), from);
        var def = n.Definition();
        if (n.OriginalDefinition.SpecialType == SpecialType.System_Nullable_T) return Items("Nullable", args[0]);
        const string G = "System.Collections.Generic.";
        if (def.StartsWith(G, StringComparison.Ordinal))
            switch (def.Substring(G.Length))
            {
                case "List" or "HashSet" or "SortedSet" or "Queue" or "Stack": return Items(n.Name, args[0]);
                case "Dictionary" or "SortedDictionary": return Items(n.Name, args[0], args[1]);
                // What such a field can hold.
                case "IList" or "IReadOnlyList" or "ICollection" or "IReadOnlyCollection" or "IEnumerable":
                    return Concrete("List", args[0]) ?? Save(_c.CreateArrayTypeSymbol(args[0]), from) ?? Put(n, from, $"Gen.Ref<{n.Code()}>();");
                case "ISet" or "IReadOnlySet": return Concrete("HashSet", args[0]) ?? Put(n, from, $"Gen.Ref<{n.Code()}>();");
                case "IDictionary" or "IReadOnlyDictionary": return Concrete("Dictionary", args[0], args[1]) ?? Put(n, from, $"Gen.Ref<{n.Code()}>();");
                case "LinkedList": return "Use List, Queue or Stack.";
                case "PriorityQueue": return "Use a SortedSet, a List that you sort, or a local variable.";
                case "KeyValuePair": return "Use a tuple.";
            }
        if (n.IsUnmanagedType && !n.IsGenericType && n.ContainingNamespace?.ToDisplayString() is "System" or "System.Numerics" && n.Name is not ("IntPtr" or "UIntPtr"))
            return Put(n, from, $"Gen.Raw<{n.Code()}>(\"{n.Name}\");");
        return n.Name switch
        {
            "Random" => "Use GD.Randf() and GD.RandRange(), whose state the engine saves.",
            "StringBuilder" => "Use string, or a local variable.",
            "Task" or "ValueTask" or "CancellationTokenSource" or "CancellationToken" => "Use After(seconds, Method), a Timer node, or a field that counts down.",
            "Tuple" => "Use a value tuple, as in (int, string).",
            _ => "Keep the data in simple types, or mark the field [NotSaved] when the script can make it again.",
        };
    }

    /// <summary>Structs, classes, records and interfaces of the game, and tuples.</summary>
    string? Own(INamedTypeSymbol t, INamedTypeSymbol from)
    {
        var name = Values.Quote(t.Plain());
        if (t.TypeKind == TypeKind.Struct)
        {
            if (!Members(t, t.IsTupleType ? from : t.OriginalDefinition, from, true, out var s, out var parts, out _, out var why)) return why;
            s.Start.AppendLine($"        Gen.Struct<{t.Code()}>({name}{parts});");
            return null;
        }
        foreach (var d in _all)
            if (!d.IsGenericType && !SymbolEqualityComparer.Default.Equals(d, t) && (t.TypeKind == TypeKind.Interface ? d.AllInterfaces : (IEnumerable<ITypeSymbol>)d.Bases()).Contains(t, SymbolEqualityComparer.Default) && !d.IsNode() && d.TypeKind == TypeKind.Class)
                if (Save(d, d) is { } bad) return $"{d.Name}, which it can hold, cannot be saved either: {bad}";
        if (t.TypeKind == TypeKind.Interface) return Put(t, from, $"Gen.Ref<{t.Code()}>();");

        INamedTypeSymbol? parent = null;
        if (t.BaseType is { SpecialType: not SpecialType.System_Object } b)
        {
            if (b.DeclaringSyntaxReferences.IsEmpty) return $"It derives from {b.Name}; keep that object in a field instead.";
            if (Save(b, from) is { } bad) return bad;
            parent = b;
        }
        if (!Members(t, t.OriginalDefinition, from, false, out var section, out var fields, out var partly, out var reason)) return reason;
        var make = !t.IsAbstract && t.InstanceConstructors.Any(k => k.Parameters.Length == 0 && k.DeclaredAccessibility >= Accessibility.Internal) && !t.GetMembers().Any(m => m is IFieldSymbol { IsRequired: true } or IPropertySymbol { IsRequired: true });
        section.Start.AppendLine($"        Gen.Class<{t.Code()}>({name}, {(make ? $"static () => new {t.Code()}()" : "null")}, {(parent != null ? $"typeof({parent.Code()})" : "null")}, {(partly ? "true" : "false")}{fields});");
        return null;
    }

    // ------------------------------------------------------------ fields

    static bool Skipped(IFieldSymbol f) => f.Has("NotSavedAttribute") || f.AssociatedSymbol?.Has("NotSavedAttribute") == true || IsCache(f);
    static bool IsCache(IFieldSymbol f) => f.Has("CacheAttribute") || f.AssociatedSymbol?.Has("CacheAttribute") == true || f.ContainingType.Has("CacheAttribute");

    /// <summary>What empties the [Cache] fields of a script, or of a class when they are static.</summary>
    internal static string Forget(INamedTypeSymbol t, string of, bool statics)
    {
        var o = new StringBuilder();
        foreach (var f in t.GetMembers().OfType<IFieldSymbol>().Where(f => f.IsStatic == statics && !f.IsConst && (f.Has("CacheAttribute") || f.AssociatedSymbol?.Has("CacheAttribute") == true)))
        {
            var clear = f.Type.IsReferenceType && f.Type.NullableAnnotation != NullableAnnotation.Annotated && f.Type.GetMembers("Clear").OfType<IMethodSymbol>().Any(m => m.Parameters.Length == 0);
            if (clear) o.Append($" {of}.{Shown(f).Name}?.Clear();");
            else if (!f.IsReadOnly && f.AssociatedSymbol is not IPropertySymbol { SetMethod: null }) o.Append($" {of}.{Shown(f).Name} = default!;");
        }
        return o.ToString();
    }
    static bool IsLocal(IFieldSymbol f) => f.Has("LocalAttribute") || f.AssociatedSymbol?.Has("LocalAttribute") == true || f.ContainingType.Has("LocalAttribute");
    static ISymbol Shown(IFieldSymbol f) => f.AssociatedSymbol ?? f;

    bool Report(IFieldSymbol f, INamedTypeSymbol owner)
    {
        if (Save(f.Type, owner) is not { } why) return true;
        _report(Diagnostic.Create(Rules.NotSaved, Shown(f).Locations.FirstOrDefault(), Plain(f), f.Type.Plain(), why));
        return false;
    }

    /// <summary>Saved instance fields of a type, as further arguments for its registration.</summary>
    bool Members(INamedTypeSymbol t, INamedTypeSymbol owner, INamedTypeSymbol from, bool parts, out Section section, out string args, out bool partly, out string why)
    {
        partly = false;
        var fields = new List<IFieldSymbol>();
        foreach (var f in t.GetMembers().OfType<IFieldSymbol>())
        {
            if (f.IsStatic || f.IsConst || t.IsTupleType && !SymbolEqualityComparer.Default.Equals(f, f.CorrespondingTupleField ?? f)) continue;
            if (Skipped(f) || !Report(f, t.IsGenericType ? from : owner)) partly = true;
            else fields.Add(f);
        }
        CheckEvents(t);
        args = "";
        if (!Place(fields.Select(f => (ISymbol)f.Type).Append(t), t.IsTupleType || t.IsGenericType ? from : t, out section, out why)) return false;
        args = Fields(t, fields, section, parts);
        return true;
    }

    /// <summary>Fields of a script class; always in its own section.</summary>
    internal string ScriptFields(INamedTypeSymbol t, Section section)
    {
        var fields = t.GetMembers().OfType<IFieldSymbol>().Where(f => !f.IsStatic && !f.IsConst && !Skipped(f) && Report(f, t)).ToList();
        CheckEvents(t);
        return Fields(t, fields, section, false);
    }

    string Fields(INamedTypeSymbol t, List<IFieldSymbol> fields, Section section, bool part)
    {
        var o = new StringBuilder();
        var access = t.IsTupleType || fields.Count == 0 ? "" : Accessors(t.OriginalDefinition, section);
        if (t.IsGenericType && !t.IsTupleType) access += $"<{string.Join(", ", t.TypeArguments.Select(x => x.Code()))}>";
        foreach (var f in fields)
        {
            var reach = t.IsTupleType ? $"ref o.{f.Name}" : $"ref {access}.{Safe(f)}({(part ? "ref " : "")}o)";
            var made = $"Gen.{(part ? "Part" : "Field")}<{t.Code()}, {f.Type.Code()}>({Values.Quote(Plain(f))}, static (ref {t.Code()} o) => {reach})";
            o.Append($",\n            {(!part && IsLocal(f) ? $"Gen.Local({made})" : made)}");
        }
        return o.ToString();
    }
    /// <summary>Name in the source. A constructor parameter that methods use lives in a field called <c>&lt;name&gt;P</c>.</summary>
    static string Plain(IFieldSymbol f) => Shown(f).Name is var n && n[0] == '<' ? n.Substring(1, n.IndexOf('>') - 1) : n;
    static string Safe(IFieldSymbol f) => "F_" + Plain(f);

    /// <summary>Class with an UnsafeAccessor per field. For generic types it has the same type parameters, as .NET demands.</summary>
    string Accessors(INamedTypeSymbol t, Section section)
    {
        if (_accessors.TryGetValue(t, out var name)) return name;
        _accessors[t] = name = $"__Fields{_accessors.Count}";
        var m = section.Members;
        var types = t.IsGenericType ? $"<{string.Join(", ", t.TypeParameters.Select(p => p.Name))}>" : "";
        m.AppendLine($"    static class {name}{types}{string.Concat(t.TypeParameters.Select(Constraint))}\n    {{");
        foreach (var f in t.GetMembers().OfType<IFieldSymbol>())
            if (!f.IsStatic && !f.IsConst && !Skipped(f) && (f.Type is ITypeParameterSymbol || t.IsGenericType || _types.TryGetValue(f.Type.WithNullableAnnotation(NullableAnnotation.None), out var bad) && bad == null))
                m.AppendLine($"        [UnsafeAccessor(UnsafeAccessorKind.Field, Name = \"{f.MetadataName}\")] internal static extern ref {f.Type.Code()} {Safe(f)}({(t.IsValueType ? "ref " : "")}{t.Code()} o);");
        m.AppendLine("    }");
        return name;
    }
    static string Constraint(ITypeParameterSymbol p)
    {
        var l = new List<string>();
        if (p.HasUnmanagedTypeConstraint) l.Add("unmanaged");
        else if (p.HasValueTypeConstraint) l.Add("struct");
        else if (p.HasReferenceTypeConstraint) l.Add("class");
        else if (p.HasNotNullConstraint) l.Add("notnull");
        l.AddRange(p.ConstraintTypes.Select(c => c.Code()));
        if (p.HasConstructorConstraint && !p.HasValueTypeConstraint) l.Add("new()");
        return l.Count > 0 ? $" where {p.Name} : {string.Join(", ", l)}" : "";
    }

    void CheckEvents(INamedTypeSymbol t)
    {
        foreach (var e in t.GetMembers().OfType<IEventSymbol>())
            if (e.AddMethod?.IsImplicitlyDeclared == true && !e.IsAbstract && !e.Has("NotSavedAttribute") && t.TypeKind != TypeKind.Interface)
                _report(Diagnostic.Create(Rules.Event, e.Locations.FirstOrDefault(), e.Name));
    }

    // ------------------------------------------------------------ statics

    static bool Immutable(ITypeSymbol t) => t.IsValueType || t.SpecialType == SpecialType.System_String || t.TypeKind == TypeKind.Delegate || t.IsNode() || t.InSdk();

    internal void Statics(INamedTypeSymbol t)
    {
        for (INamedTypeSymbol? x = t; x != null; x = x.ContainingType) if (x.IsGenericType) return;
        var groups = new Dictionary<Section, StringBuilder>();
        if (Forget(t, t.Code(), true) is { Length: > 0 } forget && Place(new ISymbol[] { t }, t, out var home, out _)) home.Start.AppendLine($"        Gen.Forget(static () => {{{forget} }});");
        foreach (var f in t.GetMembers().OfType<IFieldSymbol>().Where(f => f.IsStatic && !f.IsConst && !Skipped(f) && t.TypeKind != TypeKind.Enum))
        {
            if (f.AssociatedSymbol is IEventSymbol) continue;
            var readOnly = f.IsReadOnly || f.AssociatedSymbol is IPropertySymbol { SetMethod: null };
            // Objects such as a Regex never change; a warning about them would only be noise.
            if (readOnly && (Immutable(f.Type) || f.Type.DeclaringSyntaxReferences.IsEmpty && f.Type is INamedTypeSymbol n && !n.Definition().StartsWith("System.Collections", StringComparison.Ordinal))) continue;
            if (!Report(f, t)) continue;
            var shown = Shown(f);
            if (!Place(new[] { f.Type, shown }.Concat(shown is IPropertySymbol { SetMethod: { } set } ? new ISymbol[] { set } : Array.Empty<ISymbol>()), t, out var section, out _))
            {
                _report(Diagnostic.Create(Rules.Hidden, shown.Locations.FirstOrDefault(), shown.Name, "it", Outermost(t)!.Name));
                continue;
            }
            if (!groups.TryGetValue(section, out var o)) groups[section] = o = new();
            var (at, ty) = ($"{t.Code()}.{shown.Name}", f.Type.Code());
            var made = (readOnly ? $"Gen.Prop<object?, {ty}>(\"{shown.Name}\", static _ => {at}, null)"
                : shown is IPropertySymbol ? $"Gen.Prop<object?, {ty}>(\"{shown.Name}\", static _ => {at}, static (_, v) => {at} = v)"
                : $"Gen.Field<object?, {ty}>(\"{shown.Name}\", static (ref object? _) => ref {at})");
            o.Append($",\n            {(IsLocal(f) ? $"Gen.Local({made})" : made)}");
        }
        foreach (var g in groups) g.Key.Start.AppendLine($"        Gen.Statics({Values.Quote(t.Plain())}{g.Value});");
    }
}
