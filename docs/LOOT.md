# Random loot

What a chest holds, an enemy drops or a search finds. By default the rolls cascade:

1. The first roll is for the rarest tier.
2. On a hit, the next roll decides **which** item of that tier it is.
3. On a miss, there is a roll for the tier below, and so on down to the most common one.

A table is a `.loot` file, JSON with comments. This is a complete one:

```json
{
  "legendary": ["dragon crown", "sun blade"],
  "rare": ["silver ring", "old map"],
  "common": ["bread", "rope"]
}
```

```csharp
if (Loot.Roll("loot/chest.loot") is { } drop) Give(drop.Item, drop.Count);   // drop.Tier: "legendary"
```

## Tiers

A table that names no tiers has these. The chance counts only for rolls that got as far as the tier; a tier the
table leaves out is skipped without a roll.

| Tier | Chance when reached | In a table with all five |
|---|---|---|
| `legendary` | 0.01 | 1 % |
| `epic` | 0.04 | 4 % |
| `rare` | 0.10 | 9.5 % |
| `uncommon` | 0.25 | 21.4 % |
| `common` | 1 | 64.2 % |

With `tiers` a table has its own, the rarest first. When the last one has a chance below 1, a roll can find nothing.

```json
{
  "tiers": { "relic": 0.02, "good": 0.2, "plain": 0.7 },
  "relic": { "loot/weapons.loot": 1, "bell": 3 },
  "good": { "lamp": 1 },
  "plain": { "coin": { "weight": 5, "count": [1, 20] }, "bread": 1, "nothing": 2 }
}
```

- `["a", "b"]`: all equally likely. `{ "a": 1, "b": 3 }`: weights. `{ "weight": 5, "count": [1, 20] }`: how many as well.
- A name that ends in `.loot` is another table, which is rolled in the same way. The tier in the result is that of the
  first table.
- `nothing` is a miss.

`mote check` finds tiers that do not exist, tables that are missing and numbers that make no sense.

## Luck, seeds, odds

```csharp
Loot.Roll("loot/chest.loot", luck: 1.5);        // every tier but a certain one is 1.5 times as likely when reached
Loot.Roll("loot/chest.loot", dice: MyDice);     // numbers from 0 up to 1 from your own generator, such as one with a seed for each chest
foreach (var (item, tier, chance, average) in Loot.Odds("loot/chest.loot")) GD.Print(tier, " ", item, " ", chance);
```

Without `dice` the numbers come from `GD.Randf()`, so replays, rewinding and games over the network get the same loot.
`Odds` calculates and rolls nothing: use it to balance a table and in tests. While the game runs, a changed file counts
from the next roll on.

## Other rules

A class changes one part of the cascade, or replaces all of it. Name it where you roll:

```csharp
public class Generous : Cascade                                    // one part: the chance, Pick or Count
{
    protected override double Chance(LootTier tier, double luck) => tier.Name == "legendary" ? 0.05 : base.Chance(tier, luck);
}
public class OneBag : LootRule                                     // no cascade: everything in one bag
{
    public override Drop? Roll(LootTable table, double luck, Func<float> dice)
    {
        var all = table.Tiers.SelectMany(t => t.Items.Select(i => new Drop(i.Name, i.Least, t.Name))).ToList();
        return all.Count == 0 ? null : all[(int)(dice() * all.Count)];
    }
}

Loot.Roll<Generous>("loot/chest.loot");
```

A rule is made anew for each roll and remembers nothing. What has to be remembered, such as the misses since the last
legendary item, belongs in a field of a node, which is saved; hand it over as `luck`.
