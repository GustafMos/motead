using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Diagnostics;
using Microsoft.CodeAnalysis.Operations;

namespace Mote.Generators;

/// <summary>
/// For games that several computers play together: finds where the shared game would use something that
/// differs between them, and where something local would change the shared game. Works out by who calls whom
/// which methods run in the shared game and which on one computer. Silent for games without [Local] and [Order].
/// </summary>
[DiagnosticAnalyzer(LanguageNames.CSharp)]
public sealed class SharedAnalyzer : DiagnosticAnalyzer
{
    public override ImmutableArray<DiagnosticDescriptor> SupportedDiagnostics { get; } = ImmutableArray.Create(Rules.ReadsLocal, Rules.WritesShared, Rules.SendsShared, Rules.ReadsPlayer);

    enum Does { Calls, UsesResult, ReadsLocal, ReadsPlayer, WritesShared, Sends }
    readonly struct Fact
    {
        internal readonly Does What;
        internal readonly ISymbol Of;
        internal readonly Location At;
        internal Fact(Does what, ISymbol of, Location at) => (What, Of, At) = (what, of, at);
    }

    public override void Initialize(AnalysisContext context)
    {
        context.EnableConcurrentExecution();
        context.ConfigureGeneratedCodeAnalysis(GeneratedCodeAnalysisFlags.None);
        context.RegisterCompilationStartAction(static c => new Run().Register(c));
    }

    /// <summary>Marked itself, or in a marked class.</summary>
    static bool IsLocal(ISymbol s)
    {
        if (s.Has("LocalAttribute")) return true;
        if (s is IMethodSymbol { AssociatedSymbol: { } p } && p.Has("LocalAttribute")) return true;
        for (var t = s.ContainingType; t != null; t = t.ContainingType) if (t.Has("LocalAttribute")) return true;
        return false;
    }

    /// <summary>Marked [Cache], or in a class that is: filled by anybody, always with the same.</summary>
    static bool IsCache(ISymbol s) => s.Has("CacheAttribute") || s.ContainingType is { } t && t.Has("CacheAttribute");

    sealed class Run
    {
        readonly ConcurrentDictionary<ISymbol, ConcurrentQueue<Fact>> _facts = new(SymbolEqualityComparer.Default);
        readonly ConcurrentDictionary<ISymbol, ConcurrentBag<IMethodSymbol>> _overrides = new(SymbolEqualityComparer.Default);
        /// <summary>Lambdas and methods that are handed to a parameter marked [Order] (true) or [Local].</summary>
        readonly ConcurrentDictionary<ISymbol, bool> _given = new(SymbolEqualityComparer.Default);
        volatile bool _used;

        internal void Register(CompilationStartAnalysisContext c)
        {
            c.RegisterSymbolAction(Method, SymbolKind.Method);
            c.RegisterSymbolAction(x => _used |= x.Symbol.Has("LocalAttribute"), SymbolKind.Field, SymbolKind.Property, SymbolKind.NamedType);
            c.RegisterOperationAction(Invocation, OperationKind.Invocation);
            c.RegisterOperationAction(x => { if (Given(x.Operation) is { } to) _given.TryAdd(((IMethodReferenceOperation)x.Operation).Method.OriginalDefinition, to.Has("OrderAttribute")); else Add(x, Does.Calls, ((IMethodReferenceOperation)x.Operation).Method); }, OperationKind.MethodReference);
            c.RegisterOperationAction(x => { if (((IObjectCreationOperation)x.Operation).Constructor is { } k) Call(x, k); }, OperationKind.ObjectCreation);
            c.RegisterOperationAction(Reference, OperationKind.FieldReference, OperationKind.PropertyReference);
            c.RegisterOperationAction(x => Write(x, ((IAssignmentOperation)x.Operation).Target), OperationKind.SimpleAssignment, OperationKind.CompoundAssignment, OperationKind.CoalesceAssignment);
            c.RegisterOperationAction(x => Write(x, ((IIncrementOrDecrementOperation)x.Operation).Target), OperationKind.Increment, OperationKind.Decrement);
            c.RegisterCompilationEndAction(End);
        }

        void Method(SymbolAnalysisContext c)
        {
            var m = (IMethodSymbol)c.Symbol;
            _used |= m.Has("LocalAttribute") || m.Has("OrderAttribute");
            if (m.OverriddenMethod is { } b) _overrides.GetOrAdd(b.OriginalDefinition, _ => new()).Add(m);
            foreach (var i in m.ContainingType.AllInterfaces)
                if (i.TypeKind == TypeKind.Interface && !i.DeclaringSyntaxReferences.IsEmpty)
                    foreach (var x in i.GetMembers().OfType<IMethodSymbol>())
                        if (SymbolEqualityComparer.Default.Equals(m.ContainingType.FindImplementationForInterfaceMember(x), m)) _overrides.GetOrAdd(x.OriginalDefinition, _ => new()).Add(m);
        }

        void Add(OperationAnalysisContext c, Does what, ISymbol of, SyntaxNode? at = null)
        {
            var from = c.ContainingSymbol;
            if (from is not IMethodSymbol) return;
            // A lambda for a parameter marked [Order] runs in an order, whoever makes it; the same for [Local].
            for (var o = c.Operation; o != null; o = o.Parent)
                if (o is IAnonymousFunctionOperation f && Given(f) is { } to) { from = f.Symbol; _given.TryAdd(from.OriginalDefinition, to.Has("OrderAttribute")); break; }
            _facts.GetOrAdd(from.OriginalDefinition, _ => new()).Enqueue(new(what, of.OriginalDefinition, (at ?? c.Operation.Syntax).GetLocation()));
        }

        static IParameterSymbol? Given(IOperation f)
        {
            var p = f.Parent;
            while (p is IDelegateCreationOperation or IConversionOperation or IParenthesizedOperation) p = p.Parent;
            return p is IArgumentOperation { Parameter: { } to } && (to.Has("OrderAttribute") || to.Has("LocalAttribute")) ? to : null;
        }

        void Call(OperationAnalysisContext c, IMethodSymbol m) => Add(c, m.ReturnsVoid || m.MethodKind == MethodKind.Constructor || c.Operation.Parent is IExpressionStatementOperation ? Does.Calls : Does.UsesResult, m);

        void Invocation(OperationAnalysisContext c)
        {
            var x = (IInvocationOperation)c.Operation;
            var m = x.TargetMethod;
            var t = m.ContainingType;
            if (t.InSdk())
            {
                if (t.Name == "Net") { if (m.Name is "Seat" or "Link" or "On") Add(c, Does.ReadsLocal, m); }
                else if (t.Name is "Input" or "Steam" or "VoiceChat" && !m.ReturnsVoid || t.Name == "Audio" && m.Name.StartsWith("GetMicrophone", StringComparison.Ordinal)) Add(c, Does.ReadsLocal, m);
                // Random numbers come from one shared row.
                else if (t.Name == "GD" && m.Name.StartsWith("Rand", StringComparison.Ordinal) || t.Name == "GD" && m.Name is "Pick" or "Shuffle") Add(c, Does.WritesShared, m);
                else if (IsLocal(m) && !m.ReturnsVoid) Add(c, Does.ReadsLocal, m);
                return;
            }
            if (m.DeclaringSyntaxReferences.IsEmpty)
            {
                // `SendFoo` is written by the generator, which this analyzer cannot see into.
                if (Order(m) is { } order) Add(c, Does.Sends, order);
                else if (Changes(m) && x.Instance is { } on && Held(on) is { } field) Add(c, Does.WritesShared, field);
                return;
            }
            if (m.Has("PerPlayerAttribute")) Add(c, Does.ReadsPlayer, m);
            if (Order(m) is { } o) Add(c, Does.Sends, o);
            else Call(c, m);
        }
        static IMethodSymbol? Order(IMethodSymbol m) => m.Name.StartsWith("Send", StringComparison.Ordinal) && m.ReturnsVoid
            ? m.ContainingType.GetMembers(m.Name.Substring(4)).OfType<IMethodSymbol>().FirstOrDefault(o => o.Has("OrderAttribute")) : null;

        static bool Changes(IMethodSymbol m) => m.ContainingType.Definition().StartsWith("System.Collections.Generic", StringComparison.Ordinal) && m.Name is
            "Add" or "TryAdd" or "Remove" or "RemoveAt" or "RemoveAll" or "RemoveRange" or "RemoveWhere" or "Clear" or "Insert" or "InsertRange" or "AddRange" or "Sort" or "Reverse"
            or "Enqueue" or "Dequeue" or "TryDequeue" or "Push" or "Pop" or "TryPop" or "UnionWith" or "ExceptWith" or "IntersectWith" or "SymmetricExceptWith";

        void Reference(OperationAnalysisContext c)
        {
            var m = ((IMemberReferenceOperation)c.Operation).Member;
            var assigned = c.Operation.Parent is ISimpleAssignmentOperation a && a.Target == c.Operation;
            if (m.ContainingType is { } t && t.InSdk())
            {
                if ((t.Name == "Input" || t.Name == "Audio" && m.Name == "Microphone") && !assigned) Add(c, Does.ReadsLocal, m);
                return;
            }
            // To forget or replace a local value is harmless; to look at it is not.
            if (IsLocal(m)) { if (!assigned && !Fresh(((IMemberReferenceOperation)c.Operation).Instance)) Add(c, Does.ReadsLocal, m); return; }
            if (m.Has("PerPlayerAttribute")) { Add(c, Does.ReadsPlayer, m); return; }
            if (m is not IPropertySymbol p || p.DeclaringSyntaxReferences.IsEmpty) return;
            if (!assigned && p.GetMethod is { } get) Add(c, Does.Calls, get);
            if (p.SetMethod is { } set && (assigned || c.Operation.Parent is IAssignmentOperation or IIncrementOrDecrementOperation)) Add(c, Does.Calls, set);
        }

        void Write(OperationAnalysisContext c, IOperation target)
        {
            if (Held(target) is { } field) Add(c, Does.WritesShared, field, target.Syntax);
        }

        /// <summary>The field or property of the shared game that an expression reaches, or null.</summary>
        static ISymbol? Held(IOperation? o)
        {
            switch (o)
            {
                case IFieldReferenceOperation or IPropertyReferenceOperation:
                    var r = (IMemberReferenceOperation)o;
                    if (r.Member.Has("PerPlayerAttribute") || IsCache(r.Member)) return null;
                    var t = r.Member.ContainingType;
                    if (r is IPropertyReferenceOperation { Property.IsIndexer: true }) return Held(r.Instance);
                    if (IsLocal(r.Member) || t == null || t.IsTupleType) return IsLocal(r.Member) ? null : Held(r.Instance);
                    // `Transform.Origin.X = 1`: what holds the struct decides.
                    if (t.IsValueType && r.Instance != null) return Held(r.Instance);
                    if (Fresh(r.Instance)) return null;
                    if (t.DeclaringSyntaxReferences.IsEmpty) return null;
                    return r.Member;
                case IArrayElementReferenceOperation a: return Held(a.ArrayReference);
                case IConversionOperation v: return Held(v.Operand);
                case IConditionalAccessInstanceOperation:
                    for (var p = o.Parent; p != null; p = p.Parent) if (p is IConditionalAccessOperation k) return Held(k.Operation);
                    return null;
                default: return null;
            }
        }

        /// <summary>An object that was just made here, so nobody else has it yet.</summary>
        static bool Fresh(IOperation? on)
        {
            if (on is IInstanceReferenceOperation i)
            {
                if (i.ReferenceKind == InstanceReferenceKind.ImplicitReceiver) return true;
                return i.SemanticModel?.GetEnclosingSymbol(i.Syntax.SpanStart) is IMethodSymbol { MethodKind: MethodKind.Constructor };
            }
            if (on is not ILocalReferenceOperation l || l.Local.DeclaringSyntaxReferences.FirstOrDefault()?.GetSyntax() is not VariableDeclaratorSyntax { Initializer.Value: { } value }) return false;
            return value is ObjectCreationExpressionSyntax or ImplicitObjectCreationExpressionSyntax or CollectionExpressionSyntax;
        }

        // ------------------------------------------------------------ who runs where

        void End(CompilationAnalysisContext c)
        {
            if (!_used) return;
            static bool Callback(ISymbol m) => m.Name is "_Ready" or "_EnterTree" or "_ExitTree" or "_PhysicsProcess" or "_Process" && m is IMethodSymbol { IsOverride: true };
            var all = _facts.Keys.OfType<IMethodSymbol>().ToList();
            static bool Input(IMethodSymbol m) => m.Name == "_Input" && m.IsOverride || m.Name == "_SharedLoaded";
            // An order that shared code calls itself, without sending it, runs for no player.
            var alone = Reach(all.Where(m => Callback(m) && !IsLocal(m)), orders: true);
            var shared = Reach(all.Where(m => m.Has("OrderAttribute") || _given.TryGetValue(m, out var o) && o || Callback(m) && !IsLocal(m)));
            var local = Reach(all.Where(m => IsLocal(m) || Input(m) || _given.TryGetValue(m, out var o) && !o));
            var said = new HashSet<Location>();
            foreach (var m in shared.Keys)
                foreach (var f in _facts[m])
                {
                    var bad = f.What switch
                    {
                        Does.ReadsLocal => Rules.ReadsLocal,
                        Does.UsesResult when IsLocal(f.Of) => Rules.ReadsLocal,
                        Does.Sends => Rules.SendsShared,
                        _ => null,
                    };
                    if (bad != null && said.Add(f.At)) c.ReportDiagnostic(Diagnostic.Create(bad, f.At, f.What == Does.Sends ? "Send" + f.Of.Name : Name(f.Of), Way(shared, m)));
                }
            foreach (var m in alone.Keys)
                foreach (var f in _facts[m])
                    if (f.What == Does.ReadsPlayer && said.Add(f.At)) c.ReportDiagnostic(Diagnostic.Create(Rules.ReadsPlayer, f.At, Name(f.Of), Way(alone, m)));
            foreach (var m in local.Keys)
                foreach (var f in _facts[m])
                    if ((f.What == Does.WritesShared || f.What is Does.Calls or Does.UsesResult && f.Of.Has("OrderAttribute")) && said.Add(f.At))
                        c.ReportDiagnostic(Diagnostic.Create(Rules.WritesShared, f.At, Name(f.Of), Way(local, m)));
        }
        static string Name(ISymbol s) => $"{s.ContainingType?.Name}.{s.Name}";
        /// <summary>Who called it, back to where it starts.</summary>
        static string Way(Dictionary<ISymbol, ISymbol?> from, ISymbol m)
        {
            var l = new List<string>();
            for (ISymbol? x = m; x != null && l.Count < 6; x = from[x]) l.Add(x.Name);
            return l.Count == 1 ? l[0] : $"{l[0]} (called by {string.Join(", by ", l.Skip(1))})";
        }

        /// <summary>All methods that run when the given ones do, each with who called it. Marked methods stay out of what others reach.</summary>
        Dictionary<ISymbol, ISymbol?> Reach(IEnumerable<IMethodSymbol> roots, bool orders = false)
        {
            var from = new Dictionary<ISymbol, ISymbol?>(SymbolEqualityComparer.Default);
            var todo = new Queue<ISymbol>();
            void Visit(ISymbol m, ISymbol? by)
            {
                if (_facts.ContainsKey(m) && !from.ContainsKey(m)) { from[m] = by; todo.Enqueue(m); }
                if (_overrides.TryGetValue(m, out var o)) foreach (var x in o) if (!from.ContainsKey(x)) Visit(x.OriginalDefinition, by);
            }
            foreach (var r in roots.OrderBy(r => r.ToDisplayString(), StringComparer.Ordinal)) Visit(r.OriginalDefinition, null);
            while (todo.Count > 0)
            {
                var m = todo.Dequeue();
                foreach (var f in _facts[m])
                    if (f.What is Does.Calls or Does.UsesResult && !IsLocal(f.Of) && (orders || !f.Of.Has("OrderAttribute"))) Visit(f.Of, m);
            }
            return from;
        }
    }
}
