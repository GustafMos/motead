using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using Mote.Interop;

namespace Mote;

/// <summary>What a roll gave: <c>drop.Item</c> is the name from the table, <c>drop.Tier</c> the rarity that was hit.</summary>
public readonly record struct Drop(string Item, int Count, string Tier);

/// <summary>One line of a table: an item or, when <see cref="Table"/> is set, another <c>.loot</c> file to roll on.</summary>
public sealed record LootItem(string Name, double Weight, int Least, int Most, bool Table);

/// <summary>A rarity with what can drop there. <see cref="Chance"/> counts only for rolls that got as far as this tier.</summary>
public sealed record LootTier(string Name, double Chance, IReadOnlyList<LootItem> Items);

/// <summary>
/// Random loot. By default the rolls cascade: the first one is for the rarest tier. On a hit the next roll decides which
/// of its items it is, on a miss comes a roll for the tier below, and so on. See LOOT.md for the files.
/// <code>if (Loot.Roll("loot/chest.loot") is { } drop) Give(drop.Item, drop.Count);</code>
/// </summary>
public static class Loot
{
    [NotSaved] static readonly Dictionary<string, (string Text, LootTable Table)> _tables = new();

    /// <summary>One cascade through a <c>.loot</c> file; null when it gave nothing.</summary>
    /// <param name="path">The table.</param>
    /// <param name="luck">Multiplies the chance of every tier but a certain one: 2 makes a rare hit twice as likely.</param>
    /// <param name="dice">Numbers from 0 up to 1, where <see cref="GD.Randf"/> does not fit, such as a generator with a seed for each chest.</param>
    public static Drop? Roll(string path, double luck = 1, Func<float>? dice = null) => Roll<Cascade>(path, luck, dice);

    /// <summary>The same with rules of the game's own, a class that derives from <see cref="Cascade"/> or <see cref="LootRule"/>.</summary>
    public static Drop? Roll<TRule>(string path, double luck = 1, Func<float>? dice = null) where TRule : LootRule, new() =>
        new TRule().Roll(Load(path), luck, dice ?? GD.Randf);

    /// <summary>
    /// What a table gives in the long run with the default rules: the chance of each item in one roll, and how many of it
    /// a roll brings on average. What is missing to 1 is nothing.
    /// </summary>
    public static List<(string Item, string Tier, double Chance, double Average)> Odds(string path, double luck = 1) => new Cascade().Odds(Load(path), luck);

    /// <summary>The table itself. A changed file is read again.</summary>
    public static LootTable Load(string path)
    {
        var text = GD.LoadText(path);
        if (_tables.TryGetValue(path, out var known) && known.Text == text) return known.Table;
        var table = LootTable.Parse(text, path);
        _tables[path] = (text, table);
        return table;
    }
}

/// <summary>Tiers with their items, the rarest first.</summary>
public sealed class LootTable
{
    /// <summary>The tiers of a table that names none of its own.</summary>
    public static readonly IReadOnlyList<(string Name, double Chance)> Usual = [("legendary", 0.01), ("epic", 0.04), ("rare", 0.10), ("uncommon", 0.25), ("common", 1)];

    /// <summary>The file, for messages.</summary>
    public string Name { get; private init; } = "";
    /// <summary>Only tiers that hold something.</summary>
    public IReadOnlyList<LootTier> Tiers { get; private init; } = [];

    /// <summary>Read a table from the text of a <c>.loot</c> file.</summary>
    public static LootTable Parse(string text, string name = "loot table")
    {
        EngineException Bad(string why) => new($"{name}: {why}");
        try
        {
            using var d = JsonDocument.Parse(text, new() { CommentHandling = JsonCommentHandling.Skip, AllowTrailingCommas = true });
            if (d.RootElement.ValueKind != JsonValueKind.Object) throw Bad("a table is { \"legendary\": [\"crown\"], \"common\": [\"bread\"] }");
            var order = Usual;
            if (d.RootElement.TryGetProperty("tiers", out var own))
            {
                if (own.ValueKind != JsonValueKind.Object) throw Bad("\"tiers\" is { \"name\": chance }, the rarest first");
                order = own.EnumerateObject().Select(t => (t.Name, Number(t.Value, 0, 1) ?? throw Bad($"the chance of tier \"{t.Name}\" is a number from 0 to 1"))).ToList();
            }
            foreach (var p in d.RootElement.EnumerateObject())
                if (p.Name != "tiers" && !order.Any(t => t.Name == p.Name)) throw Bad($"no tier \"{p.Name}\"; there are {string.Join(", ", order.Select(t => t.Name))}");
            var tiers = new List<LootTier>();
            foreach (var (tier, chance) in order)
                if (d.RootElement.TryGetProperty(tier, out var items) && Items(items, tier) is { Count: > 0 } l) tiers.Add(new(tier, chance, l));
            return new() { Name = name, Tiers = tiers };
        }
        catch (JsonException e) { throw Bad($"line {e.LineNumber + 1}: {e.Message}"); }

        static double? Number(JsonElement e, double least, double most) => e.ValueKind == JsonValueKind.Number && e.GetDouble() is var n && n >= least && n <= most ? n : null;
        List<LootItem> Items(JsonElement e, string tier) => e.ValueKind switch
        {
            JsonValueKind.Array => e.EnumerateArray().Select(i => i.ValueKind == JsonValueKind.String ? Item(i.GetString()!, default) : throw Bad($"\"{tier}\" lists names; for weights write {{ \"crown\": 1, \"ring\": 3 }}")).ToList(),
            JsonValueKind.Object => e.EnumerateObject().Select(i => Item(i.Name, i.Value)).ToList(),
            _ => throw Bad($"\"{tier}\" is a list of names, or {{ \"name\": weight }}"),
        };
        LootItem Item(string item, JsonElement e)
        {
            double weight = 1;
            int least = 1, most = 1;
            var fine = true;
            void Count(JsonElement c)
            {
                if (c.ValueKind == JsonValueKind.Array && c.GetArrayLength() == 2 && c[0].TryGetWhole(out least) && c[1].TryGetWhole(out most)) { }
                else if (c.TryGetWhole(out least)) most = least;
                else fine = false;
                fine &= least >= 1 && most >= least;
            }
            if (e.ValueKind == JsonValueKind.Object)
                foreach (var p in e.EnumerateObject())
                    if (p.Name == "weight" && Number(p.Value, 0, double.MaxValue) is { } w) weight = w;
                    else if (p.Name == "count") Count(p.Value);
                    else fine = false;
            else if (e.ValueKind != JsonValueKind.Undefined)
                if (Number(e, 0, double.MaxValue) is { } w) weight = w; else fine = false;
            if (!fine || weight <= 0) throw Bad($"\"{item}\" takes a weight above 0, or {{ \"weight\": 2, \"count\": [1, 6] }}");
            return new(item, weight, least, most, item.EndsWith(".loot", StringComparison.Ordinal));
        }
    }
}

/// <summary>How a table is rolled. Derive from it to replace the cascade by something else, and use <c>Loot.Roll&lt;MyRule&gt;(path)</c>.</summary>
public abstract class LootRule
{
    public abstract Drop? Roll(LootTable table, double luck, Func<float> dice);
}

/// <summary>The default: from the rarest tier downwards. Its parts can be changed one by one.</summary>
public class Cascade : LootRule
{
    /// <summary>An item with this name is a miss.</summary>
    public const string Nothing = "nothing";
    const int Deepest = 16;

    public sealed override Drop? Roll(LootTable table, double luck, Func<float> dice) => Roll(table, luck, dice, 0);
    Drop? Roll(LootTable table, double luck, Func<float> dice, int depth)
    {
        foreach (var tier in table.Tiers)
        {
            var chance = Chance(tier, luck);
            // What is certain needs no roll.
            if (chance < 1 && dice() >= (float)chance) continue;
            var item = Pick(tier, dice);
            if (item.Name == Nothing) return null;
            if (item.Table)
            {
                if (depth == Deepest) throw TooDeep(table);
                var inner = Roll(Loot.Load(item.Name), luck, dice, depth + 1);
                // How rare it is was decided by the first table.
                return inner is { } d ? d with { Tier = tier.Name, Count = d.Count * Count(item, dice) } : null;
            }
            return new(item.Name, Count(item, dice), tier.Name);
        }
        return null;
    }
    /// <summary>The chance to stop at this tier, 0..1.</summary>
    protected virtual double Chance(LootTier tier, double luck) => tier.Chance >= 1 ? 1 : Math.Clamp(tier.Chance * luck, 0, 1);
    /// <summary>The roll after a hit: which of the items.</summary>
    protected virtual LootItem Pick(LootTier tier, Func<float> dice)
    {
        if (tier.Items.Count == 1) return tier.Items[0];
        var at = dice() * tier.Items.Sum(i => i.Weight);
        foreach (var i in tier.Items) if ((at -= i.Weight) < 0) return i;
        return tier.Items[^1];
    }
    protected virtual int Count(LootItem item, Func<float> dice) => item.Least == item.Most ? item.Least : item.Least + (int)(dice() * (item.Most - item.Least + 1.0));

    internal List<(string, string, double, double)> Odds(LootTable table, double luck)
    {
        var all = new List<(string Item, string Tier, double Chance, double Average)>();
        void Add(LootTable t, double left, double times, string? under, int depth)
        {
            if (depth > Deepest) throw TooDeep(t);
            foreach (var tier in t.Tiers)
            {
                var hit = left * Chance(tier, luck);
                left -= hit;
                var sum = tier.Items.Sum(i => i.Weight);
                foreach (var i in tier.Items)
                {
                    var (chance, count) = (hit * i.Weight / sum, times * (i.Least + i.Most) / 2.0);
                    if (i.Name == Nothing) continue;
                    if (i.Table) { Add(Loot.Load(i.Name), chance, count, under ?? tier.Name, depth + 1); continue; }
                    var at = all.FindIndex(o => o.Item == i.Name && o.Tier == (under ?? tier.Name));
                    if (at < 0) all.Add((i.Name, under ?? tier.Name, chance, chance * count));
                    else all[at] = (i.Name, all[at].Tier, all[at].Chance + chance, all[at].Average + chance * count);
                }
            }
        }
        Add(table, 1, 1, null, 0);
        return all;
    }
    static EngineException TooDeep(LootTable t) => new($"{t.Name}: tables lead into each other in a circle");
}

static class LootNumbers
{
    public static bool TryGetWhole(this JsonElement e, out int n) { n = 0; return e.ValueKind == JsonValueKind.Number && e.TryGetInt32(out n); }
}
