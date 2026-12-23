//! Free-form interfaces: drags, shapes, tilted planes, focus between documents, small changes.

mod common;
use common::*;
use mote_core::draw::{DrawCmd, GradientKind, Quad};
use mote_core::glam::Vec2;
use mote_core::input::{InputEvent, TouchPhase};
use mote_core::nodes::UILayer as L;
use mote_core::*;
use serde_json::json;

fn quads(t: &mut T) -> Vec<Quad> {
    cmds(t).into_iter().filter_map(|c| if let DrawCmd::Quad(q) = c { Some(*q) } else { None }).collect()
}
fn cmds(t: &mut T) -> Vec<DrawCmd> {
    t.text.clone().borrow_mut().begin_frame();
    t.module(|w, u| u.draw_lists(w)).into_iter().flat_map(|l| l.cmds).collect()
}
fn touch(phase: TouchPhase, x: f32, y: f32) -> InputEvent {
    InputEvent::Touch { id: 1, x, y, phase }
}
/// Count these signals too, which are only sent if something listens.
fn listen(t: &mut T, signals: &[&str]) {
    for s in signals {
        t.w.connect(t.ui, s, t.ui, "show", vec![], false).unwrap();
    }
}

const CARDS: &str = r#"<style>
  .card { position: absolute; width: 60px; height: 80px; background: #345; } .slot { position: absolute; left: 300px; width: 80px; height: 100px; }
  #a { left: 0; top: 0 } #b { left: 100px; top: 0 } #s1 { top: 0 } #s2 { top: 200px }
  .card:dragging { opacity: .5 } .slot:drop-ready { color: red } .slot:drop-over { color: lime }
</style><div class="slot" id="s1" data-drop=".red"></div><div class="slot" id="s2" data-drop></div>
<div class="card red" id="a" data-drag>A</div><div class="card" id="b" data-drag><button id="in">x</button></div>"#;

#[test]
fn cards_are_dropped_on_slots() {
    let mut t = show(CARDS, json!({}));
    assert_eq!(t.log(), Vec::<String>::new());
    t.signals();
    // A press that does not move far is a click.
    t.step(vec![mouse(30.0, 40.0), button(true)]);
    t.step(vec![mouse(32.0, 41.0)]);
    t.step(vec![button(false)]);
    assert_eq!(t.signals(), [r#"clicked ["a"]"#]);
    t.step(vec![button(true)]);
    t.step(vec![mouse(332.0, 51.0)]);
    let s = t.signals();
    assert!(s.len() == 1 && s[0].starts_with(r#"drag_started ["a","#), "{s:?}");
    // It follows the pointer, in front of everything, and the slots show what they take.
    assert_eq!(t.rect("#a"), [300.0, 10.0, 60.0, 80.0]);
    assert_eq!((t.value("#a", "opacity"), t.value("#s1", "color"), t.value("#s2", "color")), ("0.5".into(), "#00ff00".into(), "#ff0000".into()));
    t.step(vec![button(false)]);
    let s = t.signals();
    assert!(s.len() == 1 && s[0].starts_with(r#"dropped ["a","s1","#) && s[0].contains(r#""cancelled":false"#), "{s:?}");
    assert_eq!(t.rect("#a"), [0.0, 0.0, 60.0, 80.0]);
    // The second card is not for the first slot, and buttons on a card stay buttons.
    let b = t.center("#b");
    t.step(vec![mouse(b.x, b.y + 30.0), button(true)]);
    t.step(vec![mouse(340.0, 50.0)]);
    assert_eq!(t.value("#s1", "color"), "#ffffff");
    t.step(vec![button(false)]);
    assert!(t.signals()[1].starts_with(r#"dropped ["b","","#));
    let p = t.center("#in");
    t.step(vec![mouse(p.x, p.y), button(true)]);
    t.step(vec![mouse(340.0, 250.0)]);
    t.step(vec![button(false)]);
    assert_eq!(t.signals(), Vec::<String>::new());
    // Escape gives up, and the release is not a click.
    t.step(vec![mouse(30.0, 40.0), button(true)]);
    t.step(vec![mouse(330.0, 240.0)]);
    t.step(vec![key("Escape")]);
    t.step(vec![up("Escape"), button(false)]);
    let s = t.signals();
    assert!(s.len() == 2 && s[1].starts_with(r#"dropped ["a","","#) && s[1].contains(r#""cancelled":true"#), "{s:?}");
}

#[test]
fn a_drag_goes_on_after_loading() {
    let mut t = show(CARDS, json!({}));
    t.step(vec![mouse(30.0, 40.0), button(true)]);
    t.step(vec![mouse(320.0, 240.0)]);
    let snap = t.w.save_snapshot();
    t.step(vec![button(false)]);
    let end = t.w.state_hash();
    t.w.load_snapshot(&snap).unwrap();
    assert_eq!(t.rect("#a"), [290.0, 200.0, 60.0, 80.0]);
    t.signals();
    t.step(vec![button(false)]);
    assert!(t.signals()[0].starts_with(r#"dropped ["a","s2","#));
    assert_eq!(t.w.state_hash(), end);
    // The dragged element goes away: the drag ends.
    t.w.load_snapshot(&snap).unwrap();
    t.call("set_style", &["#a".into(), "display".into(), "none".into()]).unwrap();
    t.steps(2);
    let s = t.signals();
    assert!(s.iter().any(|s| s.starts_with("dropped") && s.contains(r#""cancelled":true"#)), "{s:?}");
}

#[test]
fn windows_and_maps_stay_where_they_are_dragged() {
    let html = r#"<style>
      #win { position: absolute; left: 100px; top: 100px; width: 200px; height: 150px; background: #222 } #bar { height: 20px; background: #444 } #body { height: 100px; background: #333 }
      #frame { position: absolute; left: 400px; top: 0; width: 200px; height: 200px; overflow: hidden } #map { position: absolute; left: 0; top: 0; width: 600px; height: 600px; background: #131 }
      #turned { transform: scale(2); transform-origin: 0 0; position: absolute; left: 0; top: 300px } #tiny { width: 20px; height: 20px; background: red }
    </style><div id="win" data-drag="move"><div id="bar" data-handle></div><div id="body"></div></div>
    <div id="frame"><div id="map" data-drag="move"></div></div><div id="turned"><div id="tiny" data-drag="move"></div></div>"#;
    let mut t = show(html, json!({}));
    let drag = |t: &mut T, a: (f32, f32), b: (f32, f32)| {
        t.step(vec![mouse(a.0, a.1), button(true)]);
        t.step(vec![mouse((a.0 + b.0) / 2.0, b.1)]);
        t.step(vec![mouse(b.0, b.1)]);
        t.step(vec![button(false)]);
    };
    // Only the bar moves it.
    drag(&mut t, (150.0, 180.0), (190.0, 200.0));
    assert_eq!(t.rect("#win")[..2], [100.0, 100.0]);
    drag(&mut t, (150.0, 110.0), (190.0, 130.0));
    assert_eq!(t.rect("#win")[..2], [140.0, 120.0]);
    assert_eq!(t.call("get_offset", &["#win".into()]).unwrap(), Vec2::new(40.0, 20.0).into());
    // Not out of the screen.
    drag(&mut t, (190.0, 130.0), (-300.0, 130.0));
    assert_eq!(t.rect("#win")[0], 0.0);
    // The map covers its frame.
    drag(&mut t, (500.0, 100.0), (400.0, 40.0));
    assert_eq!(t.call("get_rect", &["#map".into()]).unwrap(), glam::Vec4::new(300.0, -60.0, 600.0, 600.0).into());
    drag(&mut t, (500.0, 100.0), (790.0, 190.0));
    assert_eq!(t.call("get_rect", &["#map".into()]).unwrap(), glam::Vec4::new(400.0, 0.0, 600.0, 600.0).into());
    // Inside something scaled it still follows the pointer.
    drag(&mut t, (20.0, 320.0), (60.0, 340.0));
    assert_eq!(t.rect("#tiny"), [40.0, 320.0, 40.0, 40.0]);
    t.call("set_offset", &["#tiny".into(), Vec2::ZERO.into()]).unwrap();
    t.steps(1);
    assert_eq!(t.rect("#tiny"), [0.0, 300.0, 40.0, 40.0]);
}

#[test]
fn a_finger_drags_or_scrolls() {
    let html = r#"<style>#l { width: 200px; height: 100px; overflow: auto; background: #111 } .r { height: 60px } #c { background: #555 }</style>
      <div id="l"><div class="r" id="c" data-drag></div><div class="r"></div><div class="r"></div></div>"#;
    let mut t = show(html, json!({}));
    t.step(vec![touch(TouchPhase::Start, 50.0, 90.0)]);
    t.step(vec![touch(TouchPhase::Move, 50.0, 70.0)]);
    t.step(vec![touch(TouchPhase::End, 50.0, 70.0)]);
    assert_eq!(t.el("#l")["scroll"], json!([0.0, 20.0]));
    t.signals();
    t.step(vec![touch(TouchPhase::Start, 50.0, 20.0)]);
    t.step(vec![touch(TouchPhase::Move, 80.0, 50.0)]);
    t.step(vec![touch(TouchPhase::End, 80.0, 50.0)]);
    let s = t.signals();
    assert!(s[0].starts_with("drag_started") && s[0].contains(r#""button":"touch""#) && s[1].starts_with("dropped"), "{s:?}");
    assert_eq!(t.el("#l")["scroll"], json!([0.0, 20.0]));
}

/// Presses, releases and the wheel reach scripts that listen, and never the game behind.
#[test]
fn pointer_signals_and_what_the_game_sees() {
    let html = r#"<div id="d" style="position: absolute; left: 100px; top: 50px; width: 100px; height: 100px; background: #333; transform: rotate(90deg)"></div>"#;
    let mut t = show(html, json!({}));
    let right = |pressed| InputEvent::MouseButton { button: "right".into(), pressed };
    let wheel = || InputEvent::Wheel { dx: 0.0, dy: -1.0 };
    t.signals();
    t.step(vec![mouse(110.0, 60.0), button(true), wheel()]);
    t.step(vec![button(false)]);
    assert_eq!(t.signals(), [r#"clicked ["d"]"#]);
    listen(&mut t, &["pressed", "released", "wheel"]);
    t.step(vec![mouse(110.0, 60.0), right(true), wheel()]);
    assert!(t.w.input.events.iter().all(|e| matches!(e, InputEvent::MouseMove { .. })), "{:?}", t.w.input.events);
    assert!(t.w.input.is_blocked("mouse:right"));
    t.step(vec![mouse(500.0, 500.0), right(false)]);
    // The release belongs to the press, wherever it happens.
    assert!(t.w.input.events.iter().all(|e| matches!(e, InputEvent::MouseMove { .. })), "{:?}", t.w.input.events);
    let s = t.signals();
    assert_eq!(s.len(), 3, "{s:?}");
    let event = |s: &str| serde_json::from_str::<serde_json::Value>(s.split_once(' ').unwrap().1).unwrap()[1].clone();
    let e = event(&s[0]);
    // Turned by 90 degrees: near the top left on the screen is near the bottom left of the element.
    let close = |v: &serde_json::Value, x: f64, y: f64| (v[0].as_f64().unwrap() - x).abs() < 0.01 && (v[1].as_f64().unwrap() - y).abs() < 0.01;
    assert!(s[0].starts_with("pressed") && e["button"] == "right" && close(&e["position"], 110.0, 60.0) && close(&e["local"], 10.0, 90.0), "{e}");
    assert!(s[1].starts_with("wheel") && close(&event(&s[1])["delta"], 0.0, 60.0), "{s:?}");
    assert!(s[2].starts_with("released"));
    // Beside the element all of it is the game's.
    t.step(vec![right(true), wheel()]);
    assert_eq!(t.w.input.events.len(), 2);
}

#[test]
fn places_and_scrolling_from_scripts() {
    let html = r#"<style>#l { width: 100px; height: 100px; overflow: auto } .r { height: 40px }</style><div id="l"><div class="r" data-for="i in 10" id="r{{i}}">{{i}}</div></div><p id="t">x</p>"#;
    let mut t = show(html, json!({}));
    let rect = |t: &mut T, s: &str| if let Value::Vec4(v) = t.call("get_rect", &[s.into()]).unwrap() { v } else { panic!() };
    assert_eq!(rect(&mut t, "#r3"), glam::Vec4::new(0.0, 120.0, 100.0, 40.0));
    t.call("scroll_into_view", &["#r9".into()]).unwrap();
    assert_eq!(t.call("get_scroll", &["#l".into()]).unwrap(), Vec2::new(0.0, 300.0).into());
    t.call("set_scroll", &["#l".into(), Vec2::new(0.0, 9999.0).into()]).unwrap();
    assert_eq!(t.call("get_scroll", &["#l".into()]).unwrap(), Vec2::new(0.0, 300.0).into());
    t.steps(1);
    assert_eq!(rect(&mut t, "#r9").y, 60.0);
    // Already right in the tick of the change.
    t.call("set_style", &["#r0".into(), "height".into(), "90px".into()]).unwrap();
    assert_eq!(rect(&mut t, "#r0").w, 90.0);
    assert_eq!(t.call("element_at", &[Vec2::new(10.0, 90.0).into()]).unwrap(), "r8".into());
    assert_eq!(t.call("element_at", &[Vec2::new(700.0, 500.0).into()]).unwrap(), "".into());
    assert!(t.call("get_rect", &["#nope".into()]).is_err());
}

/// The text fits the box but not the room inside the padding, so it needs a second line.
#[test]
fn padded_flex_items_have_room_for_all_lines() {
    let html = r#"<style>#row { display: flex; width: 200px } #a { padding: 0 20px; width: 100% } #b { flex: none; width: 60px }</style>
      <div id="row"><div id="a">About eighteen chr</div><div id="b"></div></div><div id="one" style="display: inline-block">About</div>"#;
    let mut t = show(html, json!({}));
    let (a, one) = (t.rect("#a"), t.rect("#one"));
    assert_eq!(a[2], 140.0);
    assert_eq!(a[3], one[3] * 2.0, "two lines");
}

#[test]
fn focus_finds_the_near_neighbour() {
    let html = r#"<style>button { position: absolute; width: 80px; height: 30px } #a { left: 0; top: 0 } #near { left: 300px; top: 10px } #far { left: 90px; top: 400px } #odd { left: 600px; top: 500px }
      #near { nav-right: #odd; nav-up: none }</style><button id="a">a</button><button id="near">n</button><button id="far">f</button><button id="odd">o</button>"#;
    let mut t = show(html, json!({}));
    t.call("grab_focus", &["#a".into()]).unwrap();
    t.tap(&["ArrowRight"]);
    assert_eq!(t.focused(), "near");
    t.tap(&["ArrowUp"]);
    assert_eq!(t.focused(), "near");
    t.tap(&["ArrowRight"]);
    assert_eq!(t.focused(), "odd");
}

#[test]
fn focus_goes_from_layer_to_layer() {
    let page = |id: &str, x: u32| format!("<style>button {{ position: absolute; left: {x}px; top: 100px; width: 80px; height: 30px }}</style><button id='{id}'>x</button>");
    let (a, b, c) = (page("a", 0), page("b", 300), "<div style='position: absolute; left: 290px; top: 0; width: 200px; height: 400px; background: #000'></div>");
    let mut t = files(&[("a.html", &a), ("b.html", &b), ("c.html", c)], json!({}));
    let root = t.w.scene_root();
    let other = t.w.create("UILayer", "Other", root).unwrap();
    t.w.set(other, "document", "b.html".into()).unwrap();
    t.w.set(other, "layer", 5.into()).unwrap();
    t.call("grab_focus", &["#a".into()]).unwrap();
    t.steps(1);
    t.tap(&["ArrowRight"]);
    assert_eq!((t.focused(), t.w.node(other).str(L::focused).to_string()), ("".into(), "b".into()));
    t.tap(&["ArrowLeft"]);
    assert_eq!(t.focused(), "a");
    t.tap(&["Tab"]);
    assert_eq!(t.w.node(other).str(L::focused), "b");
    t.tap(&["Tab"]);
    // What another layer covers cannot be reached.
    let cover = t.w.create("UILayer", "Cover", root).unwrap();
    t.w.set(cover, "document", "c.html".into()).unwrap();
    t.steps(1);
    t.tap(&["ArrowRight"]);
    assert_eq!(t.focused(), "a");
}

#[test]
fn details_dialogs_and_tooltips() {
    let html = r#"<details id="d"><summary id="s">More</summary><p id="p">Text</p></details><button id="b" title="What it does">x</button>
      <dialog id="q" open="{{ask}}"><button id="yes">Yes</button></dialog>"#;
    let mut t = show(html, json!({"ask": false}));
    assert_eq!(t.log(), Vec::<String>::new());
    let seen = |t: &mut T, s: &str| t.el(s)["visible"] == true;
    assert!(!seen(&mut t, "#p") && !seen(&mut t, "#q"));
    t.signals();
    let p = t.center("#s");
    t.click_at(p);
    assert_eq!(t.signals(), [r#"changed ["d",true]"#, r#"clicked ["s"]"#]);
    t.steps(1);
    assert!(seen(&mut t, "#p"));
    // A tooltip after half a second, beside the button and inside the screen.
    let b = t.center("#b");
    t.step(vec![mouse(b.x, b.y)]);
    t.steps(20);
    let id = t.ui;
    let tip = |t: &mut T| t.module(|w, u| u.find(w, id, "::tooltip")).ok().map(|v| v[0].clone());
    assert!(tip(&mut t).is_none());
    t.steps(15);
    let r: [f64; 4] = serde_json::from_value(tip(&mut t).expect("a tooltip")["rect"].clone()).unwrap();
    assert!(r[1] > t.rect("#b")[1] + 10.0 && r[0] >= 0.0, "{r:?}");
    t.step(vec![mouse(700.0, 500.0)]);
    t.steps(2);
    assert!(tip(&mut t).is_none());
    // A dialog sits in the middle, takes the focus and covers the rest.
    t.call("grab_focus", &["#b".into()]).unwrap();
    t.w.set(t.ui, "data", Value::from_json(&json!({"ask": true}))).unwrap();
    t.steps(2);
    let q = t.rect("#q");
    assert!((q[0] + q[2] / 2.0 - 400.0).abs() < 1.0 && (q[1] + q[3] / 2.0 - 300.0).abs() < 1.0, "{q:?}");
    t.signals();
    t.click_at(b);
    assert_eq!(t.signals().iter().filter(|s| s.starts_with("clicked")).count(), 0);
    t.tap(&["Tab"]);
    assert_eq!(t.focused(), "yes");
    t.tap(&["Escape"]);
    t.steps(1);
    assert!(t.signals().contains(&r#"changed ["q",false]"#.to_string()));
    assert!(!seen(&mut t, "#q"));
    for (open, now) in [("true", true), ("false", false), ("true", true)] {
        t.call("set_attribute", &["#q".into(), "open".into(), open.into()]).unwrap();
        t.steps(1);
        assert_eq!(seen(&mut t, "#q"), now);
    }
}

#[test]
fn newer_selectors_and_conditions() {
    let html = r#"<style>
      p { color: #111111 } p:nth-of-type(2) { color: #222222 } .card:has(> img, .new) { color: #333333 }
      .menu { color: #444444; & .item { color: #555555; &.on { color: #666666 } } .deep & { color: #777777 } @media (min-width: 100px) { width: 50px } }
      #box { container-type: inline-size; width: 300px } #box.slim { width: 100px } #in { color: #888888 } @container (width < 200px) { #in { color: #999999 } }
      #m { width: min(50%, 300px); height: calc(max(10px, 5%) + 2px); color: color-mix(in srgb, #ff0000 50%, #0000ff) }
      @media (prefers-reduced-motion: reduce) { #m { color: #abcdef } }
      #r { width: 100px; aspect-ratio: 2 } #clamp { width: 100px; line-clamp: 2 } #free { width: 100px }
    </style><p id="p1">a</p><b>x</b><p id="p2">b</p><div class="card" id="c1"><span class="new">n</span></div><div class="card" id="c2"></div>
    <div class="menu" id="menu"><i class="item" id="i1">x</i><i class="item on" id="i2">x</i></div><div class="deep"><div class="menu" id="m2"></div></div>
    <div id="box"><div id="in">x</div></div><div id="m"></div><div id="r"></div><p id="clamp">Many words that take several lines in here</p><p id="free">Many words that take several lines in here</p>
    <p id="chem">H<sub>2</sub>O</p>"#;
    let mut t = show(html, json!({}));
    assert_eq!(t.log(), Vec::<String>::new());
    let color = |t: &mut T, s: &str| t.value(s, "color");
    for (s, c) in [("#p1", "#111111"), ("#p2", "#222222"), ("#c1", "#333333"), ("#c2", "#ffffff"), ("#menu", "#444444"), ("#i1", "#555555"), ("#i2", "#666666"), ("#m2", "#777777"), ("#in", "#888888"), ("#m", "#800080")] {
        assert_eq!(color(&mut t, s), c, "{s}");
    }
    assert_eq!((t.rect("#m")[2], t.rect("#m")[3], t.rect("#menu")[2], t.rect("#r")[3]), (300.0, 32.0, 50.0, 50.0));
    assert!(t.rect("#clamp")[3] == 40.0 && t.rect("#free")[3] > 40.0);
    t.call("set_class", &["#box".into(), "slim".into()]).unwrap();
    t.w.set(t.ui, "reduced_motion", true.into()).unwrap();
    t.steps(1);
    assert_eq!((color(&mut t, "#in"), color(&mut t, "#m")), ("#999999".into(), "#abcdef".into()));
}

#[test]
fn sticky_heads_stay_in_view() {
    let html = r#"<style>#l { width: 200px; height: 100px; overflow: auto } .g { height: 150px } .h { position: sticky; top: 0; height: 20px }</style>
      <div id="l"><div class="g"><div class="h" id="h1">1</div></div><div class="g"><div class="h" id="h2">2</div></div></div>"#;
    let mut t = show(html, json!({}));
    let mut at = |y: f32| {
        t.call("set_scroll", &["#l".into(), Vec2::new(0.0, y).into()]).unwrap();
        t.steps(1);
        (t.rect("#h1")[1], t.rect("#h2")[1])
    };
    assert_eq!(at(0.0), (0.0, 150.0));
    assert_eq!(at(60.0), (0.0, 90.0));
    // The end of its group pushes it out.
    assert_eq!(at(140.0), (-10.0, 10.0));
    assert_eq!(at(180.0), (-50.0, 0.0));
}

/// Transforms that leave the plane, clip paths and drawings are hit where they are seen.
#[test]
fn free_shapes_take_the_pointer_where_they_are_seen() {
    let html = r#"<style>
      div { position: absolute; width: 100px; height: 100px; background: #345 } #tri { left: 0; top: 0; clip-path: polygon(0 0, 100% 0, 0 100%) } #round { left: 200px; top: 0; clip-path: circle(50%) }
      #room { left: 400px; top: 0; background: none; perspective: 200px } #tilt { transform: rotateY(60deg) } #skew { left: 0; top: 200px; transform: skewX(45deg) }
      svg { position: absolute; left: 200px; top: 200px; width: 200px; height: 200px } #ring { pointer-events: auto }
    </style><div id="tri"></div><div id="round"></div><div id="room"><div id="tilt"></div></div><div id="skew"></div>
    <svg viewBox="0 0 100 100"><circle id="ring" cx="50" cy="50" r="40" fill="none" stroke="red" stroke-width="10"/><g transform="translate(50 50)"><path id="leaf" tabindex="0" d="M0 0 L20 0 L0 20 Z" fill="blue"/></g></svg>"#;
    let mut t = show(html, json!({}));
    assert_eq!(t.log(), Vec::<String>::new());
    t.signals();
    let mut hit = |x: f32, y: f32| {
        t.click_at(Vec2::new(x, y));
        t.signals().first().map_or(String::new(), |s| s.split('"').nth(1).unwrap().to_string())
    };
    assert_eq!((hit(20.0, 20.0), hit(80.0, 80.0)), ("tri".into(), "".into()));
    assert_eq!((hit(250.0, 50.0), hit(205.0, 5.0)), ("round".into(), "".into()));
    // Half as wide when turned; the near side is taller than the element was.
    assert_eq!((hit(450.0, 50.0), hit(405.0, 50.0)), ("tilt".into(), "".into()));
    assert_eq!((hit(20.0, 290.0), hit(90.0, 290.0)), ("".into(), "skew".into()), "the bottom has moved right");
    assert_eq!((hit(380.0, 300.0), hit(300.0, 250.0), hit(310.0, 310.0)), ("ring".into(), "".into(), "leaf".into()));
    assert_eq!(t.rect("#leaf"), [300.0, 300.0, 40.0, 40.0]);
}

#[test]
fn looks_become_drawing_commands() {
    let html = r##"<style>div { width: 100px; height: 50px }
      #i { box-shadow: inset 0 2px 6px #000000 } #d { border: 4px dashed red } #c { background: conic-gradient(from 90deg, red, blue 50%, red) } #r { background: repeating-linear-gradient(90deg, red 0 10px, blue 10px 20px) }
      #f { filter: grayscale(1); background: #ff0000 } #s { filter: drop-shadow(0 4px 6px #123456) blur(2px); opacity: .5; background: red } #m { mix-blend-mode: multiply; background: red } #at { background: radial-gradient(circle 20px at 25% 50%, red, blue) }
    </style><div id="i"></div><div id="d"></div><div id="c"></div><div id="r"></div><div id="f"></div><div id="s"></div><div id="m"></div><div id="at"></div>
    <svg width="20" height="20" stroke="#00ff00"><path d="M2 2 C 2 18 18 2 18 18" fill="none" stroke-width="2" stroke-dasharray="3 2"/></svg>"##;
    let mut t = show(html, json!({}));
    assert_eq!(t.log(), Vec::<String>::new());
    let q = quads(&mut t);
    assert!(q.iter().any(|q| q.inset.is_some() && q.blur == 6.0));
    let dashes = q.iter().find(|q| q.shape.is_some() && q.color.x == 1.0).unwrap().shape.clone().unwrap();
    assert!(dashes.stroke == 4.0 && dashes.lines.len() >= 20, "{}", dashes.lines.len());
    let g: Vec<_> = q.iter().filter_map(|q| q.gradient.clone()).collect();
    assert_eq!(g.iter().map(|g| (g.kind, g.repeat)).collect::<Vec<_>>(), [(GradientKind::Conic, false), (GradientKind::Linear, true), (GradientKind::Radial, false)]);
    assert_eq!((g[0].angle, g[1].stops[1].0, g[2].center, g[2].radius), (90.0, 0.1, Vec2::new(-25.0, 0.0), Vec2::splat(20.0)));
    assert!(q.iter().any(|q| (q.color.x - 0.2126).abs() < 1e-3 && q.color.x == q.color.y), "red became grey");
    assert!(q.iter().any(|q| q.shape.is_some() && q.color.y == 1.0));
    let c = cmds(&mut t);
    let groups: Vec<_> = c.iter().filter_map(|c| if let DrawCmd::PushGroup(g) = c { Some(g) } else { None }).collect();
    assert_eq!(groups.len(), 2);
    assert_eq!((groups[0].opacity, groups[0].blur, groups[0].shadows[0].0), (0.5, 2.0, Vec2::new(0.0, 4.0)));
    assert_eq!(c.iter().filter(|c| matches!(c, DrawCmd::PopGroup)).count(), 2);
}

/// Things around a center, placed by their number.
#[test]
fn angles_are_calculated() {
    let html = r#"<style>i { position: absolute; width: 20px; height: 20px; background: red } .a { left: 100px; top: 100px; transform: rotate(calc(var(--i) * 90deg)) translate(0, -50px) rotate(calc(0turn - var(--i) * 0.25turn)) }
      .b { left: calc(300px + cos(var(--i) * 60deg) * 100px); top: calc(200px - sin(var(--i) * 60deg) * 100px); transition: opacity calc(var(--i) * 100ms) }</style>
      <i id="a1" class="a" style="--i: 1"></i><i id="a2" class="a" style="--i: 2"></i><i id="b1" class="b" style="--i: 1"></i><i id="b3" class="b" style="--i: 3"></i>"#;
    let mut t = show(html, json!({}));
    assert_eq!(t.log(), Vec::<String>::new());
    for (id, x, y) in [("#a1", 150.0, 100.0), ("#a2", 100.0, 150.0), ("#b1", 350.0, 113.4), ("#b3", 200.0, 200.0)] {
        let r = t.rect(id);
        assert!((r[0] - x).abs() < 0.1 && (r[1] - y).abs() < 0.1, "{id} {r:?}");
    }
    assert_eq!(t.value("#b3", "transition-duration"), "0.3");
}

#[test]
fn missing_characters_are_named_once() {
    let mut t = show("<p>\u{4e2d}\u{4e2d}</p>", json!({}));
    t.steps(3);
    let log: Vec<_> = t.log().into_iter().filter(|l| l.contains('\u{4e2d}')).collect();
    assert!(log.len() == 1 && log[0].contains("U+4E2D"), "{log:?}");
    assert!(quads(&mut t).len() >= 2, "a box for each");
}
