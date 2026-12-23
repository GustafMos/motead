using System;
using System.Collections.Generic;
using System.Linq;
using Mote;

public enum Good { Fish, Bread, Grain, Timber, Cloth, Remedy }
public enum Kind { House, Quay, Fishery, Farm, Bakery, Sawmill, Weaver, Tavern, Infirmary }
public enum Sky { Clear, Breeze, Rain, Fog, Storm, Cold }
public enum Factor { Fed, Variety, Warmth, Rest, Company, Home, Work, Health, Ties, Memory }
public enum Bond { Partner, Parent, Child, Sibling, Friend, Rival }

public class Tie { public int Other; public Bond Kind; public float Value; }
public class Memory { public string Key = ""; public float Amount; public int Left, Total; public float Now => Amount * Left / Math.Max(1, Total); }

/// <summary>One inhabitant. Everything that moves the mood is kept in F, so the interface can explain it.</summary>
public class Person
{
    public int Id, Age, Face, Home = -1, Job = -1, UnhappyHours, Since;
    public string First = "", Family = "";
    public Kind Likes, Dislikes;
    public float Food = 80, Warmth = 80, Rest = 80, Company = 60, Health = 90, Mood = 62;
    public bool Sick;
    public float[] F = new float[10];
    public List<Tie> Ties = new();
    public List<Memory> Memories = new();
    public string Name => First + " " + Family;
    public bool Adult => Age is >= 15 and < 70;
    public Tie? TieTo(int id) { foreach (var t in Ties) if (t.Other == id) return t; return null; }
    public void Remember(string key, float amount, int hours)
    {
        Memories.RemoveAll(m => m.Key == key);
        Memories.Add(new Memory { Key = key, Amount = amount, Left = hours, Total = hours });
        if (Memories.Count > 4) Memories.RemoveAt(0);
    }
}

public class Building
{
    public int Id, Target, Workers, Residents, Blankets, BuildHours;
    public Kind Kind;
    public float X, Y, Condition = 100, LastOut, SkyFactor = 1, MoodFactor = 1, CareFactor = 1;
    public bool Done => BuildHours <= 0;
}

public class Entry { public int Hour, Person = -1, Serial; public string Key = "", Tone = "info"; public List<string> Args = new(); }
public class Pending { public string Key = ""; public int A = -1, B = -1, Place = -1; public int Options; }
public class Sample { public int People, Mood, Food, Coin, Beds; }

/// <summary>The whole simulation, one step per game hour. It knows nothing of nodes or of the interface.</summary>
public class Town
{
    public const int Days = 10, Goal = 500, Hours = Days * 24;
    public int Hour = 6, Ration = 2, NextPerson, NextBuilding, NextEntry, Arrived, Left, Born, Died, EventHour = 10, LastEventDay = -1, ArrivalBlock;
    public ulong Rng = 1;
    public double Coin = 160;
    public double[] Stock = { 190, 160, 170, 60, 14, 10 };
    public double[] In = new double[6], Out = new double[6], InBefore = new double[6], OutBefore = new double[6];
    public List<Person> People = new();
    public Dictionary<int, Person> ById = new();
    public List<Building> Buildings = new();
    public List<Sky> Weather = new();
    public List<Sample> History = new();
    public List<Entry> Log = new();
    public List<string> Seen = new();
    public Pending? Event;
    public string Outcome = "";

    public int Day => Hour / 24;
    public int Clock => Hour % 24;
    public Sky Now => Weather[Math.Min(Weather.Count - 1, Hour / 6)];
    public bool Working => Clock is >= 7 and < 18;
    public int Beds => Buildings.Where(b => b.Kind == Kind.House && b.Done).Sum(b => 48);
    public double FoodStock => Stock[0] + Stock[1] + Stock[2] * .5;
    public float AverageMood { get { if (People.Count == 0) return 0; float s = 0; foreach (var p in People) s += p.Mood; return s / People.Count; } }

    public static int Slots(Kind k) => k switch { Kind.House => 0, Kind.Quay => 20, Kind.Fishery => 40, Kind.Farm => 40, Kind.Bakery => 16, Kind.Sawmill => 24, Kind.Weaver => 20, Kind.Tavern => 10, _ => 8 };
    public static (int timber, int coin) Cost(Kind k) => k switch { Kind.House => (28, 30), Kind.Quay => (40, 60), Kind.Fishery => (28, 30), Kind.Farm => (22, 30), Kind.Bakery => (18, 35), Kind.Sawmill => (12, 40), Kind.Weaver => (20, 40), Kind.Tavern => (20, 45), _ => (18, 50) };
    public static bool NeedsShore(Kind k) => k is Kind.Quay or Kind.Fishery;
    public static int Lot(Good g) => g switch { Good.Timber => 10, Good.Cloth => 6, Good.Remedy => 4, _ => 40 };
    public static double Price(Good g) => g switch { Good.Fish => .4, Good.Bread => .5, Good.Grain => .3, Good.Timber => 1.2, Good.Cloth => 2.5, _ => 4 };
    static float SkyFor(Kind k, Sky s) => k switch
    {
        Kind.Fishery => s switch { Sky.Breeze => 1.1f, Sky.Rain => .9f, Sky.Fog => .6f, Sky.Storm => 0, Sky.Cold => .8f, _ => 1 },
        Kind.Farm => s switch { Sky.Rain => 1.15f, Sky.Fog => .9f, Sky.Storm => .4f, Sky.Cold => .6f, _ => 1 },
        Kind.Quay => s switch { Sky.Fog => .5f, Sky.Storm => 0, _ => 1 },
        _ => 1
    };

    // ---- random numbers of its own, so that the picture never disturbs the town
    ulong Next() { Rng ^= Rng >> 12; Rng ^= Rng << 25; Rng ^= Rng >> 27; return Rng * 2685821657736338717UL; }
    public float Rnd() => (Next() >> 40) / 16777216f;
    public int Rnd(int n) => (int)(Next() >> 33) % Math.Max(1, n);
    T Pick<T>(IList<T> l) => l[Rnd(l.Count)];

    // ---- beginning
    const string Firsts = "Ada Bram Cora Dirk Elsa Finn Greta Hugo Ida Jonas Klara Lars Mina Nils Olga Piet Runa Sven Tilda Ulf Vera Wim Ylva Anton Berta Caspar Dora Emil Frida Georg Hanne Ivo Jette Knut Lena Magnus Nora Otto Paula Rolf Signe Tjark Uta Viggo Wanda Alma Bo Celia Edda Falk Gesa Henk Inga Jan Kaja Leif Maren Niko Pia Ruben Silke Theo Una Volker";
    const string Families = "Aalders Brandt Claasen Dahl Ebeling Fokker Groot Hansen Iversen Jansen Kramer Lorentz Meyer Nygaard Olsen Petersen Quist Rasmus Sandvik Thorn Uhlen Visser Winter Yde Zander Bakker Carstens Dreyer Engel Falk Gerber Holm Ibsen Juhl Koster Lund Moller Nansen Oster Pauli Reuter Storm Tideman Vos Wulff Adler Boie Dorn Ewald Friis";

    public void Begin(ulong seed)
    {
        Rng = seed * 0x9E3779B97F4A7C15UL + 77; for (int i = 0; i < 8; i++) Next();
        (Kind, float, float, int)[] start = {
            (Kind.Quay, 1192, 742, 20), (Kind.Fishery, 900, 948, 40), (Kind.Farm, 555, 560, 40), (Kind.Bakery, 905, 510, 12), (Kind.Tavern, 1062, 640, 8), (Kind.Infirmary, 1248, 580, 5), (Kind.Sawmill, 1560, 420, 16),
            (Kind.House, 730, 700, 0), (Kind.House, 895, 735, 0), (Kind.House, 1105, 500, 0), (Kind.House, 730, 480, 0), (Kind.House, 1620, 570, 0), (Kind.House, 560, 780, 0) };
        foreach (var (k, x, y, t) in start) Buildings.Add(new Building { Id = NextBuilding++, Kind = k, X = x, Y = y, Target = t });
        Buildings[8].Condition = 58; Buildings[3].Condition = 74;
        var sky = Sky.Clear;
        for (int i = 0; i <= Days * 4 + 4; i++)
        {
            if (i > 3 && Rnd() < .62f) sky = Pick(new[] { Sky.Clear, Sky.Clear, Sky.Breeze, Sky.Breeze, Sky.Rain, Sky.Rain, Sky.Fog });
            Weather.Add(sky);
        }
        int storm = 10 + Rnd(6); Weather[storm - 1] = Sky.Breeze; Weather[storm] = Weather[storm + 1] = Sky.Storm; Weather[storm + 2] = Sky.Rain;
        int cold = 23 + Rnd(6); for (int i = 0; i < 5; i++) Weather[cold + i] = Sky.Cold;
        while (People.Count < 240) AddFamily(0);
        for (int i = 0; i < 300; i++) Meet(Pick(People), Pick(People), Rnd() < .24f ? -30 - Rnd(40) : 25 + Rnd(40));
        Settle(); Staff();
        foreach (var p in People) { Feel(p); p.Mood = Math.Clamp(Goalof(p) + Rnd(14) - 7, 30, 90); }
        Note("log.start", "info", -1, Goal.ToString());
        Record();
    }

    void AddFamily(int since)
    {
        string family = Pick(Families.Split(' ')); var made = new List<Person>();
        int adults = Rnd() < .7f ? 2 : 1, kids = adults == 2 ? Rnd(4) : Rnd() < .25f ? 1 : 0, age = 19 + Rnd(40);
        for (int i = 0; i < adults + kids; i++)
        {
            var p = new Person { Id = NextPerson++, First = Pick(Firsts.Split(' ')), Family = family, Age = i < adults ? age + Rnd(6) : 1 + Rnd(Math.Clamp(age - 18, 1, 17)), Since = since };
            p.Face = Rnd(24); p.Likes = (Kind)(1 + Rnd(8)); do p.Dislikes = (Kind)(1 + Rnd(8)); while (p.Dislikes == p.Likes);
            p.Food = 60 + Rnd(35); p.Company = 40 + Rnd(40); p.Mood = 58; if (i < adults && adults == 1 && Rnd() < .5f) p.Age = 55 + Rnd(25);
            People.Add(p); ById[p.Id] = p; made.Add(p);
        }
        for (int i = 0; i < made.Count; i++) for (int j = 0; j < made.Count; j++)
        {
            if (i == j) continue;
            bool a = i < adults, b = j < adults;
            made[i].Ties.Add(new Tie { Other = made[j].Id, Kind = a && b ? Bond.Partner : a ? Bond.Child : b ? Bond.Parent : Bond.Sibling, Value = 55 + Rnd(40) });
        }
    }

    /// <summary>Two people get to know each other, or a tie changes.</summary>
    public void Meet(Person a, Person b, float by)
    {
        if (a == b) return;
        foreach (var (p, q) in new[] { (a, b), (b, a) })
        {
            var t = p.TieTo(q.Id);
            if (t == null) { if (p.Ties.Count >= 9) return; p.Ties.Add(t = new Tie { Other = q.Id, Kind = by < 0 ? Bond.Rival : Bond.Friend }); }
            t.Value = Math.Clamp(t.Value + by, -100, 100);
            if (t.Kind is Bond.Friend or Bond.Rival) t.Kind = t.Value < 0 ? Bond.Rival : Bond.Friend;
        }
    }

    public Building? At(int id) { foreach (var b in Buildings) if (b.Id == id) return b; return null; }
    public Person? Who(int id) => ById.GetValueOrDefault(id);
    public void Note(string key, string tone = "info", int person = -1, params string[] args)
    {
        Log.Add(new Entry { Hour = Hour, Key = key, Tone = tone, Person = person, Args = args.ToList(), Serial = ++NextEntry });
        if (Log.Count > 240) Log.RemoveAt(0);
    }
    /// <summary>A person inside a text: the interface turns it into a link.</summary>
    public static string Link(Person p) => "@" + p.Id + "|" + p.Name;

    // ---- one hour
    public void Step()
    {
        if (Outcome != "" || Event != null) return;
        Hour++;
        if (Clock == 0) { InBefore = In; OutBefore = Out; In = new double[6]; Out = new double[6]; }
        Settle(); Staff(); Produce(); Eat();
        foreach (var p in People) { Live(p); Feel(p); p.Mood += (Goalof(p) - p.Mood) * .12f; }
        Leave(); Ship(); Social(); Wear();
        if (ArrivalBlock > 0) ArrivalBlock--;
        if (Clock == 5) { EventHour = 8 + Rnd(7); }
        if (Clock == EventHour && LastEventDay != Day && People.Count > 20) { LastEventDay = Day; Draw(); }
        Record();
        if (People.Count == 0) Outcome = "lose";
        else if (People.Count >= Goal) Outcome = "win";
        else if (Hour >= Hours) Outcome = "time";
    }

    void Record() => History.Add(new Sample { People = People.Count, Mood = (int)MathF.Round(AverageMood), Food = (int)FoodStock, Coin = (int)Coin, Beds = Beds });

    void Settle()
    {
        foreach (var b in Buildings) b.Residents = 0;
        foreach (var p in People) { var h = At(p.Home); if (h == null || !h.Done || h.Residents >= 48) p.Home = -1; else h.Residents++; }
        foreach (var p in People)
        {
            if (p.Home >= 0) continue;
            Building? best = null;
            foreach (var t in p.Ties) if (t.Kind <= Bond.Sibling && Who(t.Other) is { Home: >= 0 } kin && At(kin.Home) is { Residents: < 48 } hk) { best = hk; break; }
            if (best == null) foreach (var b in Buildings) if (b.Kind == Kind.House && b.Done && b.Residents < 48 && (best == null || b.Residents < best.Residents)) best = b;
            if (best != null) { p.Home = best.Id; best.Residents++; }
        }
    }

    /// <summary>Workplaces take whom they need: first those who like the trade, and nobody who hates it unless there is no one else.</summary>
    void Staff()
    {
        foreach (var b in Buildings) b.Workers = 0;
        foreach (var p in People)
        {
            if (p.Job < 0) continue;
            var b = At(p.Job);
            if (b == null || !b.Done || !p.Adult || b.Workers >= b.Target) p.Job = -1; else b.Workers++;
        }
        for (int pass = 0; pass < 3; pass++)
            foreach (var b in Buildings)
            {
                if (!b.Done || b.Workers >= b.Target) continue;
                foreach (var p in People)
                {
                    if (b.Workers >= b.Target) break;
                    if (p.Job >= 0 || !p.Adult || (pass == 0 && p.Likes != b.Kind) || (pass == 1 && p.Dislikes == b.Kind)) continue;
                    p.Job = b.Id; b.Workers++;
                }
            }
    }

    public void Assign(Person p, Building b)
    {
        if (b.Workers >= b.Target) { if (b.Target < Slots(b.Kind)) b.Target++; else foreach (var q in People) if (q.Job == b.Id && q != p) { q.Job = -1; break; } }
        p.Job = b.Id; Staff(); Note("log.assign", "info", p.Id, Link(p), "#" + b.Kind);
    }

    void Add(Good g, double n) { Stock[(int)g] += n; In[(int)g] += n; }
    double Take(Good g, double n) { n = Math.Min(n, Stock[(int)g]); Stock[(int)g] -= n; Out[(int)g] += n; return n; }

    void Produce()
    {
        foreach (var b in Buildings)
        {
            if (b.BuildHours > 0) { if (--b.BuildHours == 0) { Note("log.built", "good", -1, "#" + b.Kind); b.Target = Slots(b.Kind) * 3 / 4; } b.LastOut = 0; continue; }
            float hands = 0, mood = 0; int n = 0;
            foreach (var p in People) if (p.Job == b.Id) { n++; mood += p.Mood; if (!p.Sick) hands += 1; }
            b.SkyFactor = SkyFor(b.Kind, Now); b.MoodFactor = n == 0 ? 1 : .55f + mood / n / 140; b.CareFactor = .4f + .6f * b.Condition / 100;
            float work = hands * b.SkyFactor * b.MoodFactor * b.CareFactor;
            if (!Working) { b.LastOut = 0; continue; }
            switch (b.Kind)
            {
                case Kind.Fishery: b.LastOut = work * .29f; Add(Good.Fish, b.LastOut); break;
                case Kind.Farm: b.LastOut = work * .27f; Add(Good.Grain, b.LastOut); break;
                case Kind.Bakery: { var g = Take(Good.Grain, work * .95f); b.LastOut = (float)g * 1.55f; Add(Good.Bread, b.LastOut); break; }
                case Kind.Sawmill: b.LastOut = work * .14f; Add(Good.Timber, b.LastOut); break;
                case Kind.Weaver: b.LastOut = work * .075f; Add(Good.Cloth, b.LastOut); break;
                case Kind.Infirmary: b.LastOut = work * .05f; Add(Good.Remedy, b.LastOut); break;
                case Kind.Quay: b.LastOut = work * .32f; Coin += b.LastOut; break;
                case Kind.Tavern: b.LastOut = work * .2f; Coin += b.LastOut; break;
            }
        }
    }

    public double Need { get { double n = 0; foreach (var p in People) n += p.Age < 15 ? .03 : .05; return n; } }
    void Eat()
    {
        double need = Need;
        double want = need * Ration / 2.0, fish = Take(Good.Fish, Math.Min(want * .5, Stock[0])), bread = Take(Good.Bread, want - fish);
        if (fish + bread < want) fish += Take(Good.Fish, want - fish - bread);
        double raw = 0; if (fish + bread < want) raw = Take(Good.Grain, (want - fish - bread) * 2) / 2;
        double eaten = fish + bread + raw;
        float ratio = need <= 0 ? 0 : (float)(eaten / need); bool both = fish > need * .15 && bread > need * .15;
        foreach (var p in People) { p.Food = Math.Clamp(p.Food - 3 + 4.2f * ratio, 0, 100); p.F[(int)Factor.Variety] = both ? 5 : raw > need * .3 ? -5 : 0; }
        if (ratio < .4 * Ration / 2.0 + .01 && Ration > 0 && Clock == 12) Note("log.empty", "bad");
    }

    void Live(Person p)
    {
        var home = At(p.Home); bool night = Clock is >= 22 or < 6;
        float chill = Now switch { Sky.Cold => 4.5f, Sky.Storm => 3.5f, Sky.Rain => 1.6f, Sky.Fog => 1, _ => .4f } + (night ? .6f : 0);
        float shelter = home == null ? 0 : (home.Blankets > 0 ? 4.6f : 2.2f) * (.4f + .6f * home.Condition / 100);
        p.Warmth = Math.Clamp(p.Warmth - chill + shelter, 0, 100);
        p.Rest = Math.Clamp(p.Rest + (night ? (home == null ? 4 : 9) : p.Job >= 0 && Working ? -4.2f : -1.5f), 0, 100);
        p.Company = Math.Clamp(p.Company - 1.3f, 0, 100);
        if (p.Sick)
        {
            p.Health -= .9f; bool cared = Buildings.Any(b => b.Kind == Kind.Infirmary && b.Done && b.Workers > 0) && Stock[(int)Good.Remedy] >= .1;
            if (cared) Take(Good.Remedy, .06);
            if (Rnd() < (cared ? .1f : .018f)) { p.Sick = false; p.Remember("mem.healed", 6, 36); }
        }
        else
        {
            p.Health += p.Food < 15 ? -1.1f : p.Warmth < 15 ? -.5f : .5f;
            if (Rnd() < (p.Warmth < 25 ? .004f : .0004f) * (p.Age > 60 ? 2 : 1)) { p.Sick = true; Note("log.sick", "bad", p.Id, Link(p)); }
        }
        p.Health = Math.Clamp(p.Health, 0, 100);
        foreach (var m in p.Memories) m.Left--;
        p.Memories.RemoveAll(m => m.Left <= 0);
    }

    void Feel(Person p)
    {
        var f = p.F; var home = At(p.Home);
        f[(int)Factor.Fed] = p.Food < 12 ? -48 : Math.Clamp((p.Food - 58) * .36f, -20, 14);
        f[(int)Factor.Warmth] = p.Warmth < 30 ? (p.Warmth - 30) * .6f - 3 : p.Warmth > 70 ? 3 : 0;
        f[(int)Factor.Rest] = p.Rest < 30 ? (p.Rest - 30) * .35f : p.Rest > 60 ? 2 : 0;
        f[(int)Factor.Company] = Math.Clamp((p.Company - 45) * .16f, -7, 7);
        f[(int)Factor.Home] = home == null ? -14 : home.Condition < 60 ? (home.Condition - 60) * .22f : 4;
        f[(int)Factor.Health] = p.Sick ? -12 : p.Health < 40 ? -6 : 0;
        var job = At(p.Job); float w = job == null ? (p.Adult ? -4 : 2) : job.Kind == p.Likes ? 9 : job.Kind == p.Dislikes ? -9 : 1, k = 0;
        foreach (var t in p.Ties)
        {
            var q = Who(t.Other); if (q == null) continue;
            if (t.Kind == Bond.Partner) k += 3; else if (t.Kind == Bond.Friend && t.Value > 40) k += 1;
            else if (t.Kind == Bond.Rival && ((q.Job == p.Job && p.Job >= 0) || (q.Home == p.Home && p.Home >= 0))) k -= 5;
        }
        f[(int)Factor.Work] = w; f[(int)Factor.Ties] = Math.Clamp(k, -10, 6);
        float mem = 0; foreach (var m in p.Memories) mem += m.Now; f[(int)Factor.Memory] = Math.Clamp(mem, -25, 18);
    }
    static float Goalof(Person p) { float s = 40; foreach (var x in p.F) s += x; return Math.Clamp(s, 0, 100); }

    void Leave()
    {
        var gone = new List<(Person, bool)>();
        foreach (var p in People)
        {
            if (p.Health <= 0) { gone.Add((p, true)); continue; }
            p.UnhappyHours = p.Mood < 22 ? p.UnhappyHours + 1 : Math.Max(0, p.UnhappyHours - 2);
            if (p.UnhappyHours > 14 && p.Age >= 15 && Rnd() < .12f) gone.Add((p, false));
        }
        foreach (var p in People.Where(q => q.Age < 15 && q.UnhappyHours > 14 && !q.Ties.Any(t => t.Kind == Bond.Parent && ById.ContainsKey(t.Other))).ToList()) gone.Add((p, false));
        int n = 0; Person? first = null;
        foreach (var (p, dead) in gone)
        {
            if (!ById.ContainsKey(p.Id)) continue;
            Remove(p); if (dead) { Died++; Note("log.died", "bad", -1, p.Name, "$cause." + (p.Sick ? "ill" : "hunger")); }
            else
            {
                n++; first ??= p; Left++;
                foreach (var t in p.Ties) if (t.Kind is Bond.Partner or Bond.Child && Who(t.Other) is { } q && q.Mood < 45 && (t.Kind == Bond.Child ? q.Age < 15 : true)) { Remove(q); Left++; n++; }
            }
        }
        if (first != null) { int why = 0; for (int i = 1; i < 10; i++) if (first.F[i] < first.F[why]) why = i; Note(n > 1 ? "log.leftmany" : "log.left", "bad", -1, first.Name, "$why." + (Factor)why, (n - 1).ToString()); }
    }

    public void Remove(Person p)
    {
        if (!ById.Remove(p.Id)) return;
        People.Remove(p);
        foreach (var t in p.Ties) if (Who(t.Other) is { } q) { q.Ties.RemoveAll(x => x.Other == p.Id); if (t.Value > 40) q.Remember("mem.lost", -9, 48); }
    }

    void Ship()
    {
        if (Clock is not (10 or 16)) return;
        var quay = Buildings.Where(b => b.Kind == Kind.Quay && b.Done && b.Workers > 0).OrderByDescending(b => b.Workers).FirstOrDefault();
        if (quay == null || People.Count == 0) return;
        if (Now == Sky.Storm) { Note("log.noship", "bad"); return; }
        if (ArrivalBlock > 0) return;
        float call = (AverageMood - 44) * .55f * (Now == Sky.Fog ? .5f : 1) * (.5f + .5f * quay.Workers / 20f); int free = Beds - People.Count;
        if (call < 1) { Note("log.badname", "bad"); return; }
        if (free <= 0) { Note("log.nobeds", "bad"); return; }
        int before = People.Count, want = Math.Min((int)call, free); 
        while (People.Count - before < want) AddFamily(Hour);
        int n = People.Count - before; Arrived += n;
        for (int i = before; i < People.Count; i++) if (Rnd() < .5f) Meet(People[i], People[Rnd(before)], 20 + Rnd(30));
        Note("log.ship", "good", People[before].Id, n.ToString(), Link(People[before])); Settle(); Staff();
    }

    void Social()
    {
        if (Clock is >= 18 and < 23)
        {
            int seats = 0; foreach (var b in Buildings) if (b.Kind == Kind.Tavern && b.Done) seats += (int)(b.Workers * 12 * b.CareFactor);
            int start = Rnd(People.Count);
            for (int i = 0; i < People.Count && seats > 0; i++) { var p = People[(start + i) % People.Count]; if (p.Age < 15 || p.Company > 85) continue; p.Company = Math.Min(100, p.Company + 26); seats--; }
            foreach (var p in People) if (p.Age < 15) p.Company = Math.Min(100, p.Company + 8);
        }
        if (Clock != 20) return;
        for (int i = 0; i < People.Count / 5; i++)
        {
            var a = Pick(People); Person? b = null;
            for (int t = 0; t < 12 && b == null; t++) { var q = Pick(People); if (q != a && (q.Job == a.Job || q.Home == a.Home)) b = q; }
            if (b == null) continue;
            bool sour = a.Mood + b.Mood < 90 || Rnd() < .14f; Meet(a, b, sour ? -14 - Rnd(14) : 10 + Rnd(14));
        }
        foreach (var p in People.ToList())
        {
            if (p.Age is < 20 or > 44 || p.Mood < 60 || Rnd() > .05f) continue;
            var t = p.Ties.FirstOrDefault(x => x.Kind == Bond.Partner); if (t == null || Who(t.Other) is not { } q || p.Id > q.Id) continue;
            var c = new Person { Id = NextPerson++, First = Pick(Firsts.Split(' ')), Family = p.Family, Age = 0, Face = Rnd(24), Home = p.Home, Since = Hour, Likes = p.Likes, Dislikes = q.Dislikes == p.Likes ? p.Dislikes : q.Dislikes };
            People.Add(c); ById[c.Id] = c; Born++;
            foreach (var x in new[] { p, q }) { x.Ties.Add(new Tie { Other = c.Id, Kind = Bond.Child, Value = 90 }); c.Ties.Add(new Tie { Other = x.Id, Kind = Bond.Parent, Value = 90 }); x.Remember("mem.birth", 14, 72); }
            Note("log.born", "good", c.Id, Link(c), Link(p), Link(q));
        }
    }

    void Wear()
    {
        foreach (var b in Buildings)
        {
            if (!b.Done) continue;
            if (b.Blankets > 0) b.Blankets--;
            float w = Now == Sky.Storm ? (b.Kind is Kind.Quay or Kind.Fishery ? 2.6f : 1.4f) * (.5f + Rnd()) : .17f;
            float was = b.Condition; b.Condition = Math.Max(5, b.Condition - w);
            if (was >= 50 && b.Condition < 50) Note("log.worn", "bad", -1, "#" + b.Kind);
        }
    }

    // ---- what the player does
    public void SetTarget(Building b, int n) { b.Target = Math.Clamp(n, 0, Slots(b.Kind)); Staff(); }
    public bool CanBuild(Kind k) => Stock[(int)Good.Timber] >= Cost(k).timber && Coin >= Cost(k).coin;
    public Building Build(Kind k, float x, float y)
    {
        var (t, c) = Cost(k); Take(Good.Timber, t); Coin -= c;
        var b = new Building { Id = NextBuilding++, Kind = k, X = x, Y = y, BuildHours = 9 }; Buildings.Add(b);
        Note("log.begin", "info", -1, "#" + k); return b;
    }
    public void Demolish(Building b) { Buildings.Remove(b); Stock[(int)Good.Timber] += Cost(b.Kind).timber / 2; Note("log.demolish", "info", -1, "#" + b.Kind); Settle(); Staff(); }

    /// <summary>What a lot of goods would do at a building: a text key, or empty when it is of no use there.</summary>
    public string Use(Good g, Building b)
    {
        if (!b.Done) return g == Good.Timber ? "use.hurry" : "";
        if (g == Good.Timber && b.Condition < 97) return "use.repair";
        if (b.Kind == Kind.Quay) return "use.sell";
        if (b.Kind == Kind.House) return g switch { Good.Cloth => "use.blankets", Good.Fish or Good.Bread => "use.supper", Good.Remedy => "use.cure", _ => "" };
        if (b.Kind == Kind.Tavern && g is Good.Fish or Good.Bread && b.Kind == Kind.Tavern) return "use.feast";
        if (b.Kind == Kind.Infirmary && g == Good.Remedy) return "use.cure";
        return "";
    }
    public bool Deliver(Good g, Building b)
    {
        string use = Use(g, b); int lot = Lot(g);
        if (use == "" || Stock[(int)g] < lot) return false;
        Take(g, lot);
        switch (use)
        {
            case "use.hurry": b.BuildHours = Math.Max(1, b.BuildHours - 5); break;
            case "use.repair": b.Condition = Math.Min(100, b.Condition + 45); break;
            case "use.sell": Coin += Math.Round(lot * Price(g)); break;
            case "use.blankets": b.Blankets = 72; foreach (var p in People) if (p.Home == b.Id) { p.Warmth = Math.Min(100, p.Warmth + 25); p.Remember("mem.blanket", 5, 48); } break;
            case "use.supper": foreach (var p in People) if (p.Home == b.Id) { p.Food = Math.Min(100, p.Food + 25); p.Remember("mem.supper", 8, 36); } break;
            case "use.feast": foreach (var p in People) p.Remember("mem.feast", 5, 30); break;
            case "use.cure": int n = 6; foreach (var p in People) if (p.Sick && n > 0 && (b.Kind == Kind.Infirmary || p.Home == b.Id)) { p.Sick = false; p.Remember("mem.healed", 6, 36); n--; } break;
        }
        Note("log." + use, "good", -1, lot.ToString(), "$good." + g, "#" + b.Kind); return true;
    }
    public bool Gift(Good g, Person p)
    {
        int n = g is Good.Remedy or Good.Cloth or Good.Timber ? 1 : 3; if (Stock[(int)g] < n) return false;
        Take(g, n); if (g == Good.Remedy) p.Sick = false; if (g is Good.Fish or Good.Bread or Good.Grain) p.Food = 100; if (g == Good.Cloth) p.Warmth = 100;
        p.Remember("mem.gift", 12, 48); Note("log.gift", "good", p.Id, Link(p), "$good." + g); return true;
    }
    public double BuyPrice(Good g) => Math.Ceiling(Lot(g) * Price(g) * 1.8);
    public bool Buy(Good g)
    {
        if (Coin < BuyPrice(g) || !Buildings.Any(b => b.Kind == Kind.Quay && b.Done)) return false;
        Coin -= BuyPrice(g); Add(g, Lot(g)); Note("log.buy", "info", -1, Lot(g).ToString(), "$good." + g, BuyPrice(g).ToString()); return true;
    }

    // ---- events
    void Draw()
    {
        var pool = new List<Pending>(); int from = Rnd(People.Count);
        void Offer(string k, int n, int a = -1, int b = -1, int place = -1) { if (!Seen.Contains(k)) pool.Add(new Pending { Key = k, Options = n, A = a, B = b, Place = place }); }
        for (int i = 0; i < People.Count; i++)
        {
            var p = People[(from + i) % People.Count];
            foreach (var t in p.Ties)
            {
                if (Who(t.Other) is not { } q) continue;
                if (t.Kind == Bond.Friend && t.Value > 50 && p.Adult && q.Adult && Math.Abs(p.Age - q.Age) < 14 && p.Family != q.Family && !p.Ties.Any(x => x.Kind == Bond.Partner) && !q.Ties.Any(x => x.Kind == Bond.Partner) && !pool.Any(x => x.Key == "wedding")) Offer("wedding", 3, p.Id, q.Id);
                if (t.Kind == Bond.Rival && t.Value < -40 && p.Job >= 0 && p.Job == q.Job && !pool.Any(x => x.Key == "feud")) Offer("feud", 3, p.Id, q.Id, p.Job);
                if (t.Kind == Bond.Parent && p.Age is > 3 and < 10 && !pool.Any(x => x.Key == "lost")) Offer("lost", 2, p.Id, q.Id);
            }
        }
        var worst = Buildings.Where(b => b.Done).OrderBy(b => b.Condition).First();
        Offer("fire", 2, -1, -1, worst.Id);
        if (Day > 0) Offer("smuggler", 3);
        if (Day > 1) { Offer("fever", 3); Offer("tax", 3); }
        if (Now is Sky.Clear or Sky.Breeze) Offer("whale", 2);
        if (Now is Sky.Storm or Sky.Rain or Sky.Fog && Day > 0) Offer("wreck", 3);
        Offer("players", 2);
        if (pool.Count == 0) { Seen.Clear(); return; }
        Event = Now == Sky.Storm && pool.FirstOrDefault(p => p.Key == "wreck") is { } w ? w : Pick(pool); Seen.Add(Event.Key);
    }

    public bool CanChoose(int o)
    {
        if (Event == null || o < 0 || o >= Event.Options) return false;
        return (Event.Key, o) switch
        {
            ("wedding", 0) => FoodStock >= 60 && Coin >= 20, ("feud", 1) => Coin >= 15, ("smuggler", 0) => Coin >= 25, ("fever", 0) => Stock[5] >= 6, ("fever", 1) => FoodStock >= 60,
            ("tax", 0) => Coin >= 60, ("tax", 1) => Stock[0] >= 70, ("players", 0) => Coin >= 25, _ => true
        };
    }

    public void Choose(int o)
    {
        if (!CanChoose(o)) return;
        var e = Event!; var a = Who(e.A); var b = Who(e.B); var at = At(e.Place); Event = null; string result = "ev." + e.Key + ".r" + o;
        void All(string key, float n, int h) { foreach (var p in People) p.Remember(key, n, h); }
        void Food(double n) { n -= Take(Good.Fish, n / 2); Take(Good.Bread, n); }
        switch (e.Key, o)
        {
            case ("wedding", 0): Food(60); Coin -= 20; All("mem.wedding", 7, 36); Wed(a!, b!); break;
            case ("wedding", 1): Wed(a!, b!); break;
            case ("wedding", 2): a!.Remember("mem.forbid", -20, 72); b!.Remember("mem.forbid", -20, 72); break;
            case ("feud", 0): b!.Job = -1; b.Remember("mem.moved", -6, 24); Staff(); break;
            case ("feud", 1): Coin -= 15; Meet(a!, b!, 80); break;
            case ("feud", 2): Meet(a!, b!, -30); a!.Remember("mem.brawl", -12, 48); b!.Remember("mem.brawl", -12, 48); at!.Condition = Math.Max(5, at.Condition - 20); break;
            case ("lost", 0): foreach (var p in People) if (p.Adult) p.Rest = Math.Max(0, p.Rest - 25); b!.Remember("mem.found", 18, 72); All("mem.search", 3, 30); break;
            case ("lost", 1): if (Rnd() < .5f) { b!.Remember("mem.found", 12, 48); result += "a"; } else { a!.Health = 25; a.Sick = true; b!.Remember("mem.alone", -22, 72); result += "b"; } break;
            case ("fire", 0): at!.Condition = Math.Max(5, at.Condition - 15); foreach (var p in People) if (p.Adult) p.Rest = Math.Max(0, p.Rest - 20); break;
            case ("fire", 1): at!.Condition = Math.Max(5, at.Condition - 60); All("mem.fire", -4, 36); break;
            case ("smuggler", 0): Coin -= 25; Add(Good.Cloth, 20); break;
            case ("smuggler", 1): Coin += 35; foreach (var p in People) if (Rnd() < .3f) p.Remember("mem.snitch", -7, 36); break;
            case ("fever", 0): Take(Good.Remedy, 6); Fall(4); break;
            case ("fever", 1): Food(60); Fall(10); break;
            case ("fever", 2): Fall(26); break;
            case ("tax", 0): Coin -= 60; break;
            case ("tax", 1): Take(Good.Fish, 70); break;
            case ("tax", 2): ArrivalBlock = 30; All("mem.proud", 3, 24); break;
            case ("whale", 0): Add(Good.Fish, 130); if (People.FirstOrDefault(p => p.Job >= 0 && At(p.Job)?.Kind == Kind.Fishery) is { } f && Rnd() < .45f) { f.Health = 30; f.Sick = true; Note("log.hurt", "bad", f.Id, Link(f)); } break;
            case ("whale", 1): All("mem.whale", 5, 30); break;
            case ("wreck", 0): { int n = People.Count; while (People.Count < n + 14) AddFamily(Hour); Arrived += People.Count - n; for (int i = n; i < People.Count; i++) People[i].Remember("mem.saved", 14, 72); Settle(); Staff(); break; }
            case ("wreck", 1): { int n = People.Count; while (People.Count < n + 5) AddFamily(Hour); Arrived += People.Count - n; Coin += 20; Settle(); break; }
            case ("wreck", 2): All("mem.turned", -7, 48); Coin += 30; break;
            case ("players", 0): Coin -= 25; All("mem.players", 7, 36); foreach (var p in People) p.Company = Math.Min(100, p.Company + 25); break;
        }
        Note(result, "info", a?.Id ?? -1, a == null ? "" : Link(a), b == null ? "" : Link(b), at == null ? "" : "#" + at.Kind);
        foreach (var p in People) Feel(p);
    }
    void Wed(Person a, Person b) { a.TieTo(b.Id)!.Kind = Bond.Partner; b.TieTo(a.Id)!.Kind = Bond.Partner; b.Family = a.Family; a.Remember("mem.married", 18, 96); b.Remember("mem.married", 18, 96); b.Home = a.Home; }
    void Fall(int n) { for (int i = 0; i < n; i++) { var p = Pick(People); p.Sick = true; } }

    /// <summary>A number over everything, to compare two runs.</summary>
    public string Print()
    {
        ulong h = 1469598103934665603UL; void Mix(long v) { h ^= (ulong)v; h *= 1099511628211UL; }
        Mix(Hour); Mix((long)Rng); Mix((long)(Coin * 1000)); foreach (var s in Stock) Mix((long)(s * 1000));
        foreach (var p in People) { Mix(p.Id); Mix(p.Home); Mix(p.Job); Mix((long)(p.Mood * 1000)); Mix((long)(p.Food * 1000)); Mix((long)(p.Health * 1000)); foreach (var t in p.Ties) { Mix(t.Other); Mix((long)(t.Value * 10)); } }
        foreach (var b in Buildings) { Mix((long)(b.X * 10)); Mix((long)(b.Condition * 1000)); Mix(b.Target); }
        return h.ToString("x16");
    }
}
