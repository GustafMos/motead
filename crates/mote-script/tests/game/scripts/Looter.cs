using System;
using System.Collections.Generic;
using System.Linq;
using Mote;

/// <summary>Rolls on tables with dice that the test chooses.</summary>
public partial class Looter : Node
{
    public class Sure : Cascade { protected override double Chance(LootTier tier, double luck) => tier.Name == "legendary" ? 0.95 : base.Chance(tier, luck); }
    public class OneBag : LootRule
    {
        public override Drop? Roll(LootTable table, double luck, Func<float> dice)
        {
            var all = table.Tiers.SelectMany(t => t.Items.Select(i => new Drop(i.Name, i.Least, t.Name))).ToList();
            return all[(int)(dice() * all.Count)];
        }
    }

    static string With(List<double> dice, Func<Func<float>, Drop?> roll)
    {
        int used = 0;
        var d = roll(() => (float)dice[used++]);
        return $"{(d is { } x ? $"{x.Tier} {x.Item} {x.Count}" : "nothing")}, {used} rolls";
    }
    public string Rolls(string path, List<double> dice) => With(dice, d => Loot.Roll(path, dice: d));
    public string Lucky(string path, List<double> dice) => With(dice, d => Loot.Roll(path, 2, d));
    public string Changed(string path, List<double> dice) => With(dice, d => Loot.Roll<Sure>(path, dice: d));
    public string Replaced(string path, List<double> dice) => With(dice, d => Loot.Roll<OneBag>(path, dice: d));
    public string Fails(string path, List<double> dice)
    {
        try { return Rolls(path, dice); } catch (Exception e) { return e.Message; }
    }
    /// <summary>Which odds are off by more than chance explains.</summary>
    public string Compares(string path, List<double> dice)
    {
        const int Times = 40000;
        var seen = Enumerable.Range(0, Times).Select(_ => Loot.Roll(path)).OfType<Drop>().GroupBy(d => (d.Item, d.Tier)).ToDictionary(g => g.Key, g => (Hits: g.Count(), Sum: g.Sum(d => d.Count)));
        return string.Join("; ", Loot.Odds(path).Where(o => !seen.TryGetValue((o.Item, o.Tier), out var s) || Math.Abs(s.Hits - o.Chance * Times) > 5 * Math.Sqrt(o.Chance * Times) || Math.Abs(s.Sum - o.Average * Times) > 25 * Math.Sqrt(o.Chance * Times)));
    }
}
