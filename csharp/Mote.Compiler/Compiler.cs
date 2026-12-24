using System;
using System.Collections.Generic;
using System.Diagnostics.CodeAnalysis;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Reflection.PortableExecutable;
using System.Runtime.Loader;
using System.Threading.Tasks;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.Diagnostics;
using Microsoft.CodeAnalysis.Emit;
using Microsoft.CodeAnalysis.Text;

namespace Mote.Compiler;

/// <summary>
/// Compiles a game's scripts on a computer without the .NET SDK, for releases made with `mote export --dev`.
/// Arguments: the project, the assembly to write, a folder with `options.txt`, `usings.cs` and Mote.Generators.dll,
/// then folders with the assemblies to compile against. Messages have the form of the C# compiler's.
/// </summary>
static class Compiler
{
    static async Task<int> Main(string[] args)
    {
        string root = Path.GetFullPath(args[0]), output = args[1], own = args[2];
        var options = CSharpCommandLineParser.Default.Parse(File.ReadAllLines(Path.Combine(own, "options.txt")), root, null);
        var parse = options.ParseOptions.WithDocumentationMode(DocumentationMode.Parse);

        var files = Sources(root, true).Order(StringComparer.Ordinal).Append(Path.Combine(own, "usings.cs"));
        var trees = files.AsParallel().AsOrdered().Select(f =>
        {
            using var s = new FileStream(f, FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
            return CSharpSyntaxTree.ParseText(SourceText.From(s, canBeEmbedded: true), parse, f);
        }).ToArray();
        var name = Path.GetFileNameWithoutExtension(output);
        var references = args.Skip(3).SelectMany(d => Directory.GetFiles(d, "*.dll"))
            .Where(f => Path.GetFileNameWithoutExtension(f) != name && Managed(f)).Select(f => MetadataReference.CreateFromFile(f));
        var settings = options.CompilationOptions.WithOutputKind(OutputKind.DynamicallyLinkedLibrary).WithModuleName(name + ".dll").WithConcurrentBuild(true);
        Compilation game = CSharpCompilation.Create(name, trees, references, settings);

        var engine = new AnalyzerFileReference(Path.Combine(own, "Mote.Generators.dll"), new FromFile());
        var place = new Place(root);
        CSharpGeneratorDriver.Create(engine.GetGenerators(LanguageNames.CSharp), [], parse, place).RunGeneratorsAndUpdateCompilation(game, out game, out var made);
        var rules = game.WithAnalyzers(engine.GetAnalyzers(LanguageNames.CSharp), new AnalyzerOptions([], place)).GetAnalyzerDiagnosticsAsync();

        using MemoryStream dll = new(), pdb = new();
        var result = game.Emit(dll, pdb, options: new EmitOptions(debugInformationFormat: DebugInformationFormat.PortablePdb));
        var all = result.Diagnostics.Concat(made).Concat(await rules).Where(d => d.Severity >= DiagnosticSeverity.Warning && !d.IsSuppressed).ToList();
        foreach (var d in all)
        {
            var at = d.Location.GetLineSpan();
            var where = at.Path is { Length: > 0 } ? $"{at.Path}({at.StartLinePosition.Line + 1},{at.StartLinePosition.Character + 1})" : "CSC ";
            Console.WriteLine($"{where}: {(d.Severity == DiagnosticSeverity.Error ? "error" : "warning")} {d.Id}: {d.GetMessage()}");
        }
        if (!result.Success || all.Any(d => d.Severity == DiagnosticSeverity.Error)) return 1;
        File.WriteAllBytes(output, dll.ToArray());
        File.WriteAllBytes(Path.ChangeExtension(output, ".pdb"), pdb.ToArray());
        return 0;
    }

    /// <summary>The scripts that Game.targets would name.</summary>
    static IEnumerable<string> Sources(string dir, bool top)
    {
        bool Holds(string d) => Path.GetFileName(d) is var n && !n.StartsWith('.') && n != "node_modules" && !(top && n is ("bin" or "obj" or "dist" or "playtests" or "target"));
        return Directory.GetFiles(dir, "*.cs").Concat(Directory.GetDirectories(dir).Where(Holds).SelectMany(d => Sources(d, false)));
    }

    static bool Managed(string file)
    {
        using var s = File.OpenRead(file);
        using var r = new PEReader(s);
        return r.HasMetadata;
    }

    sealed class FromFile : IAnalyzerAssemblyLoader
    {
        public void AddDependencyLocation(string path) { }
        public Assembly LoadFromPath(string path) => AssemblyLoadContext.Default.LoadFromAssemblyPath(path);
    }

    /// <summary>What MSBuild would tell Mote's generator.</summary>
    sealed class Place(string root) : AnalyzerConfigOptionsProvider
    {
        sealed class One(string? root) : AnalyzerConfigOptions
        {
            public override bool TryGetValue(string key, [NotNullWhen(true)] out string? value) => (value = key == "build_property.MSBuildProjectDirectory" ? root : null) != null;
        }
        static readonly One None = new(null);
        public override AnalyzerConfigOptions GlobalOptions { get; } = new One(root);
        public override AnalyzerConfigOptions GetOptions(SyntaxTree tree) => None;
        public override AnalyzerConfigOptions GetOptions(AdditionalText text) => None;
    }
}
