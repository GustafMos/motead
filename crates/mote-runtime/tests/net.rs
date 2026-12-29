//! Several running games that play one game together, over connections of every quality.

use mote_core::world::Level;
use mote_core::Value;
use mote_net::local::{LocalNet, Weather};
use mote_runtime::{Game, Options};
use std::path::{Path, PathBuf};
use std::rc::Rc;

const TOML: &str = "name = \"Town\"\ntick_rate = 60\n";
const SCENE: &str = "[Node3D] Main\n  [Node] Town\n    script = \"Town\"\n    process_mode = \"always\"\n  [Node3D] Houses\n  [Node3D] Yard\n    groups = [\"local_children\"]\n  [Camera3D] Eye\n    position = [0, 5, 0]\n";
const SCRIPT: &str = r#"
public class Person
{
    public string Name = "";
    public float Fed = 1;
    public Vector3 At;
    public Person? Friend;
    [Local] public int Ring = 7;
}
public partial class Town : Node
{
    public List<Person> People = new();
    public Dictionary<int, string> Owners = new();
    public HashSet<int> Marks = new();
    public Dictionary<int, int> Chosen = new();
    public List<string> Log = new();
    public int Gold = 100, Beats;
    static readonly List<int> Rolls = new();
    [Local] public int Looking = 3, Loaded;
    [Local] Person? _focus;
    [Local] public string LookingAt = "";
    [Cache] readonly Dictionary<int, float> _far = new();

    public override void _Ready()
    {
        for (var i = 0; i < 40; i++) People.Add(new Person { Name = "P" + i, At = new(GD.Randf() * 50, 0, GD.Randf() * 50) });
        foreach (var p in People) p.Friend = GD.Pick(People);
    }
    public override void _PhysicsProcess(double delta)
    {
        Look();
        if (Net.Waiting()) return;
        Beats++;
        foreach (var p in People)
        {
            p.Fed = Mathf.Max(0, p.Fed - (float)delta * 0.01f);
            p.At = p.At.MoveToward(p.Friend!.At, (float)delta);
            if (GD.Randf() < 0.002f) { p.Friend = GD.Pick(People); Marks.Add(GD.RandRange(0, 500)); Marks.Remove(GD.RandRange(0, 500)); Rolls.Add(GD.RandRange(1, 20)); if (Rolls.Count > 50) Rolls.RemoveAt(0); }
        }
        if (Beats % 200 == 0) { var n = new Node3D { Name = "H" + Beats, Position = People[0].At }; GetNode("../Houses").AddChild(n); if (GetNode("../Houses").GetChildCount() > 5) GetNode("../Houses").GetChild(0).QueueFree(); }
    }
    [Local] void Look()
    {
        Looking++;
        GetNode<Camera3D>("../Eye").Position = new(Looking, 5, Net.Seat());
        _focus ??= People[Net.Seat()];
        _focus.Ring = Looking;
        LookingAt = _focus.Name;
        // Worked out for whom this player looks at, so other ones on every computer.
        Far(Looking % 40);
        if (Looking % 50 == 0) GetNode("../Yard").AddChild(new Node3D { Name = "bird" + Looking });
    }
    float Far(int who) { if (!_far.TryGetValue(who, out var d)) _far[who] = d = People[who].At.Length(); return d; }
    [Local] public void _SharedLoaded() { Loaded++; _focus = null; }

    [Order] public void Choose(int person) => Chosen[Net.By] = person;
    [Order] public void Build(string what, Vector3 at, int cost = 10)
    {
        if (Gold < cost) return;
        Gold -= cost;
        Owners[Owners.Count] = $"{what}@{at.X}:{Net.By}";
    }
    [Order] public void Feed(List<int> who) { foreach (var i in who) People[i].Fed += 0.1f; }
    [Order] public void Again() => SendBuildInside();
    [Order] public void BuildInside() => Log.Add($"inside {Net.By}");
    public void Hidden() => Log.Add("never");
    [Order] public void _PlayerJoined(int seat, string name) => Log.Add($"+{seat}{name}");
    [Order] public void _PlayerLeft(int seat) => Log.Add($"-{seat}");
    public void Spoil() => Gold += 1;
    [Local] public void PressBuild(float x) => SendBuild("hut", new(x, 0, 1));
    public string All() => $"{Gold} {Beats} {string.Join(",", Log)} {string.Join(",", Owners.Values)} {string.Join(",", Marks)} {string.Join(",", Rolls)} {string.Join(",", Chosen.OrderBy(c => c.Key))} {string.Join(",", People.Select(p => p.At + "" + p.Fed + p.Friend!.Name))}";
}
"#;

fn project(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (f, t) in [("mote.toml", TOML), ("main.scene", SCENE), ("Town.cs", SCRIPT)] {
        std::fs::write(dir.join(f), t).unwrap();
    }
    dir
}

struct Table {
    net: LocalNet,
    games: Vec<Game>,
}

/// Time that only passes with [`Table::run`], so that every run is the same.
fn clock() -> f64 {
    NOW.with(|n| n.get())
}
thread_local!(static NOW: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) });

impl Table {
    fn new(dir: &Path, n: usize, weather: Weather) -> Table {
        let net = LocalNet::default();
        net.weather(weather);
        let mut t = Table { net, games: vec![] };
        (0..n).for_each(|i| t.sit(dir, i));
        t
    }
    fn sit(&mut self, dir: &Path, i: usize) {
        self.sit_with(dir, i, clock);
    }
    fn sit_with(&mut self, dir: &Path, i: usize, clock: fn() -> f64) {
        let mut g = Game::open(dir, Options { clock, seed: Some(100 + i as u64), snapshot_every: 600, ..Default::default() }).unwrap();
        let net = self.net.clone();
        g.set_wires(Rc::new(move |_| Ok(Box::new(net.wire(&format!("key{i}"))))));
        assert_eq!(errors(&g), Vec::<String>::new());
        self.games.push(g);
    }
    fn run(&mut self, ticks: usize) {
        for _ in 0..ticks {
            NOW.with(|n| n.set(n.get() + 1000.0 / 60.0));
            self.net.pass(1000.0 / 60.0);
            for g in &mut self.games {
                g.step(vec![]);
                // Packing takes its own time, and this clock does not wait for it.
                if let Some(s) = g.session_mut() {
                    s.settle();
                }
            }
        }
    }
    fn call(&mut self, i: usize, m: &str, a: &[Value]) -> Value {
        call(&mut self.games[i], m, a)
    }
    fn state(&self, i: usize) -> String {
        self.games[i].world.input.link.state.clone()
    }
    fn open(&mut self) {
        self.net_call(0, "net.host", &["Ada".into(), false.into(), 8i64.into()]);
        self.run(5);
        assert_eq!(self.state(0), "hosting");
    }
    fn join(&mut self, i: usize) {
        let code = self.games[0].world.input.link.code.clone();
        self.net_call(i, "net.join", &[code.as_str().into(), format!("N{i}").as_str().into()]);
    }
    fn net_call(&mut self, i: usize, f: &str, a: &[Value]) {
        self.games[i].world.call_global(f, a).unwrap();
    }
    /// All games agree on every beat that they have in common.
    fn agree(&mut self) {
        let least = self.games.iter().map(|g| g.world.beat()).min().unwrap();
        // Bring all to the same beat: hold the host, let the others catch up.
        let _ = least;
        let mut seen: Vec<std::collections::BTreeMap<u64, (u64, String)>> = vec![Default::default(); self.games.len()];
        for _ in 0..200 {
            self.run(1);
            for (i, g) in self.games.iter_mut().enumerate() {
                let parts = g.world.shared_parts();
                let sum = mote_core::snapshot::fingerprint(format!("{parts:?}").as_bytes());
                seen[i].insert(g.world.beat(), (sum, call(g, "All", &[]).as_str().to_string()));
            }
        }
        for i in 1..seen.len() {
            let both: Vec<u64> = seen[i].keys().filter(|b| seen[0].contains_key(b)).copied().collect();
            assert!(both.len() > 20, "game {i} has only {} beats in common with the host: {:?}", both.len(), self.games[i].world.input.link);
            for b in both {
                assert_eq!(seen[0][&b], seen[i][&b], "game {i} at beat {b}");
            }
        }
    }
}

fn town(g: &Game) -> mote_core::NodeId {
    g.world.find(g.world.scene_root(), "Town").unwrap()
}
fn call(g: &mut Game, m: &str, a: &[Value]) -> Value {
    let t = town(g);
    g.world.call(t, m, a).unwrap()
}
fn field(g: &Game, f: &str) -> Value {
    g.world.host().unwrap().state(&g.world, town(g)).get(f).unwrap().clone()
}
fn errors(g: &Game) -> Vec<String> {
    g.world.log.iter().filter(|l| l.level == Level::Error || l.source == "net").map(|l| l.message.clone()).collect()
}

/// A usual evening over the internet, with packets lost now and then.
fn rough() -> Weather {
    Weather { delay: 45.0, jitter: 25.0, lost: 0.02, spike: 180.0, speed: 500.0, cut: false }
}

#[test]
fn two_play_one_game() {
    let dir = project("two");
    alone_orders_run_at_once(&dir);
    let mut t = Table::new(&dir, 2, rough());
    t.run(100);
    t.open();
    t.run(300);
    t.join(1);
    t.run(120);
    assert_eq!((t.state(1).as_str(), field(&t.games[1], "Loaded")), ("playing", 1i64.into()), "{:?}", errors(&t.games[1]));
    // The local field keeps its own value and is no reason to differ.
    assert!(field(&t.games[1], "Looking").as_i64() > 500);
    assert_eq!(field(&t.games[1], "LookingAt"), "P1".into());
    t.agree();
    for k in 0..60 {
        let by = k % 2;
        t.call(by, "PressBuild", &[(k as f64 / 3.0).into()]);
        t.net_call(by, "net.send", &[Value::Node(town(&t.games[by])), "Feed".into(), vec![Value::from(vec![Value::Int(k as i64 % 40)])].into()]);
        t.run(7);
    }
    t.net_call(1, "net.send", &[Value::Node(town(&t.games[1])), "Again".into(), Vec::<Value>::new().into()]);
    // Only what is marked can be ordered, and nobody can speak for the engine.
    t.net_call(1, "net.send", &[Value::Node(town(&t.games[1])), "Hidden".into(), Vec::<Value>::new().into()]);
    t.net_call(1, "net.send", &[Value::Node(town(&t.games[1])), "_PlayerLeft".into(), vec![Value::Int(0)].into()]);
    t.run(100);
    t.agree();
    let all = t.call(0, "All", &[]).as_str().to_string();
    assert!(all.contains("+1N1,inside 1 hut@") && !all.contains("never") && !all.contains("-0") && all.contains(":0") && all.contains(":1"), "{all}");
    assert_eq!(t.games[1].session().unwrap().stats.parted, 0);
    assert!(errors(&t.games[0])[0].contains("not marked [Order]"));

    // A game that parts is found and put right.
    t.call(1, "Spoil", &[]);
    t.run(60 * 6);
    let s = t.games[1].session().unwrap().stats.clone();
    assert_eq!((s.parted, s.differed), (1, vec!["Town.Gold".to_string()]));
    t.agree();
    // Once is enough, also when the state takes so long to arrive that the next checks come in between.
    t.net.weather(Weather { speed: 0.25, ..rough() });
    t.call(1, "Spoil", &[]);
    t.run(60 * 40);
    t.net.weather(rough());
    assert_eq!(t.games[1].session().unwrap().stats.parted, 2);
    t.agree();

    // The connection breaks and comes back; the seat is still theirs.
    t.net.weather(Weather { cut: true, ..rough() });
    t.net.drop_all();
    t.run(200);
    assert_eq!(t.state(1), "waiting");
    let (beats, looking) = (field(&t.games[1], "Beats"), field(&t.games[1], "Looking"));
    t.run(100);
    // The shared game stands, the camera does not.
    assert_eq!(field(&t.games[1], "Beats"), beats);
    assert_eq!(field(&t.games[1], "Looking").as_i64(), looking.as_i64() + 100);
    t.net.weather(rough());
    t.run(60 * 12);
    assert_eq!(t.state(1), "playing");
    t.agree();
    assert!(t.call(1, "All", &[]).as_str().contains("-1,+1N1"));

    // The host loads a saved game, and the other one goes along.
    let gold = field(&t.games[0], "Gold");
    let n = town(&t.games[0]);
    t.games[0].world.call(n, "Choose", &[Value::Int(5)]).unwrap();
    t.run(30);
    t.games[0].save_as("one", String::new(), Default::default()).unwrap();
    t.games[0].world.call_global("save.load", &["one".into()]).unwrap();
    t.run(120);
    assert_eq!((t.state(1).as_str(), field(&t.games[1], "Gold")), ("playing", gold));
    t.agree();

    // Playing on alone after the host has left, with everything that was.
    t.net_call(0, "net.leave", &[]);
    t.run(60);
    assert_eq!((t.state(0).as_str(), t.state(1).as_str()), ("alone", "alone"));
    assert!(t.games[1].world.input.link.text.contains("ended the game"));
    assert!(call(&mut t.games[1], "All", &[]).as_str().contains("-0"));
    assert_eq!(t.games[1].world.input.link.seat, 1);
    let before = field(&t.games[1], "Beats").as_i64();
    t.run(10);
    assert_eq!(field(&t.games[1], "Beats").as_i64(), before + 10);
    // And the other way round: who was the guest opens it, and both have their old seats.
    t.net_call(1, "net.host", &["Bea".into(), false.into(), 8i64.into()]);
    t.run(5);
    let code = t.games[1].world.input.link.code.clone();
    t.net_call(0, "net.join", &[code.as_str().into(), "Ada".into()]);
    t.run(120);
    assert_eq!((t.games[0].world.input.link.seat, t.games[1].world.input.link.seat), (0, 1));
    t.agree();
    // Closing the program is leaving, too: nobody waits for who has gone.
    t.games.pop();
    t.run(60);
    assert_eq!(t.state(0), "alone");
}

fn alone_orders_run_at_once(dir: &Path) {
    let mut t = Table::new(dir, 1, Weather::default());
    t.call(0, "PressBuild", &[1.0f64.into()]);
    assert_eq!(field(&t.games[0], "Gold"), Value::Int(90));
    t.net_call(0, "net.send", &[Value::Node(town(&t.games[0])), "Build".into(), vec!["mill".into(), Value::Vec3(Default::default()), Value::Int(20)].into()]);
    assert_eq!(field(&t.games[0], "Gold"), Value::Int(70));
}

#[test]
fn eight_play_and_one_comes_late() {
    let dir = project("eight");
    let mut t = Table::new(&dir, 7, Weather { delay: 100.0, jitter: 60.0, lost: 0.05, spike: 300.0, speed: 200.0, cut: false });
    t.open();
    (1..7).for_each(|i| t.join(i));
    for k in 0..200 {
        t.call(k % 7, "PressBuild", &[0.0f64.into()]);
        t.run(3);
    }
    t.sit(&dir, 7);
    t.join(7);
    t.run(300);
    t.agree();
    assert!(t.games.iter().all(|g| g.session().unwrap().stats.parted == 0));
    // A ninth finds no place.
    t.sit(&dir, 8);
    t.join(8);
    t.run(100);
    assert_eq!((t.state(8).as_str(), t.games[8].world.input.link.text.as_str()), ("alone", "The game is full."));
    t.games.pop();
    // Sent away, for good. Over this connection guests need not arrive in the order in which they asked, so the seat
    // of the fourth game is looked up.
    let seat = t.games[3].world.input.link.seat;
    t.net_call(0, "net.kick", &[i64::from(seat).into()]);
    t.run(60);
    t.join(3);
    t.run(60);
    assert!(t.games[3].world.input.link.text.contains("does not want"), "{:?}", t.games[3].world.input.link);
}

/// Over a poor connection a guest's world still moves evenly: it stands still in few ticks, and never falls far behind.
#[test]
fn a_poor_connection_hardly_shows() {
    let dir = project("smooth");
    for (name, weather, most) in [
        ("usual", rough(), 0.01),
        ("poor", Weather { delay: 110.0, jitter: 60.0, lost: 0.05, spike: 300.0, speed: 200.0, cut: false }, 0.03),
    ] {
        let mut t = Table::new(&dir, 2, weather);
        t.open();
        t.join(1);
        t.run(600);
        let before = t.games[1].session().unwrap().stats.waited;
        let mut furthest = 0;
        for _ in 0..600 {
            t.run(6);
            furthest = furthest.max(t.games[0].world.beat() - t.games[1].world.beat());
        }
        let still = (t.games[1].session().unwrap().stats.waited - before) as f64 / 3600.0;
        println!("{name}: stood still in {:.2}% of ticks, at most {furthest} beats behind", still * 100.0);
        assert!(still < most && furthest < 60, "{name}: {still}, {furthest}");
        t.agree();
    }
}

/// The clock of a computer on which each look at it finds more time gone than there is for catching up.
fn slow_clock() -> f64 {
    if SLOW.with(|s| s.get()) {
        LATE.with(|l| l.set(l.get() + 13.0));
    }
    clock() + LATE.with(|l| l.get())
}
thread_local!(static SLOW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
thread_local!(static LATE: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) });

/// A guest whose computer is too slow for the game: all play at the speed that it can hold, evenly, and it stays near.
/// A short halt, such as for loading something, is hardly felt by the others.
#[test]
fn a_slow_computer_sets_the_pace() {
    let dir = project("slow");
    for delay in [2.0, 80.0] {
        let mut t = Table::new(&dir, 1, Weather { delay, ..Default::default() });
        t.sit_with(&dir, 1, slow_clock);
        t.open();
        t.join(1);
        t.run(600);
        // Time goes on by one tick, and the guest makes one tick at most.
        let pass = |t: &mut Table, guest: bool| {
            NOW.with(|n| n.set(n.get() + 1000.0 / 60.0));
            t.net.pass(1000.0 / 60.0);
            for (i, g) in t.games.iter_mut().enumerate().filter(|(i, _)| *i == 0 || guest) {
                LATE.with(|l| l.set(0.0));
                let was = g.world.beat();
                g.step(vec![]);
                assert!(i == 0 || g.world.beat() <= was + 1 || !SLOW.with(|s| s.get()));
                g.session_mut().unwrap().settle();
            }
        };
        // Three where the host could make five.
        SLOW.with(|s| s.set(true));
        let (mut far, mut halt, mut longest) = (0, 0, 0);
        let begin = t.games[0].world.beat();
        for k in 0..3600 {
            let was = t.games[0].world.beat();
            pass(&mut t, k % 5 % 2 == 0);
            if k >= 600 {
                far = far.max(t.games[0].world.beat() - t.games[1].world.beat());
                halt = if t.games[0].world.beat() == was { halt + 1 } else { 0 };
                longest = longest.max(halt);
            }
        }
        let speed = (t.games[0].world.beat() - begin) as f64 / 3600.0;
        println!("{delay} ms: at most {far} beats behind, {speed:.2} of the speed, {longest} ticks still at once");
        assert!(far < 110 && longest <= 2 && (0.57..0.66).contains(&speed), "{far} {longest} {speed}");
        SLOW.with(|s| s.set(false));
        LATE.with(|l| l.set(0.0));
        // Fast again: soon nothing is held back any more.
        t.run(300);
        let waited = |t: &Table| t.games[0].session().unwrap().stats.waited;
        let before = waited(&t);
        t.run(300);
        assert_eq!(waited(&t), before);
        // One second without the guest.
        (0..60).for_each(|_| pass(&mut t, false));
        t.run(240);
        let held = waited(&t) - before;
        println!("{delay} ms: a second away costs the host {held} ticks");
        assert!(held < 25, "{held}");
        t.agree();
    }
}

/// Whose game has other files is told so, and with which number of the version.
#[test]
fn another_version_is_named() {
    let (one, two, three) = (project("v1"), project("v2"), project("v3"));
    std::fs::write(two.join("mote.toml"), format!("{TOML}version = \"0.2.0\"\n")).unwrap();
    std::fs::write(three.join("note.txt"), "changed").unwrap();
    let mut t = Table::new(&one, 1, Weather::default());
    t.sit(&two, 1);
    t.sit(&three, 2);
    // What only developers have beside the game is no difference.
    std::fs::write(project("v4").join("shelf.json"), "{}").unwrap();
    t.sit(&Path::new(env!("CARGO_TARGET_TMPDIR")).join("v4"), 3);
    t.open();
    (1..4).for_each(|i| t.join(i));
    t.run(120);
    let said = |t: &Table, i: usize| t.games[i].world.input.link.text.clone();
    assert!(said(&t, 1).contains("this is version 0.2.0"), "{}", said(&t, 1));
    assert!(said(&t, 2).contains("one of them was changed"), "{}", said(&t, 2));
    assert_eq!(t.state(3), "playing", "{}", said(&t, 3));
}

/// Somebody changes the game while others play along: both are told why the shared game ends, and nobody can come back.
#[test]
fn a_change_ends_the_shared_game() {
    let dir = project("changed");
    let mut t = Table::new(&dir, 1, Weather::default());
    t.sit(&project("changed_guest"), 1);
    assert!(t.games[0].before_a_change().is_none(), "this one is never played with others by its own scripts");
    t.open();
    t.join(1);
    t.run(120);
    assert_eq!(t.state(1), "playing");
    assert!(t.games[0].before_a_change().unwrap().contains("playing along"));
    std::fs::write(dir.join("note.txt"), "changed").unwrap();
    t.games[0].poll_changes(None);
    t.run(30);
    let said = |t: &Table, i: usize| (t.state(i), t.games[i].world.input.link.text.clone());
    assert!(said(&t, 0).0 == "alone" && said(&t, 0).1.contains("You changed the game"), "{:?}", said(&t, 0));
    assert!(said(&t, 1).0 == "alone" && said(&t, 1).1.contains("The host changed the game"), "{:?}", said(&t, 1));
    t.open();
    t.join(1);
    t.run(60);
    assert!(said(&t, 1).1.contains("one of them was changed"), "{:?}", said(&t, 1));
}

const TALKER: &str = r#"
public partial class Talker : Node
{
    [Local] public bool On, Key;
    [Local] public string Seen = "";
    int _beats;
    public override void _PhysicsProcess(double delta)
    {
        Chat();
        if (!Net.Waiting()) _beats++;
    }
    [Local] void Chat()
    {
        VoiceChat.SetOn(On);
        VoiceChat.Talk(Key);
        var v = VoiceChat.State();
        Seen = $"{v["on"]} {v["talking"]} {string.Join(",", v["speaking"].ToList<int>())} {string.Join(",", v["with"].ToList<int>())}";
    }
    [Local] public void Set(bool on, bool key) => (On, Key) = (on, key);
    [Local] public string See() => Seen;
}
"#;

/// Three games with real scripts. The host only carries the voice of one guest to the other.
#[cfg(feature = "view")]
#[test]
fn players_talk_to_each_other() {
    let dir = project("talk");
    std::fs::remove_file(dir.join("Town.cs")).unwrap();
    std::fs::write(dir.join("main.scene"), "[Node] Main\n  script = \"Talker\"\n").unwrap();
    std::fs::write(dir.join("Talker.cs"), TALKER).unwrap();
    let tone: Vec<f32> = (0..48_000).map(|i| (i as f32 / 48_000.0 * 300.0 * std::f32::consts::TAU).sin() * 0.2).collect();
    std::fs::write(dir.join("tone.wav"), mote_audio::wav(&tone, &tone, 48_000)).unwrap();
    std::env::set_var("MOTE_MICROPHONE", dir.join("tone.wav"));

    let mut t = Table::new(&dir, 3, Weather { delay: 25.0, jitter: 15.0, lost: 0.03, spike: 60.0, ..Default::default() });
    t.open();
    (1..3).for_each(|i| t.join(i));
    t.run(120);
    t.games.iter_mut().for_each(|g| g.audio(|_, a| a.attach_output(48_000)));
    // Voices have a thread of their own, so here time has to pass really.
    let run = |t: &mut Table, ticks: usize| -> Vec<f32> {
        let mut loud = vec![0.0f32; 3];
        // A sound card takes what the time that passed asks for, however long a tick takes. Taking 1/60 s per tick
        // would let the voices pile up on a slow computer, and they would still be heard long after they stopped.
        let (start, mut played) = (std::time::Instant::now(), 0);
        for _ in 0..ticks {
            t.run(1);
            let due = (start.elapsed().as_secs_f64() * 48_000.0) as usize + 800;
            while played < due {
                for (g, l) in t.games.iter_mut().zip(&mut loud) {
                    let (mut a, mut b) = ([0.0; 800], [0.0; 800]);
                    g.audio(|_, x| x.render(&mut a, &mut b));
                    *l = a.iter().fold(*l, |m, x| m.max(x.abs()));
                }
                played += 800;
            }
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        loud
    };
    let set = |t: &mut Table, i: usize, on: bool, key: bool| {
        let n = t.games[i].world.find(t.games[i].world.root, "/root/Main").unwrap();
        t.games[i].world.call(n, "Set", &[on.into(), key.into()]).unwrap();
    };
    let see = |t: &mut Table, i: usize| {
        let n = t.games[i].world.find(t.games[i].world.root, "/root/Main").unwrap();
        t.games[i].world.call(n, "See", &[]).unwrap().as_str().to_string()
    };
    set(&mut t, 1, true, true);
    set(&mut t, 2, true, false);
    run(&mut t, 90);
    let loud = run(&mut t, 60);
    assert!(loud[2] > 0.05 && loud[0] == 0.0 && loud[1] == 0.0, "{loud:?}");
    // Seats go by who arrived first.
    let (one, two) = (t.games[1].world.input.link.seat, t.games[2].world.input.link.seat);
    assert_eq!([see(&mut t, 0), see(&mut t, 1), see(&mut t, 2)], ["false false  ".to_string(), format!("true true  {two}"), format!("true false {one} {one}")]);
    set(&mut t, 1, true, false);
    run(&mut t, 60);
    assert_eq!(run(&mut t, 20), [0.0; 3]);
    assert_eq!(see(&mut t, 2), format!("true false  {one}"));
    // Voices are nobody's business but the ears': the games are still the same.
    assert!(t.games.iter().all(|g| g.session().unwrap().stats.parted == 0));
    assert!(t.games.iter().all(|g| errors(g).is_empty()));
}

/// An order that the tick calls itself runs for no player, so what differs per player differs per computer there.
#[test]
fn an_order_called_from_the_tick_has_no_player() {
    let dir = project("unasked");
    let script = "public partial class Town : Node\n{\n    public int Gold, Beats;\n    [PerPlayer] public int Mine => Net.By;\n    [Order] public void Take() => Gold += Mine;\n    public override void _PhysicsProcess(double delta) { if (++Beats > 100) Take(); }\n}\n";
    std::fs::write(dir.join("Town.cs"), script).unwrap();
    let g = Game::open(&dir, Options::default()).unwrap();
    assert!(g.world.log.iter().any(|l| l.message.contains("MOTE124") && l.message.contains("Town.Mine")), "{:?}", g.world.log.iter().map(|l| &l.message).collect::<Vec<_>>());
}
