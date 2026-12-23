using System.Collections.Immutable;
using System.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Diagnostics;
using Microsoft.CodeAnalysis.Operations;

namespace Mote.Generators;

/// <summary>Finds .NET calls that would make two runs of the same game differ.</summary>
[DiagnosticAnalyzer(LanguageNames.CSharp)]
public sealed class ApiAnalyzer : DiagnosticAnalyzer
{
    public override ImmutableArray<DiagnosticDescriptor> SupportedDiagnostics { get; } = ImmutableArray.Create(
        Rules.Random, Rules.Clock, Rules.Threads, Rules.Delay, Rules.Hash, Rules.Maths, Rules.Console, Rules.Files, Rules.Lambda);

    public override void Initialize(AnalysisContext context)
    {
        context.EnableConcurrentExecution();
        context.ConfigureGeneratedCodeAnalysis(GeneratedCodeAnalysisFlags.None);
        context.RegisterOperationAction(c => Check(c, ((IInvocationOperation)c.Operation).TargetMethod), OperationKind.Invocation);
        context.RegisterOperationAction(c => Check(c, ((IObjectCreationOperation)c.Operation).Constructor), OperationKind.ObjectCreation);
        context.RegisterOperationAction(c => Check(c, ((IPropertyReferenceOperation)c.Operation).Property), OperationKind.PropertyReference);
        context.RegisterOperationAction(Handler, OperationKind.EventAssignment);
    }

    static void Check(OperationAnalysisContext c, ISymbol? s)
    {
        if (s?.ContainingType is not { } t || t.ContainingNamespace?.ToDisplayString() is not { } ns || !ns.StartsWith("System", System.StringComparison.Ordinal)) return;
        var name = s is IMethodSymbol { MethodKind: MethodKind.Constructor } ? $"new {t.Name}()" : $"{t.Name}.{s.Name}";
        DiagnosticDescriptor? rule = (t.Name, s.Name) switch
        {
            ("Random", ".ctor" or "Shared") or ("Guid", "NewGuid") or ("RandomNumberGenerator", _) => Rules.Random,
            ("DateTime" or "DateTimeOffset", "Now" or "UtcNow" or "Today") or ("Stopwatch", ".ctor" or "StartNew" or "GetTimestamp") or ("Environment", "TickCount" or "TickCount64") => Rules.Clock,
            ("Task", "Delay") or ("Thread", "Sleep") => Rules.Delay,
            ("Task", "Run" or "Factory") or ("Parallel" or "ThreadPool" or "Thread", _) => Rules.Threads,
            ("Timer", _) when ns is "System.Threading" or "System.Timers" => Rules.Threads,
            ("HashCode", _) or ("String", "GetHashCode") => Rules.Hash,
            ("Math" or "MathF", "Sin" or "Cos" or "Tan" or "SinCos" or "Asin" or "Acos" or "Atan" or "Atan2" or "Exp" or "Log" or "Pow") => Rules.Maths,
            ("Console", "Write" or "WriteLine") => Rules.Console,
            ("File" or "Directory" or "FileStream" or "StreamReader" or "StreamWriter", _) when ns == "System.IO" => Rules.Files,
            _ => null,
        };
        if (rule != null) c.ReportDiagnostic(Diagnostic.Create(rule, c.Operation.Syntax.GetLocation(), name, s.Name));
    }

    /// <summary>`signal += lambda`, and methods of objects that are not nodes.</summary>
    static void Handler(OperationAnalysisContext c)
    {
        var a = (IEventAssignmentOperation)c.Operation;
        if (!a.Adds || a.EventReference is not IEventReferenceOperation { Event: var e } || !IsNode(e.ContainingType)) return;
        var engine = e.ContainingAssembly?.Name == "Mote.Sdk";
        if (!engine && !(e.Type is INamedTypeSymbol h && h.GetAttributes().Any(x => x.AttributeClass?.Name == "SignalAttribute"))) return;
        var target = a.HandlerValue is IDelegateCreationOperation d ? d.Target : null;
        var named = target switch
        {
            IMethodReferenceOperation m => m.Instance?.Type is { } t && IsNode(t) && m.Method.MethodKind != MethodKind.LocalFunction,
            IAnonymousFunctionOperation => false,
            _ => true,
        };
        if (!named) c.ReportDiagnostic(Diagnostic.Create(Rules.Lambda, a.HandlerValue.Syntax.GetLocation(), e.Name));
    }
    static bool IsNode(ITypeSymbol? t)
    {
        for (; t != null; t = t.BaseType)
            if (t.Name == "Node" && t.ContainingNamespace?.Name == "Mote") return true;
        return false;
    }
}
