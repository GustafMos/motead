mod common;
use common::*;
use mote_core::glam::{Vec2, Vec4};
use mote_core::input::InputEvent;
use mote_core::*;
use serde_json::json;

const DOC: &str = include_str!("../../../docs/UI_CSS.md");

/// The files of the example in the documentation.
fn example() -> Vec<(&'static str, &'static str)> {
    ["ui/theme.css", "ui/hud.html", "ui/menu.html"].map(|f| {
        let at = DOC.find(&format!("`{f}`\n```")).unwrap_or_else(|| panic!("{f}"));
        let body = &DOC[at..][DOC[at..].find("```").unwrap()..];
        let body = &body[body.find('\n').unwrap() + 1..];
        (f, &body[..body.find("```").unwrap()])
    }).to_vec()
}

fn sky(p: Vec2) -> Vec4 {
    let c = ((p.x as i32 / 40 + p.y as i32 / 40) % 2) as f32 * 0.08;
    Vec4::new(0.25 + c, 0.45 + c, 0.55 + c + p.y / 3000.0, 1.0)
}

fn menu_data() -> serde_json::Value {
    let items: Vec<_> = (0..40).map(|i| json!({"name": (["Rope", "Iron key", "Potion", "Lamp oil", "Bread"][i % 5]), "count": i % 4})).collect();
    json!({"can_save": false, "volume": 70, "shake": true, "quality": "high", "items": items})
}

#[test]
fn documented_example() {
    let mut f = example();
    f.swap(0, 1);
    let mut hud = files(&f, json!({"name": "Ada", "level": 4, "hp": 62, "max_hp": 100, "score": 12840, "hint": "open the door"}));
    assert_eq!(hud.log(), Vec::<String>::new());
    assert_eq!(hud.el("#score")["text"], "012840");
    hud.png("hud", sky);
    assert_eq!(hud.check(), Vec::<String>::new());

    f.swap(0, 2);
    let mut m = files(&f, menu_data());
    m.w.set(m.ui, "focus", "resume".into()).unwrap();
    m.call("hide", &[]).unwrap();
    m.steps(1);
    m.call("show", &[]).unwrap();
    m.steps(30);
    assert_eq!(m.log(), Vec::<String>::new());
    assert_eq!(m.focused(), "resume");
    m.png("menu", sky);
    assert_eq!(m.check(), Vec::<String>::new());
}
#[test]
fn gallery() {
    let html = r##"<style>
      body { padding: 12px; display: grid; grid-template-columns: repeat(4, 1fr); gap: 12px; font-size: 14px; background: #20242e; align-content: start; }
      .b { height: 100px; position: relative; padding: 8px; background: #333a48; }
      .sides { border-top: 6px solid red; border-right: 2px solid lime; border-bottom: 10px solid blue; border-left: 4px solid gold; border-radius: 16px; }
      .rad { background: radial-gradient(#fff, #38f 40%, #113); border-radius: 50%; width: 100px; }
      .nine { border-image: url("frame.png") 8 fill; border-image-width: 16px; background: none; }
      .tile { background: #000 url("face.png") 4px 4px / 24px 24px repeat; }
      .cov { background: url("face.png") center / cover no-repeat; image-rendering: pixelated; border: 3px solid white; border-radius: 20px; }
      .con { background: #000 url("face.png") center / contain no-repeat; }
      .rot { transform: rotate(12deg) scale(0.9); border: 2px solid orange; border-radius: 12px; box-shadow: 0 0 0 4px #f0f, 10px 10px 20px 2px #000; }
      .ell { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
      .grp { opacity: 0.4; }
      .bef::before { content: "NEW "; color: gold; font-weight: 700; } .bef::after { content: ""; position: absolute; right: 6px; top: 6px; width: 12px; height: 12px; border-radius: 50%; background: red; }
      .mk { background: #885500; }
      .mix { display: flex; flex-direction: column; gap: 6px; }
      img { width: 60px; height: 60px; }
    </style>
    <div class="b sides">Four sides</div><div class="b rad"></div><div class="b nine">Nine slice</div><div class="b tile"></div>
    <div class="b cov"></div><div class="b con"></div><div class="b rot">Rotated text</div><div class="b ell">A long line of text that must be cut somewhere</div>
    <div class="b">Plain <b>bold</b> <i>italic</i> <u>under</u> <s>gone</s> <span class="mk">marked and wrapped</span> <code>mono()</code></div>
    <div class="b grp">Faded <button id="x">Button</button></div><div class="b bef">generated</div>
    <div class="b">Use <button id="y">E</button> to open, then <img src="face.png" style="width:20px;height:20px"> it with some more words</div>
    <div class="b mix"><input id="name" value="Hello world" style="width:100%"><input id="ph" placeholder="Placeholder" style="width:100%"></div>
    <div class="b mix"><select id="sel" value="b"><option value="a">Alpha</option><option value="b">Beta</option><option value="c" disabled>Gamma</option></select></div>
    <div class="b" style="text-align:right">right<br>aligned<br><span style="-webkit-text-stroke: 4px black; font-size: 26px; font-weight: 700">Outline</span></div>
    <div class="b" style="overflow:auto">{{long}}</div>
    <div class="b" style="display:flex;gap:4px"><img src="face.png" style="object-fit:contain;background:#000;height:80px"><img src="face.png" style="object-fit:cover;height:80px;border-radius:20px"><img src="face.png" style="object-fit:none;height:80px"></div>
    "##;
    let mut t = files(&[("a.html", html)], json!({"long": "Many words in a small box. ".repeat(12)}));
    t.assets.0.borrow_mut().insert("face.png".into(), encode(16, 12, |x, y| if (x, y) == (4, 4) || (x, y) == (11, 4) || y == 8 && (4..12).contains(&x) { [30, 30, 30, 255] } else { [255, 200 - y as u8 * 6, 60, 255] }).into());
    t.assets.0.borrow_mut().insert("frame.png".into(), encode(24, 24, |x, y| { let d = x.min(y).min(23 - x).min(23 - y); if d < 2 { [255, 220, 120, 255] } else if d < 8 { [150, 90, 40, 255] } else { [60, 40, 30, 220] } }).into());
    t.module(|_, u| u.reload(""));
    t.steps(1);
    let p = t.center("#name");
    t.click_at(p);
    t.step(vec![key("ShiftLeft"), key("ControlLeft"), key("ArrowLeft"), up("ControlLeft"), up("ShiftLeft")]);
    t.png("gallery_input", |_| Vec4::new(0.0, 0.0, 0.0, 1.0));
    let p = t.center("#sel");
    t.click_at(p);
    t.steps(1);
    let p = t.center("#name");
    t.step(vec![mouse(p.x, p.y)]);
    t.png("gallery", |_| Vec4::new(0.0, 0.0, 0.0, 1.0));
    assert_eq!(t.focused(), "sel::options>1");
}

#[test]
fn cascade_and_origins() {
    let html = r##"<style>
      :root { --c: #ff0000; --pad: calc(4px + 1em); }
      div { color: blue; }
      .a { color: var(--c); padding: var(--pad); width: calc(50% - 10px); }
      #x { color: lime !important; }
      .box .a.b { color: gold; }
      .box > p:nth-child(2n+1):not(.no) { opacity: 0.5; }
      p + p ~ p { opacity: 0.25; }
      [data-k^=ab] { letter-spacing: 3px; }
      @media (max-width: 500px) { .a { width: 10px; } }
      @media (min-width: 500px) and (max-height: 700px) { .a { height: 3rem; } }
    </style>
    <div class="box"><div id="x" class="a b" style="color: white; --c: #00ff00"><span id="in" data-k="abc">t</span></div>
      <p id="p1">1</p><p id="p2" class="no">2</p><p id="p3">3</p><p id="p4">4</p></div>"##;
    let mut t = show(html, json!({}));
    assert_eq!(t.log(), Vec::<String>::new());
    let c = t.css("#x", "color");
    assert_eq!(c["value"], "#00ff00");
    assert_eq!(c["from"], "a.html:5 #x !important");
    assert_eq!(c["beaten"], json!(["a.html:13 style attribute", "a.html:6 .box .a.b", "a.html:4 .a", "a.html:3 div"]));
    assert_eq!(t.css("#in", "color")["from"], "inherited from #x");
    assert_eq!(t.value("#in", "letter-spacing"), "3px");
    assert_eq!(t.value("#x", "padding-left"), "20px");
    // 1 is the second child, 2 the third (but .no), 3 the fourth, 4 the fifth.
    let o: Vec<_> = ["#p1", "#p2", "#p3", "#p4"].map(|p| t.value(p, "opacity")).to_vec();
    assert_eq!(o, ["1", "1", "0.25", "0.5"]);
    assert_eq!(t.rect("#x"), [0.0, 0.0, 390.0, 48.0]);
    let id = t.ui;
    let e = t.module(|w, u| u.computed_style(w, id, "#x", Some("colr"))).unwrap_err();
    assert!(e.contains("`color`"), "{e}");
}

#[test]
fn problems_are_explained() {
    let html = r##"<style>
.panel { colr: red; width: 10; display: flx; margin: 1px 2px 3px 4px 5px }
.x { background: var(--nope); }
.y:hovr { color: red; }
</style>
<dvi id="a" clas="b">A</dvi>
<button onclick="go()" id="a">{{scroe}}</button>
<p class="y x">unclosed
<img src="art/hro.png">"##;
    let mut t = files(&[("a.html", html), ("art/hero.png", "")], json!({"score": 1}));
    let log = t.log().join("\n");
    for want in [
        "a.html:2: unknown property `colr`. Did you mean `color`?", "a.html:2: width: ", "Did you mean `flex`?", "a.html:2: margin: ",
        "a.html:3: background: variable `--nope` is not defined", "a.html:4: no pseudo-class `:hovr`. Did you mean `:hover`?",
        "a.html:6: unknown element <dvi>, shown as <div>. Did you mean `div`?", "no attribute `clas`. Did you mean `class`?",
        "no attribute `onclick`. Give the element an id", "the id `a` is already used in a.html:6", "uses `scroe`, which is not in the layer's `data`. Did you mean `score`?",
        "<p> is never closed", "a.html:9: image `art/hro.png` not found. Did you mean `art/hero.png`?",
    ] {
        assert!(log.contains(want), "{want}\n---\n{log}");
    }
    let n = t.w.log.len();
    t.steps(5);
    assert_eq!(t.w.log.len(), n, "problems are logged once");
    for (m, a, want) in [
        ("set_text", vec!["#scor".into(), "x".into()], "no element matches `#scor`"),
        ("set_style", vec!["#a".into(), "colour".into(), "red".into()], "Did you mean `color`?"),
        ("get_value", vec!["p".into()], "is a <p>, which has no value"),
        ("grab_focus", vec!["p".into()], "tabindex"),
        ("set_attribute", vec!["p".into(), "class".into(), "x".into()], "set_class"),
        ("set_class", vec!["p[".into(), "x".into()], "selector"),
    ] {
        let e = t.call(m, &a).unwrap_err();
        assert!(e.contains(want), "{m}: {e}");
    }
}

#[test]
fn data_components_and_overrides() {
    let part = r#"<div class="slot {{big ? 'big' : ''}}" id="s{{item.n}}"><slot>none</slot>:{{item.n}}{{outside}}</div>"#;
    let html = r#"<style>.big { font-size: 40px; }</style>
      <component src="ui/part.html" data-for="it, i in list" item="{{it}}" big="{{i == 1}}"><b data-if="it.hot">hot</b></component>
      <p id="e" data-if="!list">empty</p><span id="n" data-for="i in 3">{{i}}</span><i data-for="e in map">{{e.key}}={{e.value}};</i>"#;
    let mut t = files(&[("a.html", html), ("ui/part.html", part)], json!({"list": [{"n": 5, "hot": true}, {"n": 6}], "map": {"a": 1, "b": 2}, "outside": "!"}));
    assert_eq!(t.log(), ["a.html:3: the id `n` is already used in a.html:3"]);
    assert_eq!(t.el("#s5 > b")["text"], "hot");
    assert_eq!(t.el("#s6")["text"], ":6!");
    assert_eq!(t.value("#s6", "font-size"), "40px");
    let id = t.ui;
    let texts = |t: &mut T, s: &str| t.module(|w, u| u.find(w, id, s)).unwrap().iter().map(|e| e["text"].as_str().unwrap().to_string()).collect::<String>();
    assert_eq!(texts(&mut t, "i"), "a=1;b=2;");
    // Overrides stay with the id when rows are added before it.
    t.call("set_class", &["#s6".into(), "sel".into()]).unwrap();
    t.call("set_style", &["#s6".into(), "color".into(), "red".into()]).unwrap();
    t.call("set_data", &["list".into(), Value::from_json(&json!([{"n": 9}, {"n": 5}, {"n": 6}]))]).unwrap();
    t.call("set_data", &["list.0.n".into(), 7.into()]).unwrap();
    // Methods see changes of the same tick.
    t.call("set_text", &["#s7".into(), "seven".into()]).unwrap();
    t.steps(1);
    assert_eq!(t.el(".sel")["id"], "s6");
    assert_eq!(t.css("#s6", "color")["from"], "set_style");
    assert_eq!(t.el("#s7")["text"], "seven");
    t.call("set_style", &["#s6".into(), "color".into(), "".into()]).unwrap();
    t.call("set_data", &["list".into(), Value::from_json(&json!([]))]).unwrap();
    t.steps(1);
    assert_eq!(t.el("#e")["text"], "empty");
}

const FORM: &str = r#"<style>body { padding: 20px; } #r { width: 216px; } .row { margin: 10px 0; }</style>
  <div class="row"><button id="ok"><b>OK</b></button> <button id="no" disabled>No</button></div>
  <div class="row"><input id="t" value="{{name}}" maxlength="8"></div>
  <div class="row"><input type="range" id="r" min="0" max="10" step="1" value="{{vol}}"></div>
  <div class="row"><label id="lb">Check <input type="checkbox" id="c"></label></div>
  <div class="row"><select id="s" value="b"><option value="a">A</option><option value="b">B</option><option value="c">C</option></select></div>
  <div id="open" style="width: 300px; height: 50px"></div>"#;

#[test]
fn mouse_input() {
    let mut t = show(FORM, json!({"name": "Bo", "vol": 5}));
    t.signals();
    let p = t.center("#ok");
    t.step(vec![mouse_to(p)]);
    assert_eq!(t.el("#ok")["state"], json!(["hover"]));
    assert_eq!(t.w.get(t.ui, "hovered").unwrap(), "ok".into());
    // The press is hidden from the game.
    t.step(vec![button(true)]);
    assert!(t.w.input.is_blocked("mouse:left") && t.w.input.events.is_empty());
    assert_eq!(t.el("#ok")["state"], json!(["hover", "active"]));
    t.step(vec![button(false)]);
    assert_eq!(t.signals(), [r#"clicked ["ok"]"#]);
    assert_eq!(t.focused(), "", "a mouse click does not give focus");
    // Released elsewhere, or disabled: no click.
    t.step(vec![button(true), mouse(700.0, 500.0), button(false)]);
    let p = t.center("#no");
    t.click_at(p);
    assert_eq!(t.signals(), Vec::<String>::new());
    // Empty containers let the game have the mouse.
    let p = t.center("#open");
    t.step(vec![mouse_to(p), button(true)]);
    assert!(!t.w.input.is_blocked("mouse:left") && t.w.input.events.len() == 2);
    t.step(vec![button(false)]);
    // Slider: press on the track, then drag beyond its end.
    let r = t.rect("#r");
    let at = |f: f32| Vec2::new(r[0] as f32 + 8.0 + 200.0 * f, r[1] as f32 + 4.0);
    t.step(vec![mouse_to(at(0.21)), button(true)]);
    t.step(vec![mouse_to(at(0.38))]);
    t.step(vec![mouse(790.0, 0.0), button(false)]);
    assert_eq!(t.signals(), [r#"changed ["r",2]"#, r#"changed ["r",4]"#, r#"changed ["r",10]"#]);
    assert_eq!(t.call("get_value", &["#r".into()]).unwrap(), Value::Float(10.0));
    // New data beats what the player did before.
    t.call("set_data", &["vol".into(), 3.into()]).unwrap();
    t.steps(1);
    assert_eq!(t.el("#r")["value"], 3.0);
    t.call("set_data", &["vol".into(), 5.into()]).unwrap();
    t.steps(1);
    assert_eq!(t.el("#r")["value"], 5.0);
    // A label works its control; a select opens, picks and closes.
    let l = t.rect("#lb");
    t.click_at(Vec2::new(l[0] as f32 + 5.0, l[1] as f32 + 8.0));
    let p = t.center("#s");
    t.click_at(p);
    t.steps(1);
    let p = t.center("option[value=c]");
    t.click_at(p);
    assert_eq!(t.signals(), [r#"changed ["c",true]"#, r#"clicked ["c"]"#, r#"clicked ["s"]"#, r#"focus_changed ["s::options>1"]"#, r#"changed ["s","c"]"#, r#"focus_changed ["s"]"#]);
    assert_eq!(t.el("#s")["value"], "c");
    let p = t.center("#s");
    t.click_at(p);
    t.click_at(Vec2::new(700.0, 500.0));
    t.steps(1);
    assert_eq!(t.el("option[value=c]")["visible"], false);
    assert_eq!(t.log(), Vec::<String>::new());
}

fn mouse_to(p: Vec2) -> InputEvent {
    common::mouse(p.x, p.y)
}

#[test]
fn typing() {
    let mut t = show(FORM, json!({"name": "Bo", "vol": 5}));
    let p = t.center("#t");
    t.click_at(p + Vec2::new(60.0, 0.0));
    assert_eq!(t.focused(), "t");
    t.signals();
    // Space types; it neither clicks nor jumps.
    t.w.input.bindings.insert("jump".into(), vec!["key:Space".into()]);
    t.step(vec![key("Space"), text(" ")]);
    assert!(!t.w.input.just_pressed("jump") && !t.w.input.pressed("ui_accept"));
    t.step(vec![up("Space"), text("Żoé€\n")]);
    assert_eq!(t.signals(), [r#"changed ["t","Bo "]"#, r#"changed ["t","Bo Żoé€"]"#]);
    t.tap(&["Backspace", "ArrowLeft", "ArrowLeft", "Delete"]);
    assert_eq!(t.el("#t")["value"], "Bo Żé");
    t.step(vec![text("123456")]);
    assert_eq!(t.el("#t")["value"], "Bo Ż123é", "maxlength");
    t.tap(&["Home"]);
    t.step(vec![key("ShiftLeft"), key("End")]);
    t.step(vec![up("ShiftLeft"), up("End"), key("ControlLeft"), key("X")]);
    assert_eq!(t.el("#t")["value"], "");
    assert_eq!(t.module(|_, u| u.take_copied()), Some("Bo Ż123é".into()));
    t.step(vec![up("X"), key("V")]);
    t.step(vec![up("V"), key("A")]);
    t.step(vec![up("ControlLeft"), up("A"), text("q")]);
    assert_eq!(t.el("#t")["value"], "q");
    // Held keys repeat.
    t.step(vec![text("wertyui")]);
    t.step(vec![key("Backspace")]);
    t.steps(40);
    t.step(vec![up("Backspace")]);
    assert_eq!(t.el("#t")["value"], "qwe");
    t.signals();
    t.tap(&["Enter"]);
    assert_eq!(t.signals(), [r#"submitted ["t","qwe"]"#]);
    t.tap(&["ArrowDown"]);
    assert_eq!(t.focused(), "r");
    t.tap(&["ArrowRight"]);
    assert_eq!(t.el("#r")["value"], 6.0);
}

fn pad(b: &str, v: f32) -> InputEvent {
    InputEvent::PadButton { pad: 0, button: b.into(), value: v }
}

#[test]
fn keys_and_gamepad() {
    let html = r#"<style>.g { display: grid; grid-template-columns: repeat(3, 100px); gap: 10px; max-height: 120px; overflow: auto; } .g button { height: 50px; }</style>
      <div class="g" id="g"><button data-for="i in 12" id="b{{i}}">{{i}}</button></div><button id="last" style="margin-left:250px">Last</button>"#;
    let mut t = show(html, json!({}));
    t.w.input.bindings.insert("jump".into(), vec!["key:Space".into(), "pad:south".into()]);
    t.tap(&["ArrowDown", "Space"]);
    assert_eq!(t.focused(), "", "a HUD does not take keys by itself");
    t.call("grab_focus", &["#b1".into()]).unwrap();
    t.steps(1);
    t.signals();
    // Space belongs to the menu while it has focus.
    t.step(vec![key("Space")]);
    assert!(!t.w.input.just_pressed("jump"));
    assert_eq!(t.signals(), [r#"clicked ["b1"]"#]);
    t.step(vec![up("Space")]);
    t.step(vec![pad("south", 1.0)]);
    t.step(vec![pad("south", 0.0)]);
    assert_eq!(t.signals(), [r#"clicked ["b1"]"#]);
    t.tap(&["ArrowRight", "ArrowDown", "ArrowDown"]);
    assert_eq!(t.focused(), "b8");
    assert!(t.el("#g")["scroll"][1].as_f64().unwrap() > 50.0, "scrolled into view");
    assert_eq!(t.el("#b8")["visible"], true);
    t.tap(&["ArrowDown", "ArrowDown"]);
    assert_eq!(t.focused(), "last");
    t.tap(&["ArrowDown"]);
    assert_eq!(t.focused(), "b2", "wraps around");
    // A held stick moves again after a while.
    let stick = |v: f32| InputEvent::PadAxis { pad: 0, axis: "left_x".into(), value: v };
    t.step(vec![stick(-1.0)]);
    t.steps(5);
    assert_eq!(t.focused(), "b1");
    t.steps(22);
    assert_eq!(t.focused(), "b0");
    t.step(vec![stick(0.0)]);
    t.step(vec![key("Tab")]);
    assert_eq!(t.focused(), "b1");
    // Agents press actions without a device.
    t.step(vec![InputEvent::Action { action: "ui_right".into(), strength: 1.0 }]);
    assert_eq!(t.focused(), "b2");
    // The focused element goes away: focus falls back to the `focus` property.
    t.w.set(t.ui, "focus", "b0".into()).unwrap();
    t.call("set_attribute", &["#b2".into(), "disabled".into(), "".into()]).unwrap();
    t.steps(1);
    assert_eq!(t.focused(), "b0");
    t.step(vec![key("Escape")]);
    assert!(t.w.input.just_pressed("ui_cancel"), "cancel is left to the game");
}

#[test]
fn scrolling_and_touch() {
    let html = r#"<style>#l { height: 200px; width: 300px; overflow-y: auto; background: #222; } #l button { display: block; height: 50px; width: 200px; }</style>
      <div id="l"><button data-for="i in 20" id="b{{i}}">{{i}}</button></div>"#;
    let mut t = show(html, json!({}));
    let y = |t: &mut T| t.el("#l")["scroll"][1].as_f64().unwrap();
    t.step(vec![mouse(50.0, 100.0), InputEvent::Wheel { dx: 0.0, dy: -1.0 }]);
    assert_eq!(y(&mut t), 60.0);
    assert!(t.w.input.is_blocked("wheel:down"));
    // The scrollbar can be dragged.
    t.step(vec![mouse(296.0, 20.0), button(true)]);
    t.step(vec![mouse(296.0, 900.0), button(false)]);
    assert_eq!(y(&mut t), 800.0);
    t.signals();
    let touch = |y: f32, phase| InputEvent::Touch { id: 3, x: 50.0, y, phase };
    use mote_core::input::TouchPhase::*;
    t.step(vec![touch(50.0, Start)]);
    assert!(t.w.input.touches.is_empty());
    t.step(vec![touch(100.0, Move), touch(150.0, Move)]);
    t.step(vec![touch(150.0, End)]);
    assert_eq!(y(&mut t), 700.0);
    assert_eq!(t.signals(), Vec::<String>::new());
    t.step(vec![touch(60.0, Start), touch(62.0, End)]);
    assert_eq!(t.signals(), [r#"clicked ["b15"]"#]);
}

#[test]
fn layers_and_pause() {
    let mut t = files(&[("a.html", r#"<button id="low" style="width:200px;height:100px">a</button>"#), ("b.html", r#"<button id="top" style="width:100px;height:100px">b</button>"#)], json!({}));
    let root = t.w.scene_root();
    let top = t.w.create("UILayer", "Top", root).unwrap();
    t.w.set(top, "document", "b.html".into()).unwrap();
    t.w.set(top, "layer", 20.into()).unwrap();
    t.steps(1);
    t.signals();
    t.click_at(Vec2::new(50.0, 50.0));
    t.click_at(Vec2::new(150.0, 50.0));
    assert_eq!(t.signals(), [r#"clicked ["top"]"#, r#"clicked ["low"]"#]);
    assert_eq!(t.module(|w, u| u.element_at(w, 50.0, 50.0))["id"], "top");
    assert_eq!(t.module(|w, u| u.draw_lists(w)).iter().map(|l| l.layer).collect::<Vec<_>>(), [10, 20]);
    t.w.paused = true;
    t.click_at(Vec2::new(50.0, 50.0));
    assert_eq!(t.signals(), Vec::<String>::new());
    t.w.set(t.ui, "process_mode", "always".into()).unwrap();
    t.w.call(top, "hide", &[]).unwrap();
    t.steps(1);
    t.click_at(Vec2::new(50.0, 50.0));
    assert_eq!(t.signals(), [r#"clicked ["low"]"#]);
    assert_eq!(t.w.call(top, "click", &["#top".into()]).unwrap(), false.into());
    assert_eq!(t.call("click", &["#low".into()]).unwrap(), true.into());
}

const MOVING: &str = r#"<style>
  #a { width: 100px; transition: width 0.5s linear, background 1s; } #a.w { width: 300px; background: red; }
  #b { animation: spin 1s linear infinite; } @keyframes spin { from { transform: rotate(0deg); } to { transform: rotate(360deg); } }
  #c { animation: once 0.2s forwards; opacity: 0; } @keyframes once { to { opacity: 1; } }
</style><div id="a">a</div><div id="b">b</div><div id="c">c</div><input id="t" value="x"><input type="range" id="r"><div id="l" style="height:50px;overflow:auto"><p data-for="i in 9">{{i}}</p></div>"#;

#[test]
fn motion_runs_on_ticks() {
    let mut t = show(MOVING, json!({}));
    t.w.paused = true;
    t.steps(15);
    assert_eq!(t.value("#b", "transform"), "rotate(90deg)");
    assert_eq!(t.value("#c", "opacity"), "1");
    t.call("set_class", &["#a".into(), "w".into()]).unwrap();
    t.steps(16);
    assert_eq!(t.rect("#a")[2], 200.0);
    // Turning round half way starts from where it is: 207 by then.
    t.call("set_class", &["#a".into(), "w".into(), false.into()]).unwrap();
    t.steps(16);
    assert_eq!(t.rect("#a")[2], 153.3);
    t.steps(20);
    assert_eq!(t.rect("#a")[2], 100.0);
}

#[test]
fn snapshots_continue_exactly() {
    let mut t = show(MOVING, json!({"n": 1}));
    let p = t.center("#t");
    t.click_at(p);
    t.call("set_class", &["#a".into(), "w".into()]).unwrap();
    t.steps(7);
    let r = t.rect("#r");
    let l = t.center("#l");
    // In the middle of a transition, a drag, a held key and a selection.
    t.step(vec![key("ShiftLeft"), key("ArrowLeft"), mouse(r[0] as f32 + 30.0, r[1] as f32 + 4.0), button(true)]);
    // A change made after the layout of this tick.
    t.call("set_style", &["#a".into(), "height".into(), "70px".into()]).unwrap();
    let snap = t.w.save_snapshot();
    let run = |t: &mut T| {
        let mut out = vec![];
        for i in 0..60 {
            let events = match i {
                3 => vec![mouse(r[0] as f32 + 90.0, r[1] as f32 + 4.0)],
                5 => vec![button(false), mouse(l.x, l.y), InputEvent::Wheel { dx: 0.0, dy: -0.4 }],
                9 => vec![text("yo")],
                12 => { t.call("set_class", &["#a".into(), "w".into(), false.into()]).unwrap(); vec![up("ArrowLeft"), key("Tab")] }
                _ => vec![],
            };
            t.step(events);
            t.text.clone().borrow_mut().begin_frame();
            out.push((t.w.state_hash(), format!("{:?}", t.module(|w, u| u.draw_lists(w)).iter().map(|l| l.cmds.iter().filter(|c| !format!("{c:?}").contains("Page")).cloned().collect::<Vec<_>>()).collect::<Vec<_>>())));
        }
        out
    };
    let first = run(&mut t);
    t.w.load_snapshot(&snap).unwrap();
    assert_eq!(t.w.save_snapshot(), snap);
    let again = run(&mut t);
    for (i, (a, b)) in first.iter().zip(&again).enumerate() {
        assert_eq!(a.1, b.1, "drawing of tick {i}");
        assert_eq!(a.0, b.0, "state of tick {i}");
    }
    assert!(t.w.load_snapshot(&snap[..snap.len() - 9]).is_err());
}

/// A text field with `pre-wrap` grows with its text; clicking finds the place in any line.
#[test]
fn text_field_over_several_lines() {
    let mut t = show("<style>input { width: 200px; font-size: 16px } #m { white-space: pre-wrap }</style><input id='one'><input id='m'>", json!({}));
    t.call("grab_focus", &["#m".into()]).unwrap();
    t.steps(1);
    let one = t.rect("#m");
    t.step(vec![text("the ground could be a little longer so that a jump is possible")]);
    t.steps(2);
    let many = t.rect("#m");
    assert!(many[3] > one[3] * 1.8, "{one:?} {many:?}");
    assert_eq!(t.rect("#one")[3], one[3]);
    // Far left in the first line, then type.
    t.click_at(Vec2::new(many[0] as f32 + 3.0, many[1] as f32 + 14.0));
    t.step(vec![text("Hm, ")]);
    t.steps(1);
    assert!(t.el("#m")["value"].as_str().unwrap().starts_with("Hm, the ground"), "{}", t.el("#m"));
    // The start of the last line is not the start of the text.
    let r = t.rect("#m");
    t.click_at(Vec2::new(r[0] as f32 + 3.0, (r[1] + r[3]) as f32 - 12.0));
    t.step(vec![text("#")]);
    t.steps(1);
    let v = t.el("#m")["value"].as_str().unwrap().to_string();
    let at = v.find('#').unwrap();
    assert!(at > 30 && at < v.len() - 1, "{v}");
}

#[test]
fn hot_reload_keeps_state() {
    let mut t = files(&[("a.html", r#"<link href="s.css"><div id="l"><button id="b{{i}}" data-for="i in 20">{{n}}</button></div><input id="t">"#), ("s.css", "#l { height: 100px; overflow: auto; } button { display: block; height: 40px; }")], json!({"n": 1}));
    t.call("grab_focus", &["#b9".into()]).unwrap();
    t.call("set_value", &["#t".into(), "typed".into()]).unwrap();
    t.steps(1);
    let y = t.el("#l")["scroll"][1].clone();
    assert!(y.as_f64().unwrap() > 200.0);
    t.assets.0.borrow_mut().insert("s.css".into(), b"#l { height: 120px; overflow: auto; } button { display: block; height: 40px; color: red; }"[..].into());
    t.module(|_, u| u.reload("s.css"));
    t.steps(1);
    assert_eq!(t.value("#b9", "color"), "#ff0000");
    assert_eq!((t.el("#l")["scroll"][1].clone(), t.focused(), t.el("#t")["value"].clone()), (y, "b9".into(), json!("typed")));
    t.assets.0.borrow_mut().insert("s.css".into(), b"button { colr: red; }"[..].into());
    t.module(|_, u| u.reload("s.css"));
    t.steps(1);
    assert!(t.log().iter().any(|l| l.contains("s.css:1: unknown property `colr`")));
}

#[test]
fn checks() {
    let html = r##"<style>
      .panel { background: #222; color: #333; width: 100px; height: 40px; }
      .unusd { color: red; } #gone { color: red; } .on { color: red; }
      .off { position: absolute; left: 900px; top: 10px; width: 50px; height: 20px; background: red; }
      .cover { position: absolute; left: 0; bottom: 0; width: 300px; height: 100px; background: #000; }
    </style>
    <div class="panel unused {{x ? 'on' : ''}}">Some text that is too long for its panel by far</div>
    <button>?</button><div class="off"></div><button id="hid" style="position:absolute;left:10px;bottom:10px">Hid</button><div class="cover"></div>"##;
    let mut t = show(html, json!({"x": false}));
    let c = t.check().join("\n");
    for want in ["runs ", "low contrast", "`.unusd` is unused: no class `unusd` in the markup. Did you mean `unused`?", "`#gone` is unused: no id", "no rule styles the class `unused`",
        "button:nth-child(2): reacts to input but has no id", "is off screen at [900, 10, 50, 20]", "#hid: cannot be clicked: body > div:nth-child(5) covers it"] {
        assert!(c.contains(want), "{want}\n---\n{c}");
    }
    assert!(!c.contains("`.on`"));
    let tree = t.module(|w, u| u.tree(w, w.of_type(mote_core::nodes::UILayer::ID)[0])).unwrap();
    assert_eq!(tree["children"][1]["tag"], "button");
    assert_eq!(tree["children"][1]["focusable"], true);
}

/// `cargo test -p mote-ui --release -- --ignored --nocapture`
#[test]
#[ignore = "measures time"]
fn speed() {
    let html = r##"<style>
      body { display: grid; grid-template-columns: repeat(5, 1fr); gap: 4px; font-size: 12px; } .card { display: flex; flex-direction: column; padding: 4px; background: #222; border-radius: 4px; }
      .card:hover { background: #333; } .card .row { display: flex; justify-content: space-between; } .row span:last-child { color: gold; } .move { animation: m 1s infinite alternate; } @keyframes m { to { opacity: 0; } }
    </style><div class="card" id="c{{i}}" data-for="i in 100"><b>Item {{i}}</b><div class="row"><span>Price</span><span>{{i * n}}</span></div></div><div class="{{on ? 'move' : ''}}">x</div>"##;
    let mut t = show(html, json!({"n": 1, "on": false}));
    let id = t.ui;
    let n = t.module(|w, u| u.find(w, id, "*")).unwrap().len();
    let mut time = |name: &str, f: &mut dyn FnMut(&mut T, usize)| {
        let s = std::time::Instant::now();
        (0..100).for_each(|i| f(&mut t, i));
        println!("{name}: {:.0} us", s.elapsed().as_micros() as f64 / 100.0);
    };
    println!("{n} elements");
    time("idle tick", &mut |t, _| t.steps(1));
    time("first show", &mut |t, _| { t.module(|_, u| u.reload("a.html")); t.steps(1); });
    time("one text changes", &mut |t, i| { t.call("set_text", &["#c50 b".into(), format!("{i}").into()]).unwrap(); t.steps(1); });
    time("all numbers change", &mut |t, i| { t.call("set_data", &["n".into(), (i as i64 + 2).into()]).unwrap(); t.steps(1); });
    time("hover moves", &mut |t, i| t.step(vec![mouse(20.0 + 160.0 * (i % 4) as f32, 20.0)]));
    time("draw", &mut |t, _| { t.text.clone().borrow_mut().begin_frame(); t.module(|w, u| u.draw_lists(w)); });
    t.call("set_data", &["on".into(), true.into()]).unwrap();
    let s = std::time::Instant::now();
    t.steps(100);
    println!("animation tick: {:.0} us", s.elapsed().as_micros() as f64 / 100.0);
}

/// The same with a scrolling list of 400 rows, one change at a time.
#[test]
#[ignore = "measures time"]
fn speed_of_small_changes() {
    let html = r##"<style>
      #list { width: 600px; height: 500px; overflow: auto; font-size: 14px; } .row { display: flex; gap: 8px; padding: 6px 10px; border-bottom: 1px solid #333; background: #181a20; }
      .row:hover { background: #333; } .row .name { flex: 1; } .row .price { color: gold; } .row.hot { color: red; }
    </style><div id="list"><div class="row" id="r{{r.i}}" data-for="r in rows"><b>{{r.i}}</b><span class="name">{{r.name}}</span><span class="price">{{r.price}}</span><button id="buy{{r.i}}">Buy</button></div></div><div id="solo">x</div>"##;
    let rows = |special: i64| (0..400).map(|i| json!({"i": i, "name": format!("Thing number {i}"), "price": if i == 7 { special } else { i * 3 }})).collect::<Vec<_>>();
    let mut t = show(html, json!({"rows": rows(0)}));
    let id = t.ui;
    let n = t.module(|w, u| u.find(w, id, "*")).unwrap().len();
    println!("{n} elements");
    let mut time = |name: &str, f: &mut dyn FnMut(&mut T, usize)| {
        let mut all: Vec<u128> = (0..60).map(|i| { let s = std::time::Instant::now(); f(&mut t, i); s.elapsed().as_micros() }).collect();
        all.sort();
        println!("{name}: {} us", all[30]);
    };
    let style = |t: &mut T, p: &str, v: String| { t.call("set_style", &["#r5".into(), p.into(), v.into()]).unwrap(); t.steps(1); };
    time("idle tick", &mut |t, _| t.steps(1));
    time("transform", &mut |t, i| style(t, "transform", format!("translate({i}px, 0)")));
    time("opacity", &mut |t, i| style(t, "opacity", format!("{}", 0.2 + i as f32 / 100.0)));
    time("color", &mut |t, i| style(t, "color", format!("rgb({i} 0 0)")));
    time("class with a color", &mut |t, i| { t.call("set_class", &["#r5".into(), "hot".into(), (i % 2 == 0).into()]).unwrap(); t.steps(1); });
    time("hover", &mut |t, i| t.step(vec![mouse(50.0, 20.0 + 30.0 * (i % 8) as f32)]));
    time("scroll", &mut |t, i| t.step(vec![InputEvent::Wheel { dx: 0.0, dy: if i % 2 == 0 { -1.0 } else { 1.0 } }]));
    time("one text by set_text", &mut |t, i| { t.call("set_text", &["#r5 .name".into(), format!("Now {i}").into()]).unwrap(); t.steps(1); });
    let data: Vec<Value> = (0..60).map(|i| Value::from_json(&json!({"rows": rows(i)}))).collect();
    time("one text by data", &mut |t, i| { t.w.set(t.ui, "data", data[i].clone()).unwrap(); t.steps(1); });
    time("one width", &mut |t, i| style(t, "width", format!("{}px", 300 + i)));
    time("draw", &mut |t, _| { t.text.clone().borrow_mut().begin_frame(); t.module(|w, u| u.draw_lists(w)); });
}

/// What is patched into the elements and boxes looks exactly like a page built from nothing.
#[test]
fn small_changes_equal_a_new_build() {
    let html = r##"<style>
      .list { width: 300px; height: 200px; overflow: auto } .row { display: flex; gap: 6px; padding: 4px; position: relative }
      .row:hover { background: #333; padding: 6px } .row .name { flex: 1 } .hot { color: red; font-size: 20px } .hot .name::after { content: "!" } .row.hot + .row { margin-top: 5px }
      .wide { width: min(80%, 220px) } .gone { display: none } .up { transform: translate(3px, 4px) rotate(5deg); opacity: .5 } .z { z-index: 3; position: relative }
      .list:has(.z) { background: #112 } .head { position: sticky; top: 0; background: #222 } .row b:nth-of-type(2) { color: lime }
      .box { container-type: inline-size; width: 50% } .box.thin { width: 90px } @container (max-width: 150px) { .in { color: blue; padding: 9px } }
      .mid { transition: width .1s, color .1s } :focus { outline: 2px solid white } .lift .abs { position: absolute; left: 7px; top: 9px }
    </style><div class="list" id="list"><div class="head" id="head">Head {{n}}</div><div class="row mid" id="r{{r.i}}" data-for="r in rows"><b>{{r.i}}</b><b>x</b><span class="name" id="n{{r.i}}">{{r.name}} <i id="i{{r.i}}">it</i></span><button id="b{{r.i}}">Buy {{n}}</button><span data-if="r.i % 2 == 0" class="abs">abs</span></div></div>
    <div class="box" id="box"><div class="in" id="in">inner words that wrap at some width</div></div><p id="p">Some <b id="pb">bold</b> text {{n}} and <button id="pp">in line</button> more</p>
    <svg width="40" height="40" id="s"><circle id="c" cx="{{n}}" cy="20" r="8" fill="red"/></svg><progress id="g" max="10" value="{{n}}"></progress>"##;
    let rows = |n: usize, special: usize| (0..n).map(|i| json!({"i": i, "name": if i == special { "Something longer than the others" } else { "Thing" }})).collect::<Vec<_>>();
    let mut t = show(html, json!({"rows": rows(12, 3), "n": 1}));
    assert_eq!(t.log(), Vec::<String>::new());
    let mut seed = 42u64;
    let mut next = |n: usize| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) as usize % n };
    let look = |t: &mut T| {
        t.text.clone().borrow_mut().begin_frame();
        let id = t.ui;
        let els = t.module(|w, u| u.find(w, id, "*")).unwrap();
        (els.iter().map(|e| e.to_string()).collect::<Vec<_>>(), t.module(|w, u| u.draw_lists(w)).iter().flat_map(|l| l.cmds.iter().map(|c| format!("{c:?}"))).collect::<Vec<_>>())
    };
    for i in 0..600 {
        let r = next(12);
        let target = ["#r", "#n", "#b", "#i"][next(4)].to_string() + &r.to_string();
        let target = if next(4) == 0 { ["#box", "#in", "#p", "#pb", "#head", "#pp"][next(6)].to_string() } else { target };
        let what = next(9);
        let mut note = format!("step {i}: {what} {target}");
        match what {
            0 | 1 => {
                let class = ["hot", "wide", "gone", "up", "z", "thin", "lift"][next(7)];
                note += class;
                t.call("set_class", &[target.as_str().into(), class.into(), (next(3) > 0).into()]).ok();
            }
            2 => {
                let (p, v) = [("width", "77px"), ("color", "#abc"), ("padding", "3px 9px"), ("transform", "scale(1.2)"), ("transform", ""), ("width", ""), ("margin-left", "10%"), ("display", "none"), ("display", ""), ("font-size", "18px"), ("order", "-1"), ("height", "calc(10% + 30px)")][next(12)];
                note += &format!("{p}: {v}");
                t.call("set_style", &[target.as_str().into(), p.into(), v.into()]).ok();
            }
            3 => { t.call("set_text", &["#i1".into(), ["a", "much longer text", ""][next(3)].into()]).unwrap(); }
            4 => { t.w.set(t.ui, "data", Value::from_json(&json!({"rows": rows(12, next(12)), "n": next(3)}))).unwrap(); }
            5 => { t.w.set(t.ui, "data", Value::from_json(&json!({"rows": rows(10 + next(4), 3), "n": 1}))).unwrap(); }
            6 => t.step(vec![mouse(20.0 + next(200) as f32, next(260) as f32), InputEvent::Wheel { dx: 0.0, dy: next(5) as f32 - 2.0 }]),
            7 => t.tap(&["Tab"]),
            _ => { let _ = t.call("set_offset", &[target.as_str().into(), Vec2::new(next(9) as f32, 3.0).into()]); }
        }
        t.steps(1 + next(3));
        let now = look(&mut t);
        let snap = t.w.save_snapshot();
        t.w.load_snapshot(&snap).unwrap();
        let new = look(&mut t);
        let differ: Vec<_> = now.0.iter().zip(&new.0).chain(now.1.iter().zip(&new.1)).filter(|(a, b)| a != b).take(8).collect();
        assert!(differ.is_empty(), "{note}: {differ:#?}");
        assert_eq!((now.0.len(), now.1.len()), (new.0.len(), new.1.len()), "{note}");
    }
}

#[test]
fn nested_scroll_transform_and_media() {
    let html = r#"<style>
      #o { transform: scale(2) translate(10px, 0); transform-origin: top left; width: 200px; height: 100px; overflow: hidden; }
      #o button { width: 50px; height: 30px; margin-left: 170px; }
      @media (max-width: 500px) { #o { width: 90px; } }
      #abs { position: absolute; inset: auto 0 0 auto; width: 10vw; height: 10vh; }
      #f { display: flex; width: 300px; } #f div { flex: 1; } #f .two { flex: 2; order: -1; }
    </style><div id="o"><button id="b">x</button></div><div id="abs"></div><div id="f"><div id="f1"></div><div class="two" id="f2"></div></div>"#;
    let mut t = show(html, json!({}));
    assert_eq!(t.log(), Vec::<String>::new());
    assert_eq!(t.rect("#b"), [360.0, 0.0, 100.0, 60.0]);
    assert_eq!(t.rect("#abs"), [720.0, 540.0, 80.0, 60.0]);
    assert_eq!((t.rect("#f1")[0], t.rect("#f2")[0], t.rect("#f2")[2]), (200.0, 0.0, 200.0));
    // Only the part inside the clip can be clicked.
    t.signals();
    t.click_at(Vec2::new(410.0, 30.0));
    t.click_at(Vec2::new(440.0, 30.0));
    assert_eq!(t.signals(), [r#"clicked ["b"]"#]);
    t.module(|_, u| u.set_viewport(Some(Vec2::new(400.0, 300.0))));
    t.steps(1);
    assert_eq!(t.rect("#abs"), [360.0, 270.0, 40.0, 30.0]);
    assert_eq!(t.rect("#o")[2], 180.0);
}

/// Whatever a project contains, the engine keeps running.
#[test]
fn garbage_does_not_panic() {
    let bits = ["<div", ">", "</div>", "<style>", "</style>", "{", "}", ":", ";", "#a", ".b", "width", "calc(", ")", "1e99px", "-5%", "{{", "}}", "x", "'", "\"", "=", "<input type=range min=5 max=1>", "<select>", "<option>", "grid", "display:", "@media", "(", "@keyframes k", "from", "transform:", "rotate(", "é", "&amp", "&#99999999;", "<!--", "data-for=", "a in b", "url(", "repeat(0,", "repeat(99999, 1fr)", "span 0", "::before", "content:", "/*", "*/", "\\", "linear-gradient(", "var(--a)", "--a: var(--a);", ",", "!important", "9999999999", "animation: k 0s infinite;", "aspect-ratio: 0/0;", "font-size: 0;", "background:"];
    let mut seed = 7u64;
    let mut next = |n: usize| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) as usize % n };
    for i in 0..1500 {
        let body: String = (0..next(40)).map(|_| bits[next(bits.len())].to_string() + [" ", ""][next(2)]).collect();
        let html = match i % 3 { 0 => body, 1 => format!("<style>.b, #a, div {{ {body} }}</style><div id=a class=b>text<div>x</div></div>"), _ => format!("<div id=a style=\"display:grid;{}\">t<b>u</b></div>", body.replace('"', "")) };
        let mut t = show(&html, json!({"b": [1, 2]}));
        t.step(vec![mouse(10.0, 10.0), button(true)]);
        t.step(vec![button(false), key("Tab")]);
        t.text.clone().borrow_mut().begin_frame();
        t.module(|w, u| u.draw_lists(w));
        t.check();
    }
}

#[test]
fn documented_syntax_is_accepted() {
    let html = r##"<style>
      @import "b.css"; @font-face { font-family: Title; src: url("t.ttf") }
      @media (min-width: 900px) and (orientation: landscape), (min-height: 300px) { #a { color: hsl(200 50% 50%); } }
      #a[id^="a"][id$=a][id*=a][class~="k"], * > .k:only-child, .k:nth-last-child(2):is(.a, .b):empty, :root { width: clamp(10px, 50vw, 200px); height: min(20px, 3em); margin: max(1px, 2vw) auto; }
      #a { font: italic 700 1.2rem/1.4 "Title", monospace; background: rgb(1 2 3 / 50%) url(x.svg) center / 10px 20px no-repeat; background: linear-gradient(0.25turn, #fff8, hsla(10, 20%, 30%, 0.5) 40%, transparent); flex: 1 1 0; flex-flow: row wrap;
        border: 1px solid rebeccapurple; border-top: none; border-radius: 4px 8px; text-shadow: 1px 1px #000, 0 0 4px red; -webkit-text-stroke: 1px black; text-decoration: underline; letter-spacing: 0.1em; white-space: pre-line; overflow: auto hidden;
        transition: color 0.2s ease-in, transform 150ms cubic-bezier(0.2, 0, 0, 1.4) 50ms; animation: k 1s steps(4) 2 alternate both paused; transform: translate(-50%, 1em) scale(1, 2) rotate(0.5rad); transform-origin: top left; scrollbar-width: thin; scrollbar-color: #fff #000; object-fit: cover; image-rendering: pixelated; cursor: grab; backdrop-filter: blur(4px); aspect-ratio: 16 / 9; font-variant-numeric: tabular-nums; }
      .g { display: grid; grid: none; }
      .h { display: grid; grid-template: none; grid-template-columns: [a] 1fr; }
      .i { display: grid; grid-template-columns: repeat(auto-fill, minmax(80px, 1fr)); grid-template-areas: "h h" "n m"; grid-auto-flow: row dense; grid-auto-rows: 20px; place-items: center stretch; gap: 1px 2px; } .i > * { grid-area: h; grid-column: 1 / span 2; grid-row: 2; }
      @keyframes k { 0%, 50% { opacity: 0; } to { opacity: 1; } }
    </style><div id="a" class="k">a</div><div class="g h i"></div>"##;
    let mut t = files(&[("a.html", html), ("b.css", "/* only a comment */"), ("x.svg", "<svg viewBox='0 0 20 10'></svg>")], json!({}));
    let bad: Vec<String> = t.log().into_iter().filter(|l| !l.contains("t.ttf") && !l.contains("Title")).collect();
    assert_eq!(bad.len(), 3, "{bad:#?}");
    assert!(bad.iter().all(|b| b.contains("`grid`") || b.contains("`grid-template`") || b.contains("grid-template-columns")), "{bad:#?}");
    assert_eq!(t.value("#a", "opacity"), "0");
}
