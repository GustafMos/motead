//! Compiler messages, and replacing code while the game runs.

mod common;
use common::*;
use mote_core::Value;
use mote_script::project::start_build;
use mote_script::{CSharpHost, CoreClr};
use serde_json::json;
use std::rc::Rc;

const SCENE: &str = "[Node] Root\n  [Node2D] P\n    script = \"Piece\"\n    speed = 7\n    jump = 99\n  [Node] L\n    script = \"Late\"\n  [Timer] T\n    wait_time = 0.1\n    autostart = true\n";

const V1: &str = r#"
public partial class Piece : Node2D
{
    [Export] public float Speed = 1;
    [Export] public int Strength = 5;
    public int Count;
    public List<Info> Infos = new();
    Info? _first;
    int _old = 3;
    static int s_total;
    public class Info { public string Name = ""; public int Level; }
    public override void _Ready()
    {
        GetNode<Timer>("../T").Timeout += OnTimeout;
        Infos.Add(_first = new Info { Name = "a", Level = 4 });
        _old = 8;
        After(0.5, Boom);
    }
    void OnTimeout() { Count++; s_total++; }
    void Boom() => Count += 1000;
    public string Say() => $"v1 {Speed} {Strength} {Infos[0].Name}{Infos[0].Level} {ReferenceEquals(_first, Infos[0])} {_old} {s_total}";
}
"#;
/// `jump` is new and set in the scene, `Strength` has another default, `Info` has another field,
/// and `_old` is gone.
const V2: &str = r#"
public partial class Piece : Node2D
{
    [Export] public float Speed = 1;
    [Export] public int Strength = 6;
    [Export] public int Jump = 2;
    public int Count;
    public List<Info> Infos = new();
    Info? _first;
    static int s_total;
    public class Info { public int Level; public string Name = ""; public string Kind = "new"; }
    void OnTimeout() { Count += 100; s_total++; }
    void Boom() => Count += 2000;
    public string Say() => $"v2 {Speed} {Strength} {Infos[0].Name}{Infos[0].Level}{Infos[0].Kind} {ReferenceEquals(_first, Infos[0])} {Jump} {s_total}";
}
public partial class Late : Node { public string Trace = ""; public override void _Ready() => Trace += "ready"; }
"#;

#[test]
fn code_is_replaced_while_the_game_runs() {
    let Some(dir) = project("reload") else { return };
    let write = |text: &str| std::fs::write(dir.join("scripts/Piece.cs"), text).unwrap();
    write(V1);
    let host = Rc::new(CSharpHost::new(CoreClr::load(&build(&dir)).unwrap()).unwrap());
    let mut w = start(host.clone(), Some(SCENE));
    let p = at(&w, "P");
    steps(&mut w, 12);
    assert_eq!(call(&mut w, p, "Say", &[]).as_str(), "v1 7 5 a4 True 8 2");

    // A mistake is reported with its place, and nothing stops.
    write(&V2.replace("Count += 100;", "Cuont += 100;"));
    let job = start_build(&dir);
    let r = loop {
        // Not past tick 30, where the planned `Boom` is due.
        if w.tick < 20 {
            w.step(vec![]);
        }
        if let Some(r) = job.poll() {
            break r.unwrap();
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    // The same tick on fast and slow computers, or the planned call comes too late below.
    while w.tick < 20 {
        w.step(vec![]);
    }
    assert!(!r.ok);
    let d = &r.diagnostics[0];
    assert_eq!((d.file.as_str(), d.line, d.column, d.code.as_str(), d.error), ("scripts/Piece.cs", 12, 24, "CS0103", true));
    assert!(call(&mut w, p, "Say", &[]).as_str().starts_with("v1"));

    let count = field(&w, p, "Count").as_i64();
    let total = call(&mut w, p, "Say", &[]).as_str().rsplit(' ').next().unwrap().to_string();
    write(V2);
    let next = build(&dir);
    let t = std::time::Instant::now();
    host.reload(&mut w, &next).unwrap();
    println!("swapped in {:?}", t.elapsed());
    assert_eq!(call(&mut w, p, "Say", &[]).as_str(), format!("v2 7 6 a4new True 99 {total}"));
    assert_eq!(field(&w, p, "Count"), Value::Int(count));
    assert_eq!(field(&w, at(&w, "L"), "Trace").to_json(), json!("ready"), "a class that was missing starts now");
    // Connections still work and run the new code.
    steps(&mut w, 6);
    assert_eq!(field(&w, p, "Count"), Value::Int(count + 100));
    steps(&mut w, 6);
    assert_eq!(field(&w, p, "Count"), Value::Int(count + 2200), "the planned call runs the new code");
    let e: Vec<_> = errors(&w).into_iter().filter(|e| !e.contains("Late") && !e.contains("jump")).collect();
    assert_eq!(e, Vec::<String>::new());
    // Again and again, without the old versions piling up in the way.
    for _ in 0..5 {
        host.reload(&mut w, &next).unwrap();
        steps(&mut w, 6);
    }
    assert_eq!(field(&w, p, "Count"), Value::Int(count + 2700));
}

/// `Item` becomes `Thing`, so collections of it have another type, although each field is still a reference.
const OLDER: &str = r#"
public partial class Piece : Node2D
{
    public class Item { public int N; }
    public class Bag { public int Size = 1; public List<Item> In = new() { new Item { N = 1 } }; }
    public struct Pair { public int A; public List<Item> L; }
    public List<Item> Items = new();
    public Dictionary<string, Item> ByName = new() { ["first"] = new() };
    public List<Item>? None = new();
    public Item? One = new();
    public List<int> Numbers = new() { 1 };
    public HashSet<int> Other = new() { 1 };
    public Bag Sack = new();
    public Pair Two = new() { A = 1, L = new() };
    static readonly List<Item> s_all = new();
    public int Count;
    public void Fill(int n)
    {
        Count = n;
        for (var i = 0; i < n; i++) { Items.Add(new() { N = i }); ByName["n" + i] = new(); s_all.Add(new()); Sack.In.Add(new()); Two.L.Add(new()); Numbers.Add(i); Other.Add(100 + i); }
        None = null;
        Sack.Size = n;
        Two.A = n;
    }
    public string Say() => $"{Count} {Items.Count} {ByName.Count} {None == null} {One != null} {Numbers.Count} {Other.Count} {Sack.Size} {Sack.In.Count} {Two.A} {Two.L.Count} {s_all.Count}";
}
"#;

#[test]
fn what_no_longer_fits_in_an_older_save_starts_again() {
    let Some(dir) = project("older") else { return };
    let write = |text: &str| std::fs::write(dir.join("scripts/Piece.cs"), text).unwrap();
    write(OLDER);
    let host = Rc::new(CSharpHost::new(CoreClr::load(&build(&dir)).unwrap()).unwrap());
    let mut w = start(host.clone(), Some(SCENE));
    let p = at(&w, "P");
    call(&mut w, p, "Fill", &[Value::Int(5)]);
    let said = call(&mut w, p, "Say", &[]).as_str().to_string();
    assert_eq!(said, "5 5 6 True True 6 6 5 6 5 5 5");
    let save = w.save_snapshot();
    call(&mut w, p, "Fill", &[Value::Int(2)]);
    w.load_snapshot(&save).unwrap();
    assert_eq!(call(&mut w, p, "Say", &[]).as_str(), said, "nothing is lost while the code is the same");

    // Also a list that is a set now, and the other way round: both types still exist.
    let newer = OLDER.replace("Item ", "Thing ").replace("Item>", "Thing>").replace("Item?", "Thing?");
    write(&newer.replace("List<int> Numbers", "HashSet<int> Numbers").replace("HashSet<int> Other", "List<int> Other"));
    host.reload(&mut w, &build(&dir)).unwrap();
    // The running game has values of its own. They must not get into the older save.
    call(&mut w, p, "Fill", &[Value::Int(9)]);
    let all = call(&mut w, p, "Say", &[]).as_str().rsplit(' ').next().unwrap().to_string();
    w.load_snapshot(&save).unwrap();
    assert_eq!(call(&mut w, p, "Say", &[]).as_str(), format!("5 0 1 True True 1 1 5 1 5 0 {all}"));
    let log = log(&w);
    for f in ["Piece.Items", "Piece.ByName", "Piece.One", "Piece.Numbers", "Piece.Other", "Piece.Two", "Bag.In"] {
        assert!(log.iter().any(|l| l.contains(&format!("{f} holds something that the code no longer has"))), "{f}: {log:?}");
    }
    assert!(!log.iter().any(|l| l.contains("Piece.None") || l.contains("Piece.Sack")), "{log:?}");
}

/// Lines and ids of Mote's messages about one file.
fn advice(dir: &std::path::Path, code: &str) -> Vec<(u32, String)> {
    std::fs::write(dir.join("scripts/Bad.cs"), code).unwrap();
    let r = mote_script::build(dir).unwrap();
    let mut got: Vec<_> = r.diagnostics.iter().filter(|d| d.file == "scripts/Bad.cs" && d.code.starts_with("MOTE")).map(|d| (d.line, d.code.clone())).collect();
    assert!(r.ok || got.iter().any(|g| g.1 < "MOTE010".into()), "{:#?}", r.diagnostics);
    got.sort();
    got
}

/// The engine has signals of (string, string), and text converts to Variant, but a method group does not.
#[test]
fn a_handler_may_take_a_variant() {
    let Some(dir) = project("handler") else { return };
    std::fs::write(dir.join("scripts/Menu.cs"), "public partial class Menu : UILayer\n{\n    public void OnChanged(string id, Variant value) { }\n    public void OnText(string id, object value) { }\n}\n").unwrap();
    let r = mote_script::build(&dir).unwrap();
    assert!(r.ok, "{:#?}", r.diagnostics);
}

#[test]
fn unsuitable_code_gets_advice() {
    let Some(dir) = project("advice") else { return };
    let want = |l: &[(u32, u32)]| -> Vec<(u32, String)> { l.iter().map(|(l, c)| (*l, format!("MOTE{c:03}"))).collect() };
    let mistakes = advice(
        &dir,
        r#"using System.Text;
public class NotPartial : Node { }
public partial class Odd : Node
{
    [Signal] public delegate void Hit();
    [Signal] public delegate void SentEventHandler(StringBuilder b);
    [Export] public StringBuilder Text;
    [Export] public readonly int Fixed = 1;
}
public partial class Args : Node { public Args(int x) { } }
public partial class Many<T> : Node { }
namespace Other { public partial class Odd : Node { } }
"#,
    );
    assert_eq!(mistakes, want(&[(2, 1), (5, 6), (6, 7), (7, 5), (7, 10), (8, 5), (10, 4), (11, 3), (12, 2)]));
    let warnings = advice(
        &dir,
        r#"using System.Text;
public partial class Odd : Node
{
    StringBuilder _b; Random _r; LinkedList<int> _l; [NotSaved] StringBuilder _fine;
    public event Action Plain;
    class Outer { class In { } In _i; }
    Outer _h;
    public override void _Process(double delta)
    {
        var a = new Random().Next() + DateTime.Now.Ticks + Math.Sin(1);
        Task.Run(() => { });
        Console.WriteLine(a);
        var s = System.IO.File.ReadAllText("x");
        new Timer().Timeout += () => { };
        _ = "x".GetHashCode();
    }
    async void Wait() { await Task.Delay(5); }
}
"#,
    );
    assert_eq!(warnings, want(&[(4, 10), (4, 10), (4, 10), (5, 12), (6, 10), (10, 101), (10, 102), (10, 106), (11, 103), (12, 107), (13, 108), (14, 110), (15, 105), (17, 104)]));
}
