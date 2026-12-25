//! Where the wide streets of old towns have no house beside them: `fronts recipe.json seed`.
use mote_core::glam::DVec2;
use mote_land::ground::Land;
use mote_land::recipe::Recipe;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut r = Recipe::parse(&std::fs::read_to_string(&a[1]).expect("the recipe")).unwrap_or_else(|e| panic!("{e}"));
    let folder = std::path::Path::new(&a[1]).parent().expect("a file").to_path_buf();
    r.load(|f| std::fs::read(folder.join(f)).ok()).unwrap_or_else(|e| panic!("{e}"));
    let l = Land::new(r, a[2].parse().unwrap());
    for (i, s) in l.network.sites.iter().enumerate().filter(|s| l.recipe.places[s.1.place].ring) {
        let near: Vec<_> = l.houses.iter().filter(|h| h.site == i).collect();
        let (mut all, mut free, mut gaps) = (0, 0, vec![]);
        for w in l.streets.iter().filter(|w| w.half > 5.0 && w.a.distance(s.at) < s.radius as f64 * 1.5) {
            let (d, long) = ((w.b - w.a).normalize_or_zero(), w.a.distance(w.b));
            for side in [-1.0, 1.0] {
                let out = DVec2::new(-d.y, d.x) * side;
                let mut from = None;
                for k in 0..=(long / 2.0) as usize {
                    let q = w.a + d * k as f64 * 2.0 + out * (w.half + w.walk + 4.0) as f64;
                    let bare = near.iter().all(|h| h.distance(q) > 1.5)
                        && !l.streets.iter().any(|o| { let (e, m) = ((o.b - o.a).normalize_or_zero(), o.a.distance(o.b)); (q - o.a - e * (q - o.a).dot(e).clamp(0.0, m)).length() < (o.half + o.walk + 1.0) as f64 });
                    all += 1;
                    if bare { free += 1; from.get_or_insert(q); }
                    if !bare || k == (long / 2.0) as usize {
                        if let Some(f) = from.take().filter(|f: &DVec2| f.distance(q) > 18.0) { gaps.push(format!("{:.0},{:.0}..{:.0},{:.0}", f.x, f.y, q.x, q.y)); }
                    }
                }
            }
        }
        println!("{} at {:.0}: {free} of {all} bare, parks {:?}\n  {}", s.name, s.at, l.parks.iter().filter(|p| p.0.distance(s.at) < s.radius as f64).map(|p| p.0.round()).collect::<Vec<_>>(), gaps.join("  "));
    }
}
