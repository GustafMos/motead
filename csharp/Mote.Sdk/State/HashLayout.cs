using System;
using System.Collections.Generic;
using System.Diagnostics.CodeAnalysis;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Mote.State;

/// <summary>
/// Exact order of dictionaries and hash sets. They enumerate by internal slot, and items added after
/// a removal fill the freed slots first. A restored copy without those gaps would later enumerate in
/// another order than the original, so a rewound game could take another course. The gaps are read
/// and rebuilt through classes with the same field layout as .NET's own; <see cref="Works"/> proves
/// at start that they fit, and without that only the order at the time of saving is kept.
/// </summary>
internal static class HashLayout
{
#pragma warning disable CS0649, CS0169, CS0414 // written and read through Unsafe.As
    internal struct DictEntry<K, V> { public uint Hash; public int Next; public K Key; public V Value; }
    internal struct SetEntry<T> { public int Hash; public int Next; public T Value; }

    // The runtime orders fields by kind, so these only need the same kinds in the same order. FastMod
    // exists on 64 bit alone, and only dictionaries have Keys and Values.
    sealed class Set64<E> { public int[]? Buckets; public E[]? Entries; public ulong FastMod; public int Count, FreeList, FreeCount, Version; public object? Comparer; }
    sealed class Set32<E> { public int[]? Buckets; public E[]? Entries; public int Count, FreeList, FreeCount, Version; public object? Comparer; }
    sealed class Map64<E> { public int[]? Buckets; public E[]? Entries; public ulong FastMod; public int Count, FreeList, FreeCount, Version; public object? Comparer, Keys, Values; }
    sealed class Map32<E> { public int[]? Buckets; public E[]? Entries; public int Count, FreeList, FreeCount, Version; public object? Comparer, Keys, Values; }
#pragma warning restore

    internal delegate ref int NextOf<E>(ref E e);
    static ref int DictNext<K, V>(ref DictEntry<K, V> e) => ref e.Next;
    static ref int SetNext<T>(ref SetEntry<T> e) => ref e.Next;
    const int FreeBase = -3;

    /// <summary>Count, FreeList and FreeCount, which are neighbours, and the arrays.</summary>
    static Span<int> Fields<E>(object o, out int[]? buckets, out Span<E> entries)
    {
        ref int count = ref Unsafe.NullRef<int>();
        E[]? items;
        if (o is System.Collections.IDictionary)
        {
            if (IntPtr.Size == 8) { var m = Unsafe.As<Map64<E>>(o); (buckets, items) = (m.Buckets, m.Entries); count = ref m.Count; }
            else { var m = Unsafe.As<Map32<E>>(o); (buckets, items) = (m.Buckets, m.Entries); count = ref m.Count; }
        }
        else if (IntPtr.Size == 8) { var s = Unsafe.As<Set64<E>>(o); (buckets, items) = (s.Buckets, s.Entries); count = ref s.Count; }
        else { var s = Unsafe.As<Set32<E>>(o); (buckets, items) = (s.Buckets, s.Entries); count = ref s.Count; }
        // Made by hand: indexing the array would check its element type, which is not really E.
        entries = items == null ? default : MemoryMarshal.CreateSpan(ref MemoryMarshal.GetArrayDataReference(items), items.Length);
        return MemoryMarshal.CreateSpan(ref count, 3);
    }

    /// <summary>Free slots in the order in which they will be used, or null when there are none.</summary>
    static int[]? Gaps<E>(object o, NextOf<E> next)
    {
        var c = Fields<E>(o, out _, out var entries);
        if (c[2] == 0 || entries.IsEmpty) return null;
        var gaps = new int[c[2]];
        for (int i = 0, at = c[1]; i < gaps.Length; i++)
        {
            gaps[i] = at;
            at = FreeBase - next(ref entries[at]);
        }
        return gaps;
    }
    /// <summary>Move the items of a freshly filled collection apart, so that it has these gaps.</summary>
    static void Open<E>(object o, NextOf<E> next, int[] gaps)
    {
        var c = Fields<E>(o, out var buckets, out var entries);
        if (buckets == null || entries.IsEmpty) return;
        int items = c[0], total = items + gaps.Length;
        var free = new bool[total];
        foreach (var g in gaps) free[g] = true;
        var to = new int[items];
        for (int slot = 0, i = 0; slot < total; slot++)
            if (!free[slot]) to[i++] = slot;
        for (var i = items - 1; i >= 0; i--)
        {
            entries[to[i]] = entries[i];
            ref var n = ref next(ref entries[to[i]]);
            if (n >= 0) n = to[n];
        }
        foreach (ref var b in buckets.AsSpan())
            if (b > 0) b = to[b - 1] + 1;
        for (var i = 0; i < gaps.Length; i++)
        {
            entries[gaps[i]] = default!;
            next(ref entries[gaps[i]]) = FreeBase - (i + 1 < gaps.Length ? gaps[i + 1] : -1);
        }
        c[0] = total;
        c[1] = gaps[0];
        c[2] = gaps.Length;
    }

    internal static int[]? Gaps<K, V>(Dictionary<K, V> d) where K : notnull => Works ? Gaps<DictEntry<K, V>>(d, DictNext) : null;
    internal static int[]? Gaps<T>(HashSet<T> s) => Works ? Gaps<SetEntry<T>>(s, SetNext) : null;
    internal static void Open<K, V>(Dictionary<K, V> d, int[] gaps) where K : notnull { if (Works) Open<DictEntry<K, V>>(d, DictNext, gaps); }
    internal static void Open<T>(HashSet<T> s, int[] gaps) { if (Works) Open<SetEntry<T>>(s, SetNext, gaps); }

    /// <summary>What went wrong when <see cref="Works"/> is false.</summary>
    internal static string Problem = "";
    internal static readonly bool Works = Check();
    // Trimming would drop fields that look unused and so move the others.
    [DynamicDependency(DynamicallyAccessedMemberTypes.NonPublicFields, typeof(Dictionary<,>))]
    [DynamicDependency(DynamicallyAccessedMemberTypes.NonPublicFields, typeof(HashSet<>))]
    [DynamicDependency(DynamicallyAccessedMemberTypes.PublicFields, typeof(Set32<>))]
    [DynamicDependency(DynamicallyAccessedMemberTypes.PublicFields, typeof(Map32<>))]
    [DynamicDependency(DynamicallyAccessedMemberTypes.PublicFields, typeof(Set64<>))]
    [DynamicDependency(DynamicallyAccessedMemberTypes.PublicFields, typeof(Map64<>))]
    static bool Check()
    {
        try
        {
            static void Change(ICollection<int> c, Action<int> add) { foreach (var x in new[] { 90, 91, 92, 93 }) { add(x); if (x == 92) c.Remove(4); } }
            var (s, d) = (new HashSet<int>(), new Dictionary<int, string>());
            for (var i = 0; i < 9; i++) { s.Add(i * 7); d.Add(i * 7, "" + i); }
            foreach (var x in new[] { 14, 0, 35 }) { s.Remove(x); d.Remove(x); }
            var gs = Gaps<SetEntry<int>>(s, SetNext)!;
            var gd = Gaps<DictEntry<int, string>>(d, DictNext)!;
            if (string.Join(",", gs) != "5,0,2" || string.Join(",", gd) != "5,0,2") { Problem = $"gaps {string.Join(",", gs)} and {string.Join(",", gd)}"; return false; }
            var (s2, d2) = (new HashSet<int>(9), new Dictionary<int, string>(9));
            foreach (var x in s) s2.Add(x);
            foreach (var (k, v) in d) d2.Add(k, v);
            Open<SetEntry<int>>(s2, SetNext, gs);
            Open<DictEntry<int, string>>(d2, DictNext, gd);
            foreach (var x in s) if (!s2.Contains(x) || d2[x] != d[x]) { Problem = "lost items"; return false; }
            foreach (var x in new[] { s, s2 }) Change(x, y => x.Add(y));
            foreach (var x in new[] { d, d2 }) Change(new HashSet<int>(), y => x.Add(y, "n"));
            Problem = $"{string.Join(",", s)} | {string.Join(",", s2)} | {string.Join(",", d)} | {string.Join(",", d2)}";
            return string.Join(",", s) == string.Join(",", s2) && string.Join(",", d) == string.Join(",", d2);
        }
        catch (Exception e) { Problem = e.Message; return false; }
    }
}
