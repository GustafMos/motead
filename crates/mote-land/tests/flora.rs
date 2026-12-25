use mote_core::glam::{DVec2, Vec3};
use mote_core::{MemoryAssets, Settings, Value, World};
use mote_land::Lands;
use std::rc::Rc;

const RECIPE: &str = r##"{
  "size": 8000,
  "flora": "flora.json",
  "bands": [
    {"name": "hills", "at": 0.2, "height": 300, "relief": 200, "woods": 0.5, "fields": 0.4, "trees": [["spruce", 1]], "names": ["Upper", "Lower", "Inner"]},
    {"name": "plain", "at": 0.7, "height": 60, "relief": 15, "rough": 0.5, "woods": 0.1, "fields": 0.7, "trees": [["spruce", 1]], "names": ["East", "West", "North"]}
  ],
  "houses": [{"name": "cottage", "width": 9, "depth": 7, "height": 4}],
  "trees": [{"name": "spruce", "height": 15, "width": 5, "color": "#2f4a2e"}],
  "places": [{"kind": "village", "count": 8, "layout": "along", "radius": 130, "people": 150, "apart": 900, "houses": [["cottage", 1]]}]
}"##;
const FLORA: &str = r#"{"share": 0.5, "species": [
  {"name": "yarrow", "on": [["meadow", 1]], "season": [3.9, 1.7], "high": [0.4, 0.7]},
  {"name": "arnica", "on": [["meadow", 1]], "heights": [220, 2000], "high": [0.3, 0.5]},
  {"name": "nettle", "on": [["house", 5]], "radius": [1.5, 4], "high": [0.6, 1.2]}
]}"#;

fn world(flora: &str) -> World {
    let files = MemoryAssets::new(&[("main.scene", "[Node3D] Root\n"), ("land.json", RECIPE), ("flora.json", flora)]);
    let mut w = World::new(Settings::default(), Rc::new(files));
    w.add_module(Box::new(Lands::new()));
    w.start().unwrap();
    w
}
fn call(w: &mut World, f: &str, a: &[Value]) -> Value {
    w.call_global(f, a).unwrap_or_else(|e| panic!("{e}"))
}
fn patches(w: &mut World, at: Vec3, radius: f64) -> Vec<(String, i64, Vec3, f64)> {
    let all = call(w, "land.flora", &[at.into(), radius.into()]);
    all.as_list().iter().map(|p| (p.field("kind").as_str().to_string(), p.field("id").as_i64(), p.field("position").as_vec3(), p.field("radius").as_f64())).collect()
}

#[test]
fn plants_grow_where_they_like_it_and_always_at_the_same_places() {
    let mut w = world(FLORA);
    call(&mut w, "land.open", &["land.json".into(), 7.into()]);
    let mut all = vec![];
    for x in -3..=3 {
        for z in -3..=3 {
            all.extend(patches(&mut w, Vec3::new(x as f32 * 1000.0, 0.0, z as f32 * 1000.0), 300.0));
        }
    }
    let of = |name: &str| all.iter().filter(|p| p.0 == name).collect::<Vec<_>>();
    assert!(of("yarrow").len() > 100, "{}", of("yarrow").len());
    assert!(!of("arnica").is_empty());
    // Not in the plain, except for the soft edge of 40 m.
    assert!(of("arnica").iter().all(|p| p.2.y > 178.0));

    // Nettles grow beside houses.
    let villages: Vec<Vec3> = call(&mut w, "land.places", &["village".into()]).as_list().iter().map(|p| p.field("position").as_vec3()).collect();
    let nettles: Vec<_> = villages.iter().flat_map(|v| patches(&mut w, *v, 150.0)).filter(|p| p.0 == "nettle").collect();
    assert!(nettles.len() > 3, "{}", nettles.len());
    assert!(nettles.iter().all(|p| p.3 >= 1.5 && p.3 <= 4.0));

    // A smaller question gives the same patches, and so does another start.
    let (_, id, at, _) = all[0].clone();
    assert!(patches(&mut w, at, 2.0).iter().any(|p| p.1 == id));
    let mut again = world(FLORA);
    call(&mut again, "land.open", &["land.json".into(), 7.into()]);
    assert!(patches(&mut again, at, 2.0).iter().any(|p| p.1 == id && p.2 == at));
    call(&mut again, "land.thin", &[id.into(), 0.2.into()]);
}

#[test]
fn single_plants_stay_inside_of_their_patch() {
    let mut r = mote_land::recipe::Recipe::parse(RECIPE).unwrap();
    r.load(|_| Some(FLORA.as_bytes().to_vec())).unwrap();
    let land = mote_land::ground::Land::new(r, 7);
    for p in land.flora(DVec2::splat(-400.0), DVec2::splat(400.0)) {
        assert_eq!(land.patch_of(p.id), Some(p));
        assert!(p.plants > 0 && p.stand(land.seed).all(|(at, _)| at.distance(p.at) <= p.radius as f64 + 1e-3));
    }
}

#[test]
fn mistakes_in_the_file_are_explained() {
    let mut w = world(&FLORA.replace("[1.5, 4]", "[1.5, 40]"));
    let e = w.call_global("land.open", &["land.json".into(), 7.into()]).unwrap_err().to_string();
    assert!(e.contains("nettle") && e.contains("radius"), "{e}");
}
