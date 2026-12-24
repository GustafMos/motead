use mote_collapse::{opposite, Ask, At, Placed, Set, STEPS};

const PIPES: &str = r#"{"border": "shut", "tiles": {
  "none": {"sides": ["shut","shut","shut","shut"], "weight": 2},
  "end": {"sides": ["pipe","shut","shut","shut"], "weight": 0.2},
  "line": {"sides": ["pipe","shut","pipe","shut"], "tags": ["long"]},
  "bend": {"sides": ["pipe","pipe","shut","shut"], "tags": ["long"]},
  "tee": {"sides": ["pipe","pipe","pipe","shut"]}
}}"#;

fn square(n: i32) -> Vec<At> {
    (0..n * n).map(|i| [i % n, 0, i / n]).collect()
}
fn socket(set: &Set, p: &Placed, side: usize) -> String {
    let t = &set.tiles.iter().find(|t| t.0 == p.tile).unwrap().1;
    t.sides[(side + p.turn as usize) % 4].clone()
}
fn assert_fits(set: &Set, all: &[Placed], border: &str) {
    for p in all {
        for (side, s) in STEPS.iter().enumerate().take(4) {
            let to = [p.at[0] + s[0], p.at[1], p.at[2] + s[2]];
            let other = all.iter().find(|o| o.at == to).map_or(border.to_string(), |o| socket(set, o, opposite(side)));
            assert_eq!(socket(set, p, side), other, "{p:?} side {side}");
        }
    }
}

#[test]
fn everything_fits_and_the_seed_decides() {
    let set = Set::parse(PIPES).unwrap();
    let ask = |seed| Ask { cells: square(24), seed, ..Ask::default() };
    let a = set.solve(&ask(1)).unwrap();
    assert_eq!(a.len(), 24 * 24);
    assert_fits(&set, &a, "shut");
    assert_eq!(a, set.solve(&ask(1)).unwrap());
    assert_ne!(a, set.solve(&ask(2)).unwrap());
}

#[test]
fn numbers_are_kept() {
    let set = Set::parse(PIPES).unwrap();
    for seed in 0..30 {
        let ask = Ask { cells: square(6), counts: vec![("end".into(), 2, 2), ("tee".into(), 0, 0), ("long".into(), 8, 14)], seed, ..Ask::default() };
        let a = set.solve(&ask).unwrap();
        let count = |names: &[&str]| a.iter().filter(|p| names.contains(&p.tile.as_str())).count();
        assert_eq!((count(&["end"]), count(&["tee"])), (2, 0), "seed {seed}");
        assert!((8..=14).contains(&count(&["line", "bend"])), "seed {seed}");
        assert_fits(&set, &a, "shut");
    }
}

#[test]
fn given_tiles_stay_and_reach_in_from_outside() {
    let set = Set::parse(PIPES).unwrap();
    // A pipe ends at the left edge from outside; one inside is fixed.
    let given = vec![Placed { at: [-1, 0, 2], tile: "line".into(), turn: 1 }, Placed { at: [3, 0, 3], tile: "tee".into(), turn: 2 }];
    let a = set.solve(&Ask { cells: square(5), given: given.clone(), seed: 4, ..Ask::default() }).unwrap();
    assert!(a.contains(&given[1]));
    let first = a.iter().find(|p| p.at == [0, 0, 2]).unwrap();
    assert_eq!(socket(&set, first, 3), "pipe");
}

#[test]
fn turns_go_from_front_to_left() {
    let set = Set::parse(PIPES).unwrap();
    // An end that opens towards -x is turned once, as rotation_degrees y = 90 does.
    let given = vec![Placed { at: [-1, 0, 0], tile: "line".into(), turn: 1 }];
    let found = set.options([0, 0, 0], &Ask { given, limits: vec![([0, 0, 0], vec!["end".into()])], ..Ask::default() }).unwrap();
    assert_eq!(found.iter().map(|c| c.turn).collect::<Vec<_>>(), [1]);
}

#[test]
fn options_know_what_comes_after() {
    let set = Set::parse(PIPES).unwrap();
    let given = vec![Placed { at: [0, 0, -1], tile: "end".into(), turn: 2 }];
    let names = |cells: Vec<At>, limits| {
        let mut n: Vec<_> = set.options([0, 0, 0], &Ask { cells, given: given.clone(), limits, ..Ask::default() }).unwrap().into_iter().map(|c| c.tile).collect();
        n.sort();
        n.dedup();
        n
    };
    // Alone in its cell the pipe has to end. With one cell more it may go on.
    assert_eq!(names(vec![], vec![]), ["end"]);
    assert_eq!(names(vec![[0, 0, 0], [0, 0, 1]], vec![]), ["end", "line"]);
    assert_eq!(names(vec![[0, 0, 0], [0, 0, 1]], vec![([0, 0, 1], vec!["!end".into()])]), ["end"]);
}

#[test]
fn stairs_keep_their_turn_and_arrows_their_way() {
    let set = Set::parse(r#"{"tiles": {
      "low": {"sides": ["a>","","a<",""], "up": "stair^", "down": "x"},
      "high": {"sides": ["","","",""], "up": "y", "down": "stair^"}}}"#).unwrap();
    for turn in 0..4 {
        let given = vec![Placed { at: [0, 0, 0], tile: "low".into(), turn }];
        let ask = Ask { given, ..Ask::default() };
        assert_eq!(set.options([0, 1, 0], &ask).unwrap().iter().map(|c| c.turn).collect::<Vec<_>>(), [turn]);
        let ahead = [STEPS[((4 - turn) % 4) as usize][0], 0, STEPS[((4 - turn) % 4) as usize][2]];
        assert_eq!(set.options(ahead, &ask).unwrap().iter().map(|c| c.turn).collect::<Vec<_>>(), [turn]);
    }
}

#[test]
fn says_where_it_is_stuck_and_what_is_wrong() {
    let set = Set::parse(PIPES).unwrap();
    let given = vec![Placed { at: [0, 0, -1], tile: "line".into(), turn: 0 }];
    let stuck = set.solve(&Ask { cells: vec![[0, 0, 0]], given, limits: vec![([0, 0, 0], vec!["none".into()])], ..Ask::default() }).unwrap_err();
    assert_eq!(stuck.at, [0, 0, 0]);
    assert!(set.solve(&Ask { cells: square(2), limits: vec![([0, 0, 0], vec!["pipe".into()])], ..Ask::default() }).unwrap_err().why.contains("tiles: bend, end"));
    assert!(Set::parse(r#"{"border": "sea", "tiles": {"a": {"sides": ["","","",""]}}}"#).err().unwrap().contains("sea"));
}

#[test]
fn a_town_of_ten_thousand_cells_is_quick() {
    let set = Set::parse(PIPES).unwrap();
    let begin = std::time::Instant::now();
    let a = set.solve(&Ask { cells: square(100), seed: 9, ..Ask::default() }).unwrap();
    assert_fits(&set, &a, "shut");
    assert!(begin.elapsed().as_secs() < 20, "{:?}", begin.elapsed());
}

/// The sides that carry a road, by cell.
fn roads(set: &Set, placed: &[Placed]) -> std::collections::BTreeMap<At, Vec<usize>> {
    let of = |p: &Placed| (0..4).filter(|s| set.tiles.iter().find(|t| t.0 == p.tile).unwrap().1.sides[(s + p.turn as usize) % 4] == "r").collect::<Vec<_>>();
    placed.iter().map(|p| (p.at, of(p))).filter(|r| !r.1.is_empty()).collect()
}

#[test]
fn a_net_hangs_together_and_leaves_room() {
    let text = r#"{"fits": [["g", "h"]], "net": {"side": "r", "apart": 2}, "tiles": {"g": {"sides": ["g","g","g","g"]}, "s": {"sides": ["r","h","r","h"]}, "b": {"sides": ["r","r","h","h"]},
        "f": {"sides": ["r","r","r","h"]}, "x": {"sides": ["r","r","r","r"]}, "e": {"sides": ["r","h","h","h"]}}}"#;
    let set = Set::parse(text).unwrap();
    let step = |a: At, s: usize| -> At { std::array::from_fn(|i| a[i] + mote_collapse::STEPS[s][i]) };
    let whole = |found: &[Placed], all: usize| {
        let roads = roads(&set, found);
        let first = *roads.keys().next().unwrap();
        let (mut seen, mut left) = (std::collections::BTreeSet::from([first]), vec![first]);
        while let Some(at) = left.pop() {
            for n in roads[&at].iter().map(|s| step(at, *s)).filter(|n| roads.contains_key(n)) {
                if seen.insert(n) {
                    left.push(n);
                }
            }
        }
        assert_eq!(seen.len(), roads.len(), "one net");
        assert!(roads.len() * 2 < all, "{} of {all}", roads.len());
        let far = |p: &Placed| roads.keys().map(|r| (r[0] - p.at[0]).abs() + (r[2] - p.at[2]).abs()).min().unwrap();
        assert!(found.iter().all(|p| far(p) <= 2));
        roads
    };
    for seed in 0..40 {
        let area: Vec<At> = (0..81).map(|i| [i % 9, 0, i / 9]).collect();
        let found = set.solve(&Ask { cells: area.clone(), seed, ..Ask::default() }).unwrap();
        let first = whole(&found, 81);
        // Most of it ends outside the area and not in the middle of it.
        assert!(first.iter().filter(|r| r.1.len() == 1).count() <= 2);
        // What is added later joins it.
        let more: Vec<At> = (0..45).map(|i| [9 + i % 5, 0, i / 5]).collect();
        let mut both = set.solve(&Ask { cells: more, given: found.clone(), seed, ..Ask::default() }).unwrap();
        both.extend(found);
        if first.iter().any(|r| r.0[0] == 8 && r.1.contains(&1)) {
            whole(&both, 126);
        }
    }
}
