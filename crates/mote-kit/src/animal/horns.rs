//! Horns, antlers and tusks: bent rods with few sides, on the head.

use super::breeds::Horns;
use super::shape::Head;
use crate::maths::*;

/// Middle line and thickness, for the left side.
pub struct Rod { pub line: Vec<(Vec3, f32)> }

/// Along, lift, sideways from the poll, then the radius.
fn rod(head: &Head, long: f32, rows: &[[f32; 4]]) -> Rod {
    // All rods of one side grow from the same place.
    let base = [0.040, 0.040, 0.026];
    let get = |i: isize| { let r = rows[i.clamp(0, rows.len() as isize - 1) as usize]; [0, 1, 2, 3].map(|k| if k < 3 { base[k] + (r[k] - base[k]) * long } else { r[k] * long.min(1.0).sqrt() }) };
    let mut line = vec![];
    for i in 0..rows.len() as isize - 1 {
        for k in 0..3 {
            let t = k as f32 / 3.0;
            let v: Vec<f32> = (0..4).map(|c| { let [a, b, d, e] = [-1, 0, 1, 2].map(|o| get(i + o)[c]); 0.5 * (2.0 * b + (d - a) * t + (2.0 * a - 5.0 * b + 4.0 * d - e) * t * t + (3.0 * b - a - 3.0 * d + e) * t * t * t) }).collect();
            line.push((head.place(v[0], v[1], v[2]), v[3] * head.size));
        }
    }
    let e = get(rows.len() as isize - 1);
    line.push((head.place(e[0], e[1], e[2]), e[3] * head.size));
    Rod { line }
}

pub fn horns(head: &Head, kind: Horns, long: f32) -> Vec<Rod> {
    let one = |rows: &[[f32; 4]]| rod(head, long, rows);
    match kind {
        Horns::None => vec![],
        // Out, then forward and up.
        Horns::Cow => vec![one(&[[0.030, 0.035, 0.055, 0.026], [0.030, 0.050, 0.120, 0.023], [0.060, 0.080, 0.175, 0.017], [0.090, 0.130, 0.195, 0.010], [0.100, 0.175, 0.185, 0.003]])],
        // Hungarian grey cattle: far out and high up.
        Horns::Steppe => vec![one(&[[0.025, 0.035, 0.050, 0.029], [0.010, 0.080, 0.150, 0.026], [0.010, 0.180, 0.250, 0.021], [-0.010, 0.310, 0.300, 0.014], [-0.050, 0.430, 0.330, 0.004]])],
        // Up and back in a bow.
        Horns::Goat => vec![one(&[[0.055, 0.040, 0.020, 0.021], [0.030, 0.120, 0.030, 0.019], [-0.030, 0.200, 0.048, 0.015], [-0.110, 0.240, 0.075, 0.010], [-0.180, 0.225, 0.100, 0.003]])],
        // Racka sheep: straight screws.
        Horns::Screw => {
            let rows: Vec<[f32; 4]> = (0..=18).map(|i| {
                let t = i as f32 / 18.0;
                let (a, r) = (TAU * 3.0 * t, 0.020 * (1.0 - t) * step(0.0, 0.08, t));
                [0.045 - 0.10 * t + r * cos(a), 0.045 + 0.32 * t, 0.034 + 0.20 * t + r * sin(a), 0.017 * (1.0 - t) + 0.003]
            }).collect();
            vec![one(&rows)]
        }
        Horns::Stag => vec![
            one(&[[0.040, 0.040, 0.026, 0.017], [-0.010, 0.160, 0.085, 0.017], [-0.090, 0.310, 0.170, 0.015], [-0.100, 0.480, 0.225, 0.014], [-0.040, 0.640, 0.215, 0.003]]),
            one(&[[0.030, 0.065, 0.036, 0.011], [0.110, 0.095, 0.070, 0.011], [0.190, 0.170, 0.085, 0.003]]),
            one(&[[-0.090, 0.310, 0.170, 0.012], [0.000, 0.340, 0.205, 0.010], [0.060, 0.430, 0.220, 0.003]]),
            one(&[[-0.100, 0.480, 0.225, 0.012], [-0.150, 0.560, 0.265, 0.010], [-0.160, 0.660, 0.275, 0.003]]),
        ],
        Horns::Roebuck => vec![
            one(&[[0.040, 0.040, 0.022, 0.014], [0.030, 0.110, 0.032, 0.012], [0.010, 0.180, 0.048, 0.009], [0.015, 0.250, 0.050, 0.003]]),
            one(&[[0.012, 0.165, 0.045, 0.008], [0.050, 0.200, 0.050, 0.006], [0.070, 0.235, 0.050, 0.002]]),
        ],
        // Short and thick: out, up, and in again at the tips.
        Horns::Bison => vec![one(&[[0.030, 0.025, 0.090, 0.036], [0.030, 0.040, 0.160, 0.032], [-0.010, 0.085, 0.210, 0.025], [-0.080, 0.115, 0.215, 0.014], [-0.135, 0.120, 0.190, 0.003]])],
        Horns::Tusks => vec![one(&[[0.310, -0.105, 0.034, 0.010], [0.318, -0.095, 0.060, 0.009], [0.310, -0.060, 0.074, 0.007], [0.290, -0.030, 0.074, 0.002]])],
    }
}

/// Five claws at the end of a paw, bent down to the ground.
pub fn claws(tip: Vec3, long: f32) -> Vec<Rod> {
    (0..5).map(|i| {
        let a = (i as f32 - 2.0) * 0.5;
        let at = tip + vec3(a * 0.044, 0.004, -0.012 - 0.016 * a * a);
        let way = vec3(a * 0.12, 0.0, 1.0);
        Rod { line: [(0.0, 0.004, 0.0075), (0.020, 0.006, 0.0068), (0.040, -0.004, 0.0048), (0.056, -0.022, 0.0012)].iter().map(|&(z, h, r)| (at + way * z * long + Vec3::Y * h, r)).collect() }
    }).collect()
}
