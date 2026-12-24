//! Breeds, ages and what makes every animal its own.

use super::coat::{Coat, Marks};
use super::shape::{Build, Species};
use super::{Age, Animal};
use crate::maths::*;
use crate::paint::rgb;
use crate::Bad;

/// What grows on the head.
#[derive(Clone, Copy, PartialEq)]
pub enum Horns { None, Cow, Steppe, Goat, Screw, Stag, Roebuck, Tusks, Bison }

/// Name, height at the withers in metres, coats from the usual to the rare.
struct Breed {
    name: &'static str,
    of: Species,
    tall: f32,
    coats: &'static [&'static str],
    build: fn(&mut Build),
}

const BREEDS: &[Breed] = &[
    // Horses of old Austria-Hungary.
    Breed { name: "warmblood", of: Species::Horse, tall: 1.62, coats: &["bay", "chestnut", "black", "dark-bay"], build: |_| {} },
    Breed { name: "haflinger", of: Species::Horse, tall: 1.42, coats: &["haflinger"], build: |b| { (b.legs, b.bone, b.bulk, b.neck, b.belly, b.head) = (0.92, 1.15, 1.10, 1.12, 0.15, 1.02) } },
    Breed { name: "noriker", of: Species::Horse, tall: 1.60, coats: &["chestnut", "black", "dapple", "bay"], build: |b| { (b.legs, b.bone, b.bulk, b.neck, b.belly, b.feather, b.head, b.snout) = (0.90, 1.40, 1.24, 1.30, 0.2, 1.0, 1.05, 1.08) } },
    Breed { name: "lipizzaner", of: Species::Horse, tall: 1.55, coats: &["grey", "grey", "dapple"], build: |b| { (b.legs, b.neck, b.lift, b.bulk, b.snout) = (0.95, 1.14, 0.14, 1.05, 1.06) } },
    Breed { name: "hucul", of: Species::Horse, tall: 1.34, coats: &["dun", "bay", "pinto"], build: |b| { (b.legs, b.bone, b.bulk, b.belly, b.head, b.neck) = (0.86, 1.12, 1.12, 0.35, 1.08, 1.08) } },
    // Dogs.
    Breed { name: "shepherd", of: Species::Dog, tall: 0.62, coats: &["saddle", "saddle", "wolf", "black"], build: |b| { (b.fur, b.brush, b.bone, b.head, b.snout) = (0.85, 0.85, 1.22, 1.10, 1.08) } },
    Breed { name: "hound", of: Species::Dog, tall: 0.52, coats: &["black-tan", "red", "patched"], build: |b| { (b.fur, b.droop, b.ears, b.snout, b.bone, b.muzzle, b.head, b.curl) = (0.45, 1.0, 1.10, 1.12, 1.25, 0.98, 1.06, 0.5) } },
    Breed { name: "vizsla", of: Species::Dog, tall: 0.60, coats: &["russet"], build: |b| { (b.fur, b.droop, b.ears, b.snout, b.legs, b.bulk, b.tail, b.curl) = (0.38, 1.0, 1.0, 1.06, 1.02, 0.96, 0.7, 1.1) } },
    Breed { name: "dachshund", of: Species::Dog, tall: 0.25, coats: &["black-tan", "red"], build: |b| { (b.fur, b.legs, b.droop, b.ears, b.bone, b.muzzle, b.bulk, b.head, b.curl) = (0.42, 0.36, 1.0, 1.0, 1.35, 1.18, 0.98, 1.0, 0.6) } },
    Breed { name: "spitz", of: Species::Dog, tall: 0.40, coats: &["wolf", "white", "black"], build: |b| { (b.fur, b.brush, b.curl, b.muzzle, b.snout, b.ears, b.legs, b.lift) = (1.5, 1.5, 4.0, 0.78, 0.85, 0.72, 0.9, 0.15) } },
    Breed { name: "sennenhund", of: Species::Dog, tall: 0.66, coats: &["three"], build: |b| { (b.fur, b.brush, b.droop, b.bone, b.snout, b.bulk, b.head, b.muzzle, b.ears) = (1.0, 1.1, 1.0, 1.4, 1.25, 1.14, 1.10, 0.88, 0.82) } },
    Breed { name: "mongrel", of: Species::Dog, tall: 0.46, coats: &["red", "wolf", "patched", "brindle", "black-tan", "black", "russet"], build: |b| { (b.fur, b.brush, b.curl) = (0.35, 0.4, 1.4) } },
    // Cats.
    Breed { name: "house-cat", of: Species::Cat, tall: 0.25, coats: &["tabby", "tuxedo", "ginger", "calico", "black", "blue", "white"], build: |b| { (b.legs, b.fur, b.brush, b.head, b.muzzle, b.ears, b.curl) = (0.95, 0.72, 0.30, 1.27, 0.86, 0.90, 0.8) } },
    Breed { name: "longhair", of: Species::Cat, tall: 0.27, coats: &["tabby", "blue", "ginger", "tuxedo"], build: |b| { (b.legs, b.fur, b.brush, b.muzzle, b.head, b.ears, b.curl) = (0.92, 1.0, 0.95, 0.80, 1.26, 0.84, 0.8) } },
    Breed { name: "slim", of: Species::Cat, tall: 0.26, coats: &["pointed", "black", "tabby"], build: |b| { (b.legs, b.fur, b.bulk, b.bone, b.ears, b.head, b.muzzle, b.curl) = (1.0, 0.55, 0.88, 0.90, 1.14, 1.19, 1.05, 0.8) } },
    // Relatives of dogs in the wild.
    Breed { name: "wolf", of: Species::Dog, tall: 0.76, coats: &["wolf"], build: |b| { (b.fur, b.brush, b.bone, b.head, b.muzzle, b.snout, b.ears, b.legs, b.lift, b.bulk, b.eyes) = (1.05, 1.0, 1.28, 1.16, 1.06, 1.06, 0.80, 1.06, -0.22, 0.98, 0.76) } },
    Breed { name: "fox", of: Species::Dog, tall: 0.37, coats: &["fox"], build: |b| { (b.fur, b.brush, b.bone, b.head, b.muzzle, b.snout, b.ears, b.legs, b.tail, b.bulk, b.eyes) = (0.80, 1.7, 0.86, 1.14, 1.0, 0.74, 1.08, 0.98, 1.25, 0.88, 0.82) } },
    // Farm animals.
    Breed { name: "fleckvieh", of: Species::Cow, tall: 1.36, coats: &["fleck"], build: |b| { (b.fur, b.brush, b.udder, b.head, b.muzzle) = (0.30, 1.0, 1.0, 1.05, 0.84) } },
    Breed { name: "braunvieh", of: Species::Cow, tall: 1.32, coats: &["braun"], build: |b| { (b.fur, b.brush, b.udder, b.head, b.muzzle) = (0.34, 1.0, 1.0, 1.05, 0.84) } },
    Breed { name: "steppe-cattle", of: Species::Cow, tall: 1.40, coats: &["silver"], build: |b| { (b.fur, b.brush, b.udder, b.bulk, b.legs, b.muzzle) = (0.34, 1.0, 0.5, 0.95, 1.06, 0.92) } },
    Breed { name: "landrace", of: Species::Pig, tall: 0.80, coats: &["pink", "pink", "pied"], build: |b| { (b.fur, b.droop, b.curl) = (0.10, 0.65, 4.5) } },
    Breed { name: "mangalica", of: Species::Pig, tall: 0.78, coats: &["blond", "blond", "red-wool"], build: |b| { (b.fur, b.droop, b.curl, b.belly) = (0.95, 0.70, 2.5, 0.2) } },
    Breed { name: "boar", of: Species::Pig, tall: 0.85, coats: &["boar"], build: |b| { (b.fur, b.brush, b.legs, b.bulk, b.head, b.muzzle, b.snout, b.ears) = (0.90, 0.35, 1.18, 0.80, 1.18, 1.14, 0.90, 0.66) } },
    Breed { name: "sheep", of: Species::Sheep, tall: 0.68, coats: &["wool", "wool", "wool", "black-wool"], build: |b| { (b.fur, b.head) = (1.0, 1.10) } },
    Breed { name: "racka", of: Species::Sheep, tall: 0.70, coats: &["wool", "black-wool"], build: |b| { (b.fur, b.bulk, b.ears, b.head) = (1.1, 0.95, 0.85, 1.08) } },
    Breed { name: "goat", of: Species::Goat, tall: 0.75, coats: &["chamois", "chamois", "white"], build: |b| { (b.fur, b.brush, b.beard) = (0.62, 0.5, 1.0) } },
    // The two giants of the old forests.
    Breed { name: "bison", of: Species::Bison, tall: 1.78, coats: &["bison"], build: |b| { (b.fur, b.brush, b.beard, b.head, b.muzzle, b.snout) = (0.80, 0.45, 1.5, 1.10, 0.84, 1.06) } },
    Breed { name: "bear", of: Species::Bear, tall: 1.08, coats: &["brown-bear", "brown-bear", "dark-bear"], build: |b| { (b.fur, b.brush, b.bone, b.legs, b.belly, b.snout, b.muzzle, b.head) = (0.85, 0.25, 1.14, 0.94, 0.30, 1.16, 0.93, 1.06) } },
    Breed { name: "hare", of: Species::Hare, tall: 0.25, coats: &["hare"], build: |b| { (b.fur, b.brush, b.head) = (0.62, 0.40, 1.62) } },
    // Wild animals with hoofs.
    Breed { name: "stag", of: Species::Deer, tall: 1.25, coats: &["red-deer"], build: |b| { (b.fur, b.neck, b.bulk, b.bone, b.brush, b.head) = (0.62, 1.14, 1.06, 1.12, 0.3, 1.12) } },
    Breed { name: "hind", of: Species::Deer, tall: 1.10, coats: &["red-deer"], build: |b| { (b.fur, b.brush, b.head) = (0.45, 0.3, 1.06) } },
    Breed { name: "roebuck", of: Species::Deer, tall: 0.72, coats: &["roe"], build: |b| { (b.fur, b.brush, b.muzzle, b.head, b.eyes, b.tail) = (0.50, 0.2, 0.86, 1.06, 1.12, 0.4) } },
    Breed { name: "roe", of: Species::Deer, tall: 0.70, coats: &["roe"], build: |b| { (b.fur, b.brush, b.muzzle, b.head, b.eyes, b.tail, b.neck) = (0.48, 0.2, 0.86, 1.05, 1.14, 0.4, 0.95) } },
];

const COATS: [&str; 22] = ["bay", "dark-bay", "chestnut", "black", "haflinger", "dapple", "grey", "dun", "pinto", "saddle", "wolf", "black-tan", "red", "russet", "patched", "white", "three", "brindle", "tabby", "tuxedo", "ginger", "calico"];
const MORE: [&str; 20] = ["blue", "pointed", "fox", "fleck", "braun", "silver", "pink", "pied", "blond", "red-wool", "boar", "wool", "black-wool", "chamois", "red-deer", "roe", "bison", "brown-bear", "dark-bear", "hare"];

fn coat(name: &str, of: Species, rng: &mut Rng) -> Coat {
    let horse = of == Species::Horse;
    let of3 = |b: &str, d: &str, l: &str| (rgb(b), rgb(d), rgb(l));
    use Marks::*;
    let (marks, (base, dark, light)) = match name {
        "bay" => (Points, of3("#6b4128", "#1d1613", "#96683f")),
        "dark-bay" => (Points, of3("#432a1c", "#15110f", "#6d4a31")),
        "chestnut" => (Plain, of3("#744a30", "#50301f", "#94704f")),
        "haflinger" => (Plain, of3("#946136", "#6f4526", "#bd9869")),
        "dapple" => (Dapples, of3("#666360", "#2b2a2a", "#aea89b")),
        "grey" => (Plain, of3("#9d9687", "#625d55", "#aba494")),
        "dun" => (Points, of3("#a5895c", "#2c231b", "#c6b083")),
        "pinto" => (Pinto, of3("#6e3d20", "#2a1a12", "#8d5a36")),
        "saddle" => (Saddle, of3("#a87340", "#1f1a17", "#c9a273")),
        "wolf" => (Wolf, of3("#857a68", "#2e2a26", "#cfc4ad")),
        "black-tan" => (Three, of3("#855532", "#1d1917", "#b97e45")),
        "three" => (Three, of3("#8f4a22", "#1a1716", "#b97e45")),
        "red" => (Plain, of3("#9a5b2c", "#5b341c", "#c6955f")),
        "russet" => (Plain, of3("#8a4a24", "#5b2f1a", "#a4683c")),
        "patched" => (Calico, of3("#6f4326", "#6f4326", "#ddd6c8")),
        "white" => (Plain, of3("#c2b8a2", "#978d7b", "#cbc1ac")),
        "brindle" => (Stripes, of3("#7d5a38", "#2a211b", "#a88a62")),
        "tabby" => (Stripes, of3("#75664f", "#231d18", "#b5a488")),
        "ginger" => (Stripes, of3("#c0803f", "#8f4c1e", "#e2c497")),
        "calico" => (Calico, of3("#b56a2e", "#231e1c", "#e2dccf")),
        "blue" => (Plain, of3("#6e727a", "#484b52", "#8b8f96")),
        "fox" => (Fox, of3("#a8602c", "#241b17", "#d3c6ae")),
        "fleck" => (Fields, of3("#7a4a2e", "#54331f", "#8c6246")),
        "braun" => (Plain, of3("#6a5745", "#3e332a", "#93826a")),
        "silver" => (Plain, of3("#aaa596", "#6b675d", "#b9b3a2")),
        "pink" => (Plain, of3("#c49c86", "#9c7663", "#cfab96")),
        "pied" => (Calico, of3("#35302d", "#35302d", "#c49c86")),
        "blond" => (Plain, of3("#b5a07a", "#83704f", "#c3b08c")),
        "red-wool" => (Plain, of3("#80502f", "#573420", "#9a6a45")),
        "boar" => (Boar, of3("#5a4a39", "#221c18", "#9d8b70")),
        "wool" => (Plain, of3("#c3b89e", "#93886f", "#c9bfa6")),
        "black-wool" => (Plain, of3("#3f342b", "#241e1a", "#54463a")),
        "chamois" => (Chamois, of3("#836045", "#231c18", "#a98358")),
        "red-deer" => (Deer, of3("#765138", "#473225", "#b5a485")),
        "roe" => (Deer, of3("#80593b", "#4f3e30", "#bcac8e")),
        "bison" => (Bison, of3("#5e4732", "#2a1f18", "#7c6144")),
        "brown-bear" => (Bear, of3("#6a4a31", "#35261c", "#a08058")),
        "dark-bear" => (Bear, of3("#47342a", "#241b16", "#7d6149")),
        "hare" => (Hare, of3("#735a41", "#2b231d", "#a8977c")),
        "pointed" => (Points, of3("#cdbb9f", "#3e2f27", "#ddd0ba")),
        _ => (Plain, of3("#231f1d", "#141110", "#37302b")),
    };
    let mane = match name { "haflinger" => rgb("#978769"), "chestnut" => if rng.chance(0.3) { rgb("#8a7758") } else { rgb("#5f3a24") }, "grey" => rgb("#8b8576"), "dapple" => rgb("#8d8a86"), "pinto" => rgb("#a89e8a"), _ => rgb("#1b1614") };
    let mane = match of { Species::Horse | Species::Dog | Species::Cat | Species::Bear | Species::Hare => mane, Species::Bison => rgb("#665c50"), Species::Cow => rgb("#b3a588"), Species::Goat => rgb("#6b5f50"), Species::Sheep => rgb("#8f8064"), Species::Deer => rgb("#86694a"), Species::Pig => rgb("#d8ccb0") };
    let iris = match of {
        Species::Horse => rgb("#3a2314"),
        Species::Dog if matches!(name, "wolf" | "fox") => rgb("#8f6a2c"),
        Species::Hare => rgb("#8a6030"),
        Species::Goat | Species::Sheep => rgb("#94793f"),
        Species::Cow | Species::Pig | Species::Deer | Species::Bison | Species::Bear => rgb("#33200f"),
        Species::Dog => rgb(["#3f2512", "#4d2f17", "#5c3b1c"][rng.below(3)]),
        Species::Cat => if name == "pointed" { rgb("#5d86ad") } else { rgb(["#8a8a48", "#9c7f3a", "#71824f", "#93692f"][rng.below(4)]) },
    };
    let pink = matches!(name, "ginger" | "white" | "calico") || (name == "tuxedo" && rng.chance(0.5)) || (name == "tabby" && of == Species::Cat);
    let nose = if horse { rgb("#2f2723") } else if of == Species::Pig && name != "boar" { if matches!(name, "blond" | "red-wool") { rgb("#4a3c36") } else { rgb("#b07f6e") } } else if name == "fleck" { rgb("#a87f6c") } else if of.hoofed() { if name == "wool" { rgb("#5a4a44") } else { rgb("#2a2421") } } else if pink { rgb("#96605a") } else if name == "blue" { rgb("#4a4446") } else if matches!(name, "russet" | "red") { rgb("#6a3b2c") } else { rgb("#1f1b1a") };
    let mut c = Coat { base, dark, light, marks, mane, white: 0.0, blaze: 0.0, socks: [0.0; 4], nose, iris, hoof: rgb("#3b332b"), shag: 0.0, wool: if matches!(name, "wool" | "black-wool" | "blond" | "red-wool") { 1.0 } else { 0.0 } };
    if horse {
        if name != "grey" && name != "dun" {
            if rng.chance(0.65) { c.blaze = rng.range(0.25, 1.0) }
            for s in &mut c.socks { if rng.chance(0.4) { *s = rng.range(0.10, 0.27) } }
        }
        if name == "pinto" { c.socks = [0.35; 4] }
    } else if of.hoofed() || matches!(name, "wolf" | "fox") || matches!(of, Species::Bear | Species::Hare) {
    } else {
        c.white = match name { "tuxedo" => rng.range(0.4, 0.8), "three" => 0.62, "tabby" | "ginger" | "blue" => if rng.chance(0.45) { rng.range(0.25, 0.6) } else { 0.0 }, "black" | "red" | "brindle" => if rng.chance(0.5) { rng.range(0.15, 0.45) } else { 0.0 }, _ => 0.0 };
        if name == "three" { c.blaze = 0.55 }
        if name == "tuxedo" && rng.chance(0.4) { c.blaze = rng.range(0.4, 0.8) }
    }
    c
}

pub struct Kind { pub horns: Horns, pub horn: f32, pub of: Species, pub build: Build, pub coat: Coat, pub tall: f32 }

pub fn choose(k: &Animal, rng: &mut Rng) -> Result<Kind, Bad> {
    let all = |of: Option<Species>| BREEDS.iter().filter(|b| of.is_none_or(|o| b.of == o)).map(|b| b.name).collect::<Vec<_>>().join(", ");
    let breed = match &k.breed {
        Some(name) => {
            let b = BREEDS.iter().find(|b| b.name == name).ok_or_else(|| ("breed", format!("unknown breed `{name}`; known: {}", all(k.species))))?;
            if k.species.is_some_and(|s| s != b.of) { return Err(("breed", format!("`{name}` is another species; known: {}", all(k.species)))) }
            b
        }
        None => {
            let of = k.species.ok_or(("kind", "an animal needs `species` or `breed`".to_string()))?;
            let mine: Vec<&Breed> = BREEDS.iter().filter(|b| b.of == of).collect();
            mine[rng.below(mine.len())]
        }
    };
    let name = match &k.coat {
        Some(c) => COATS.iter().chain(&MORE).find(|n| *n == c).ok_or_else(|| ("coat", format!("unknown coat `{c}`; known: {}, {}", COATS.join(", "), MORE.join(", "))))?,
        None => breed.coats[rng.below(breed.coats.len())],
    };
    let mut b = Build::default();
    (breed.build)(&mut b);
    // No two alike; mongrels least of all.
    let much = if breed.name == "mongrel" { 2.6 } else { 1.0 };
    for (v, s) in [(&mut b.legs, 0.025), (&mut b.bone, 0.05), (&mut b.bulk, 0.05), (&mut b.neck, 0.06), (&mut b.head, 0.035), (&mut b.muzzle, 0.05), (&mut b.snout, 0.055), (&mut b.eyes, 0.05), (&mut b.ears, 0.08), (&mut b.tail, 0.06), (&mut b.brush, 0.1), (&mut b.curl, 0.25)] { *v *= 1.0 + rng.about(s * much) }
    b.belly += rng.range(0.0, 0.18);
    if breed.name == "mongrel" { b.droop = if rng.chance(0.55) { rng.range(0.6, 1.0) } else { 0.0 }; b.fur = rng.range(0.4, 1.0) }
    let mut tall = breed.tall * (1.0 + rng.about(0.03));
    match k.age {
        Age::Young => {
            let (legs, head, muzzle, bulk, size) = match breed.of { Species::Cow | Species::Bison => (1.16, 1.10, 0.82, 0.78, 0.60), Species::Bear => (0.90, 1.26, 0.82, 1.02, 0.44), Species::Hare => (0.92, 1.18, 0.84, 1.0, 0.50), Species::Pig => (0.95, 1.16, 0.80, 0.86, 0.36), Species::Sheep | Species::Goat => (1.20, 1.14, 0.80, 0.72, 0.52), Species::Deer => (1.15, 1.14, 0.80, 0.78, 0.55), Species::Horse => (1.22, 1.06, 0.80, 0.80, 0.66), Species::Dog => (0.84, 1.28, 0.80, 1.14, 0.46), Species::Cat => (0.84, 1.42, 0.84, 1.08, 0.50) };
            b.legs *= legs; b.head *= head; b.muzzle *= muzzle; b.bulk *= bulk; tall *= size;
            b.eyes *= if breed.of == Species::Cat { 1.10 } else { 1.22 }; b.snout *= 0.92; b.udder = 0.0; b.beard = 0.0; b.neck *= 0.9; b.tail *= 0.72; b.feather = 0.0;
            b.bone *= if breed.of.hoofed() { 1.02 } else { 1.18 };
            b.ears *= if breed.of == Species::Cat { 0.92 } else { 0.86 };
            b.belly = if breed.of.hoofed() { 0.0 } else { 0.55 };
            b.fur = if breed.of == Species::Horse { b.fur * 0.5 } else if breed.of.hoofed() { b.fur * 0.8 } else { b.fur * 0.3 + 0.62 };
            // Puppies are round: hardly a neck, a short face, but no fat cheeks.
            if breed.of == Species::Dog { b.neck *= 1.22; b.lift -= 0.22; b.eyes *= 0.80; b.cheeks = 0.45 }
            b.brush *= 0.4;
        }
        Age::Old => { b.belly += 0.35; b.gaunt += 0.35; b.lift -= 0.12; b.bulk *= 0.96 }
        Age::Adult => {}
    }
    if k.dead { b.gaunt = (b.gaunt + if k.age == Age::Young { 0.45 } else { 1.0 }).min(1.1); b.belly *= 0.3; b.lift -= if breed.of == Species::Horse { 0.35 } else { 0.22 }; b.fur *= if matches!(breed.of, Species::Bear | Species::Bison) { 0.80 } else { 0.45 }; b.brush *= 0.4 }
    b.bulk *= k.girth.unwrap_or(1.0);
    let mut c = coat(name, breed.of, rng);
    c.shag = (b.fur * 0.8).min(1.0);
    if let Some(w) = k.white { c.white = w }
    let horns = match breed.name { _ if k.age == Age::Young => Horns::None, "fleckvieh" | "braunvieh" => Horns::Cow, "steppe-cattle" => Horns::Steppe, "racka" => Horns::Screw, "goat" => Horns::Goat, "stag" => Horns::Stag, "roebuck" => Horns::Roebuck, "boar" => Horns::Tusks, "bison" => Horns::Bison, _ => Horns::None };
    Ok(Kind { horns, horn: 1.0 + rng.about(0.12), of: breed.of, build: b, coat: c, tall: k.height.unwrap_or(tall) })
}
