using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Mote.Generators;

/// <summary>
/// Writes what an engine with reflection would look up while running: which script classes exist, how to
/// create them, their exports, methods and signals, and how every field is saved. Looks at the whole
/// project at once, since a field in one file decides how a class in another is saved.
/// </summary>
[Generator(LanguageNames.CSharp)]
public sealed class ScriptGenerator : IIncrementalGenerator
{
    public void Initialize(IncrementalGeneratorInitializationContext context)
    {
        var folder = context.AnalyzerConfigOptionsProvider.Select(static (o, _) => o.GlobalOptions.TryGetValue("build_property.MSBuildProjectDirectory", out var d) ? d : "");
        context.RegisterSourceOutput(context.CompilationProvider.Combine(folder), static (c, x) => new Build(c, x.Left, x.Right).Run());
    }

    sealed class Build
    {
        const string Head = "// Written by Mote.Generators while building.\n#nullable enable\n#pragma warning disable\nusing System.Runtime.CompilerServices;\nusing Mote;\nusing Mote.Interop;\n";
        static readonly string[] Callbacks = { "_EnterTree", "_Ready", "_PhysicsProcess", "_Process", "_ExitTree", "", "", "_Input" };

        readonly SourceProductionContext _out;
        readonly Compilation _c;
        readonly string _folder;
        readonly List<INamedTypeSymbol> _all = new();
        readonly Saves _saves;

        internal Build(SourceProductionContext output, Compilation c, string folder)
        {
            (_out, _c, _folder) = (output, c, folder);
            Collect(c.Assembly.GlobalNamespace);
            _all.Sort((a, b) => string.CompareOrdinal(a.Plain(), b.Plain()));
            _saves = new(c, _all, _out.ReportDiagnostic);
        }
        void Collect(INamespaceOrTypeSymbol s)
        {
            foreach (var m in s.GetMembers())
            {
                if (m is INamespaceSymbol n) Collect(n);
                else if (m is INamedTypeSymbol t && t.TypeKind is TypeKind.Class or TypeKind.Struct or TypeKind.Interface)
                {
                    // Parts of the engine that are compiled into the game.
                    if (t.ContainingNamespace.ToDisplayString() == "Mote.Generated") continue;
                    _all.Add(t);
                    Collect(t);
                }
            }
        }
        void Report(DiagnosticDescriptor rule, ISymbol at, params object[] args) => _out.ReportDiagnostic(Diagnostic.Create(rule, at.Locations.FirstOrDefault(), args));

        internal void Run()
        {
            var names = new HashSet<string>();
            var scripts = _all.Where(t => t.IsNode()).ToList();
            // Base classes first, so that they are registered when a derived class asks for them.
            foreach (var t in scripts.OrderBy(t => t.Bases().Count()))
            {
                if (t.IsGenericType || t.ContainingType is { IsGenericType: true }) { Report(Rules.Generic, t, t.Name); continue; }
                if (!Saves.AllPartial(t))
                {
                    INamedTypeSymbol bad = t;
                    while (bad.ContainingType != null && bad.DeclaringSyntaxReferences.Any(r => r.GetSyntax() is TypeDeclarationSyntax d && d.Modifiers.Any(m => m.ValueText == "partial"))) bad = bad.ContainingType;
                    Report(Rules.NotPartial, bad, bad.Name);
                    continue;
                }
                if (!names.Add(t.Name)) { Report(Rules.SameName, t, t.Name); continue; }
                if (!t.IsAbstract && !t.InstanceConstructors.Any(k => k.Parameters.Length == 0)) { Report(Rules.Constructor, t, t.Name); continue; }
                Script(t);
            }
            foreach (var t in _all) _saves.Statics(t);

            foreach (var s in _saves.Sections)
            {
                var t = (INamedTypeSymbol)s.Key;
                var hide = t.Bases().Any(_saves.Sections.ContainsKey) ? "new " : "";
                var body = $"{s.Value.Members}    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]\n    internal {hide}static void __MoteStart()\n    {{\n{s.Value.Start}    }}\n";
                _out.AddSource($"{t.Plain().Replace('<', '_').Replace('>', '_')}.g.cs", Head + Wrap(t, body));
            }
            _out.AddSource("GameScripts.g.cs", $"{Head}namespace Mote.Generated;\n\n/// <summary>All script classes of this game.</summary>\npublic static class GameScripts\n{{\n{_saves.Global.Members}    /// <summary>Make them known to the engine.</summary>\n    public static void Register()\n    {{\n{_saves.Global.Start}    }}\n}}\n");
        }

        static string Wrap(INamedTypeSymbol t, string body)
        {
            for (INamedTypeSymbol? x = t; x != null; x = x.ContainingType)
                body = $"partial {(x.IsRecord ? "record " : "")}{(x.IsValueType ? "struct" : x.TypeKind == TypeKind.Interface ? "interface" : x.IsRecord ? "" : "class")} {x.Name}\n{{\n{body}}}\n";
            return t.ContainingNamespace.IsGlobalNamespace ? body : $"namespace {t.ContainingNamespace.ToDisplayString()}\n{{\n{body}}}\n";
        }

        // ------------------------------------------------------------ one script

        void Script(INamedTypeSymbol t)
        {
            var section = _saves.In(t);
            var self = t.Code();
            var signals = Signals(t, section.Members);
            var methods = Methods(t, section.Members);
            Handlers(t, section.Members);
            var orders = Orders(t, section.Members);
            var exports = Exports(t);
            var fields = _saves.ScriptFields(t, section);
            var parent = t.BaseType!;
            var mask = 0;
            for (var i = 0; i < Callbacks.Length; i++)
                if (Callbacks[i] != "" && t.GetMembers(Callbacks[i]).Any(m => m is IMethodSymbol { IsOverride: true })) mask |= 1 << i;
            var native = parent;
            while (!native.InSdk()) native = native.BaseType!;
            static string List(string type, List<string> items) => items.Count == 0 ? $"System.Array.Empty<{type}>()" : $"new {type}[]\n            {{\n                {string.Join(",\n                ", items)},\n            }}";
            section.Start.AppendLine($@"        Gen.Script(new ScriptInfo
        {{
            Name = ""{t.Name}"", Base = ""{(parent.InSdk() ? native : parent).Name}"", Type = typeof({self}), BaseType = {(parent.InSdk() ? "null" : $"typeof({parent.Code()})")},
            New = {(t.IsAbstract ? "null" : $"static () => new {self}()")},
            Doc = {Values.Quote(Values.Doc(t))}, File = {Values.Quote(FileOf(t))}, Callbacks = {mask}, Orders = {List("string", orders)},
            Exports = {List("ExportInfo", exports)},
            Methods = {List("MemberInfo", methods)},
            Signals = {List("MemberInfo", signals)},
            Fields = new Mote.State.Field[] {{ {fields.TrimStart(',')} }},{(Saves.Forget(t, "o", false) is { Length: > 0 } f ? $"\n            Forget = static n => {{ var o = ({self})n;{f} }}," : "")}
        }});");
        }

        string FileOf(ISymbol t)
        {
            var path = (t.Locations.FirstOrDefault()?.SourceTree?.FilePath ?? "").Replace('\\', '/');
            var root = _folder.Replace('\\', '/').TrimEnd('/') + "/";
            return root != "/" && path.StartsWith(root, StringComparison.OrdinalIgnoreCase) ? path.Substring(root.Length) : path;
        }

        static string Access(ISymbol s) => Microsoft.CodeAnalysis.CSharp.SyntaxFacts.GetText(s.DeclaredAccessibility);

        List<string> Exports(INamedTypeSymbol t)
        {
            var l = new List<string>();
            foreach (var m in t.GetMembers())
            {
                if (m.GetAttributes().FirstOrDefault(a => a.AttributeClass?.Name == "ExportAttribute" && a.AttributeClass.InSdk()) is not { } mark) continue;
                var type = m is IFieldSymbol f ? f.Type : ((IPropertySymbol)m).Type;
                string? bad = m.IsStatic ? "it is static; exports belong to one node"
                    : m is IFieldSymbol { IsReadOnly: true } or IPropertySymbol { SetMethod: null } or IPropertySymbol { SetMethod.IsInitOnly: true } ? "it is read-only; scenes must be able to set it"
                    : m is IPropertySymbol { GetMethod: null } ? "it has no getter"
                    : m is IPropertySymbol { IsIndexer: true } ? "it is an indexer" : null;
                var ty = Values.TypeName(type);
                if (bad == null && ty == null) bad = $"scenes cannot hold a {type.Plain()}; use numbers, text, enums, vectors, colors, nodes, PackedScene, Variant, or lists and string dictionaries of them";
                if (bad != null) { Report(Rules.Export, m, m.Name, bad); continue; }

                double Limit(string name, double none) => mark.NamedArguments.FirstOrDefault(a => a.Key == name).Value.Value is double d ? d : none;
                var (min, max) = (Limit("Min", double.NegativeInfinity), Limit("Max", double.PositiveInfinity));
                if (mark.ConstructorArguments.Length == 2 && mark.ConstructorArguments[0].Value is 1 && mark.ConstructorArguments[1].Value is string hint)
                {
                    var p = hint.Split(',');
                    static double Num(string s, double none) => double.TryParse(s, System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out var d) ? d : none;
                    if (p.Length >= 2) (min, max) = (Num(p[0], min), Num(p[1], max));
                }
                static string Lit(double d) => double.IsNegativeInfinity(d) ? "double.NegativeInfinity" : double.IsPositiveInfinity(d) ? "double.PositiveInfinity" : d.ToString("R", System.Globalization.CultureInfo.InvariantCulture) + "d";
                static string Say(double d) => double.IsInfinity(d) ? "" : d.ToString("R", System.Globalization.CultureInfo.InvariantCulture);
                var limited = (!double.IsInfinity(min) || !double.IsInfinity(max)) && ty is "float" or "int" && type is not INamedTypeSymbol { IsGenericType: true };
                var read = Values.From(type, "v", "n");
                if (limited) { read = $"Gen.InRange({read}, {Lit(min)}, {Lit(max)})"; ty += $" {Say(min)}..{Say(max)}"; }
                var self = t.Code();
                l.Add($"new(\"{m.Name}\", {Values.Quote(ty!)}, {Values.Quote(Values.Doc(m))}, static n => {Values.ToVariant(type, $"(({self})n).{m.Name}")}, static (n, v) => (({self})n).{m.Name} = {read})");
            }
            return l;
        }

        List<string> Signals(INamedTypeSymbol t, StringBuilder o)
        {
            var info = new List<string>();
            var names = new List<string>();
            foreach (var d in t.GetTypeMembers().Where(d => d.TypeKind == TypeKind.Delegate && d.Has("SignalAttribute")))
            {
                if (!d.Name.EndsWith("EventHandler", StringComparison.Ordinal) || d.Name.Length == 12) { Report(Rules.SignalName, d, d.Name); continue; }
                var name = d.Name.Substring(0, d.Name.Length - 12);
                var ps = d.DelegateInvokeMethod!.Parameters;
                if (ps.FirstOrDefault(p => Values.TypeName(p.Type) == null || p.RefKind != RefKind.None) is { } bad) { Report(Rules.SignalType, bad, name, bad.Type.Plain()); continue; }
                var (key, type, doc) = (Values.Snake(name), d.Code(), Values.Doc(d));
                var args = string.Join(", ", ps.Select((p, i) => $"Gen.Arg<{p.Type.Code()}>(v, {i}, static a => {Values.From(p.Type, "a")})"));
                var summary = $"    /// <summary>{System.Security.SecurityElement.Escape(doc == "" ? $"Signal {key}." : doc)}</summary>\n";
                o.Append(summary).AppendLine($@"    {Access(d)} event {type} {name}
    {{
        add => Gen.AddSignal(this, ""{key}"", value, static (d, v) => {{ (({type})d)({args}); return default; }});
        remove => Gen.RemoveSignal(this, ""{key}"", value);
    }}
    /// <summary>Emit <see cref=""{name}""/>.</summary>
    protected void EmitSignal{name}({string.Join(", ", ps.Select(p => $"{p.Type.Annotate()} @{p.Name}"))}) => EmitSignal(""{key}""{string.Concat(ps.Select(p => $", {Values.ToVariant(p.Type, "@" + p.Name)}"))});");
                names.Add($"{summary.Replace("    ///", "        ///")}        public const string {name} = \"{key}\";\n");
                info.Add($"new(\"{key}\", {Values.Quote(Signature(ps))}, {Values.Quote(doc)})");
            }
            if (names.Count > 0) o.AppendLine($"    /// <summary>Signal names for Connect, EmitSignal and ToSignal.</summary>\n    public new class SignalName : {t.BaseType!.Code()}.SignalName\n    {{\n{string.Concat(names)}    }}");
            return info;
        }
        static string Signature(IEnumerable<IParameterSymbol> ps) =>
            $"({string.Join(", ", ps.Select(p => $"{p.Name}: {Values.TypeName(p.Type)}{(p.HasExplicitDefaultValue ? $" = {p.ExplicitDefaultValue ?? "null"}" : "")}"))})";

        static IEnumerable<IMethodSymbol> Own(INamedTypeSymbol t) => t.GetMembers().OfType<IMethodSymbol>().Where(m =>
            m is { MethodKind: MethodKind.Ordinary, IsStatic: false, IsGenericMethod: false, IsImplicitlyDeclared: false } && !(m.IsOverride && Overrides(m)));
        /// <summary>Overrides something of the engine or of .NET, so it is no method of the game's own.</summary>
        static bool Overrides(IMethodSymbol m)
        {
            while (m.OverriddenMethod is { } b) m = b;
            return m.ContainingType.DeclaringSyntaxReferences.IsEmpty;
        }

        /// <summary>Methods that scenes, signals and tools can call by name.</summary>
        List<string> Methods(INamedTypeSymbol t, StringBuilder o)
        {
            var info = new List<string>();
            // Overloads share a name, and the first case that matches wins: those that take exactly so many arguments
            // go first, then those that fill some in by default, then those that leave extra arguments unused.
            var exact = new StringBuilder();
            var filled = new StringBuilder();
            var extra = new List<(int Count, string Case)>();
            foreach (var m in Own(t))
            {
                if (m.Parameters.Any(p => p.RefKind != RefKind.None || p.IsParams || Values.TypeName(p.Type) == null)) continue;
                // Small methods are inlined here, and their exceptions then appear in this frame.
                var at = m.Locations[0].GetLineSpan();
                var line = $"#line {at.StartLinePosition.Line + 1} \"{at.Path}\"\n";
                var least = m.Parameters.Count(p => !p.HasExplicitDefaultValue);
                var count = m.Parameters.Length;
                // Arguments left out take the default through a named call per count; there are few.
                for (var n = least; n <= count; n++)
                {
                    var call = $"@{m.Name}({string.Join(", ", m.Parameters.Take(n).Select((p, i) => $"Gen.Arg<{p.Type.Code()}>(args, {i}, static a => {Values.From(p.Type, "a")})"))})";
                    var value = !m.ReturnsVoid && Values.TypeName(m.ReturnType) != null;
                    var body = $"{(value ? $"result = {Values.ToVariant(m.ReturnType, call)}" : call)}; return true;";
                    (n == count ? exact : filled).Append(line).AppendLine($"            case \"{m.Name}\" when args.Length == {n}: {body}");
                    if (n == count) extra.Add((n, $"{line}            case \"{m.Name}\" when args.Length > {n}: {body}\n"));
                }
                var result = m.ReturnsVoid || Values.TypeName(m.ReturnType) is not { } r ? "" : " -> " + r;
                info.Add($"new(\"{m.Name}\", {Values.Quote(Signature(m.Parameters) + result)}, {Values.Quote(Values.Doc(m))}, {Values.Quote($"{System.IO.Path.GetFileName(at.Path)}:{at.StartLinePosition.Line + 1}")})");
            }
            if (info.Count > 0)
            {
                o.AppendLine($"    /// <summary>For the engine.</summary>\n    protected override bool __Call(string method, Variant[] args, out Variant result)\n    {{\n        result = default;\n        switch (method)\n        {{\n{exact}{filled}{string.Concat(extra.OrderByDescending(e => e.Count).Select(e => e.Case))}#line default\n        }}\n        return base.__Call(method, args, out result);\n    }}");
                o.AppendLine($"    /// <summary>Method names for Call and CallDeferred.</summary>\n    public new static class MethodName\n    {{\n{string.Concat(Own(t).Select(m => m.Name).Distinct().Select(n => $"        public const string @{n} = \"{n}\";\n"))}    }}");
            }
            return info;
        }

        static readonly SymbolDisplayFormat Declared = SymbolDisplayFormat.FullyQualifiedFormat.WithParameterOptions(SymbolDisplayParameterOptions.IncludeType | SymbolDisplayParameterOptions.IncludeName | SymbolDisplayParameterOptions.IncludeDefaultValue);

        /// <summary>For each method marked [Order] one that has it done on every computer.</summary>
        List<string> Orders(INamedTypeSymbol t, StringBuilder o)
        {
            var names = new List<string>();
            foreach (var m in t.GetMembers().OfType<IMethodSymbol>().Where(m => m.Has("OrderAttribute")))
            {
                static bool HoldsNode(ITypeSymbol p) => p.IsNode() || p.TypeKind == TypeKind.Interface && !p.Definition().StartsWith("System", StringComparison.Ordinal) || p is IArrayTypeSymbol a && HoldsNode(a.ElementType) || p is INamedTypeSymbol n && n.TypeArguments.Any(HoldsNode);
                string? bad = m.IsStatic || m.IsGenericMethod ? "it must be an ordinary method of the script"
                    : !m.ReturnsVoid ? "it cannot return anything, because it runs later and on every computer"
                    : names.Contains(m.Name) ? "there is another order with this name"
                    : m.Parameters.FirstOrDefault(p => HoldsNode(p.Type)) is { } n ? $"{n.Name} is a node, which has another number on each computer; pass a number or name by which the game finds it"
                    : m.Parameters.FirstOrDefault(p => p.RefKind != RefKind.None || p.IsParams || Values.TypeName(p.Type) == null) is { } q ? $"{q.Name} cannot be sent; use numbers, text, enums, vectors, or lists of them" : null;
                if (bad != null) { Report(Rules.Order, m, m.Name, bad); continue; }
                names.Add(m.Name);
                var given = string.Join(", ", m.Parameters.Select(p => "@" + p.Name));
                var sent = m.Parameters.Length == 0 ? "null" : $"new System.Collections.Generic.List<Variant> {{ {string.Join(", ", m.Parameters.Select(p => Values.ToVariant(p.Type, "@" + p.Name)))} }}";
                o.AppendLine($"    /// <summary>Have <see cref=\"{m.Name}\"/> done on every computer in the same beat; alone at once. {System.Security.SecurityElement.Escape(Values.Doc(m))}</summary>\n    [Local] {(m.DeclaredAccessibility == Accessibility.Public ? "public" : "internal")} void Send{m.Name}({string.Join(", ", m.Parameters.Select(p => p.ToDisplayString(Declared)))})\n    {{\n        if (Net.Sends()) Net.Send(this, \"{m.Name}\", {sent});\n        else {{ var by = Net.Begin(); try {{ @{m.Name}({given}); }} finally {{ Net.End(by); }} }}\n    }}");
            }
            return names.Select(n => $"\"{n}\"").ToList();
        }

        List<INamedTypeSymbol>? _delegates;
        /// <summary>Types that signals of the engine and of the game have.</summary>
        List<INamedTypeSymbol> Delegates()
        {
            if (_delegates != null) return _delegates;
            var set = new HashSet<INamedTypeSymbol>(SymbolEqualityComparer.Default) { _c.GetTypeByMetadataName("System.Action")! };
            if (_c.GetTypeByMetadataName("Mote.Node") is { } node)
                foreach (var t in node.ContainingNamespace.GetTypeMembers())
                    foreach (var e in t.GetMembers().OfType<IEventSymbol>()) set.Add((INamedTypeSymbol)e.Type);
            foreach (var t in _all)
                foreach (var d in t.GetTypeMembers()) if (d.TypeKind == TypeKind.Delegate && d.Has("SignalAttribute")) set.Add(d);
            return _delegates = set.ToList();
        }
        bool Fits(IMethodSymbol m, INamedTypeSymbol d)
        {
            var want = d.DelegateInvokeMethod!.Parameters;
            if (!m.ReturnsVoid || m.Parameters.Length != want.Length) return false;
            for (var i = 0; i < want.Length; i++)
            {
                if (m.Parameters[i].RefKind != RefKind.None) return false;
                var (from, to) = (want[i].Type.WithNullableAnnotation(NullableAnnotation.None), m.Parameters[i].Type.WithNullableAnnotation(NullableAnnotation.None));
                if (!SymbolEqualityComparer.Default.Equals(from, to) && _c.ClassifyCommonConversion(from, to) is not { IsReference: true, IsImplicit: true }) return false;
            }
            return true;
        }

        /// <summary>From a delegate back to the name of its method, which is what connections store.</summary>
        void Handlers(INamedTypeSymbol t, StringBuilder o)
        {
            var types = new HashSet<INamedTypeSymbol>(Delegates().Where(d => _c.IsSymbolAccessibleWithin(d, t)), SymbolEqualityComparer.Default);
            var own = Own(t).Where(m => m.ReturnsVoid && m.Parameters.All(p => p.RefKind == RefKind.None && !p.IsParams && Values.TypeName(p.Type) != null)).ToList();
            foreach (var m in own)
                if (m.Parameters.Length is > 0 and <= 3) types.Add(_c.GetTypeByMetadataName($"System.Action`{m.Parameters.Length}")!.Construct(m.Parameters.Select(p => p.Type.WithNullableAnnotation(NullableAnnotation.None)).ToArray()));
            var cases = new StringBuilder();
            // `Action<Node>` is an `Action<Node2D>` too, so it has to come first.
            bool Is(INamedTypeSymbol a, INamedTypeSymbol b) => _c.ClassifyCommonConversion(a, b) is { IsReference: true, IsImplicit: true };
            foreach (var d in types.OrderBy(d => types.Count(x => Is(x, d))))
            {
                var fit = own.Where(m => Fits(m, d)).Select(m => m.Name).Distinct().ToList();
                if (fit.Count == 0) continue;
                cases.AppendLine($"            case {d.Code()} a:{string.Concat(fit.Select(n => $" if (a == @{n}) return \"{n}\";"))} break;");
            }
            if (cases.Length > 0) o.AppendLine($"    /// <summary>For the engine.</summary>\n    protected override string? __Handler(System.Delegate d)\n    {{\n        switch (d)\n        {{\n{cases}        }}\n        return base.__Handler(d);\n    }}");
        }
    }
}
