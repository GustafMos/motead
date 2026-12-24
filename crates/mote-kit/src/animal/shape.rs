//! The bodies of the species: own measurements, taken from no other model.
//!
//! Looks along +z, stands on y = 0, height at the withers about 1. A new species is a new [`Plan`].

use super::{form::*, plans};
use crate::maths::*;

/// What makes one animal different from another of its species. 1 = usual, 0 = none.
#[derive(Clone, Copy)]
pub struct Build {
    pub legs: f32,
    /// Thickness of the legs.
    pub bone: f32,
    pub bulk: f32,
    pub belly: f32,
    pub neck: f32,
    /// Turns the neck up, radians.
    pub lift: f32,
    pub head: f32,
    pub muzzle: f32,
    pub snout: f32,
    pub eyes: f32,
    pub ears: f32,
    /// 0 = upright, 1 = hanging.
    pub droop: f32,
    pub tail: f32,
    /// Hair around the tail.
    pub brush: f32,
    /// Turns the tail up, radians for its whole length.
    pub curl: f32,
    /// Long hair on neck, chest and thighs.
    pub fur: f32,
    /// Hair above the hoofs.
    pub feather: f32,
    /// Starved.
    pub gaunt: f32,
    pub udder: f32,
    pub beard: f32,
    /// How far the fur stands out at the cheeks of a dog.
    pub cheeks: f32,
}

impl Default for Build {
    fn default() -> Build { Build { legs: 1.0, bone: 1.0, bulk: 1.0, belly: 0.0, neck: 1.0, lift: 0.0, head: 1.0, muzzle: 1.0, snout: 1.0, eyes: 1.0, ears: 1.0, droop: 0.0, tail: 1.0, brush: 0.0, curl: 0.0, fur: 0.0, feather: 0.0, gaunt: 0.0, udder: 0.0, beard: 0.0, cheeks: 1.0 } }
}

#[derive(Clone, Copy, PartialEq, Debug)]
#[derive(serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Species { Horse, Dog, Cat, Cow, Pig, Sheep, Goat, Deer, Bison, Bear, Hare }

impl Species {
    #[cfg(test)]
    pub const ALL: [Species; 11] = [Species::Horse, Species::Dog, Species::Cat, Species::Cow, Species::Pig, Species::Sheep, Species::Goat, Species::Deer, Species::Bison, Species::Bear, Species::Hare];
    /// Walks on hoofs: the legs of a horse and its ways of moving.
    pub fn hoofed(self) -> bool { !matches!(self, Species::Dog | Species::Cat | Species::Bear | Species::Hare) }
    fn plan(self) -> &'static Plan {
        match self { Species::Horse => &HORSE, Species::Dog => &DOG, Species::Cat => &CAT, Species::Cow => &plans::COW, Species::Pig => &plans::PIG, Species::Sheep => &plans::SHEEP, Species::Goat => &plans::GOAT, Species::Deer => &plans::DEER, Species::Bison => &plans::BISON, Species::Bear => &plans::BEAR, Species::Hare => &plans::HARE }
    }
    /// How far along the head the bare nose begins.
    pub fn bare(self) -> f32 { self.plan().bare }
}

/// Measurements of a species.
pub struct Plan {
    /// z, top, bottom, half width, egg.
    pub trunk: &'static [[f32; 5]],
    /// z, y, up, down, wide.
    pub neck: &'static [[f32; 5]],
    /// Where the head is set on, and how far it looks down (radians).
    pub poll: (f32, f32, f32),
    /// Along, lift, x, up, down, wide; seen from the poll.
    pub skull: &'static [&'static [[f32; 6]]],
    pub jaw: &'static [[f32; 6]],
    pub hinge: (f32, f32),
    /// Where the muzzle begins: longer and shorter from here on.
    pub stop: f32,
    /// z, y, x, front, back, wide: shoulder and front leg, then haunch and hind leg.
    pub fore: &'static [&'static [[f32; 6]]],
    pub hind: &'static [&'static [[f32; 6]]],
    /// z, y of shoulder blade, shoulder, elbow, wrist, knuckle, toe; hip, knee, hock, knuckle, toe.
    /// Muscles and bones that show under the skin.
    pub relief: &'static [(Part, &'static [[f32; 6]])],
    pub fore_bones: [(f32, f32); 6],
    pub hind_bones: [(f32, f32); 5],
    pub fore_x: f32,
    pub hind_x: f32,
    /// Legs get longer below this height.
    pub elbow: f32,
    /// z, y, then the length and radius at the root.
    pub tail: (f32, f32, f32, f32),
    /// Along, lift, x, radius, outwards, down.
    pub eye: [f32; 6],
    /// Along, lift, x, length, half width, outwards, forwards.
    pub ear: [f32; 7],
    /// Along, lift, x, size.
    pub nostril: Option<[f32; 4]>,
    /// A nose that is a form of its own: along, lift, radius.
    pub ball: Option<(f32, f32, f32)>,
    /// Bare skin begins here, seen from the poll.
    pub bare: f32,
    /// Size of the hoofs, 0 for paws.
    pub hoof: f32,
}

const HORSE: Plan = Plan {
    // Measured on photographs of standing horses: the trunk hangs between high withers and a round croup, its lowest
    // point behind the elbows; the neck is a deep wedge out of the shoulders, the head a little over a third of the height.
    trunk: &[
        [-0.505, 0.84, 0.745, 0.05, 0.0], [-0.455, 0.915, 0.66, 0.122, 0.0], [-0.35, 0.952, 0.615, 0.166, 0.0], [-0.22, 0.962, 0.605, 0.168, -0.1], [-0.10, 0.946, 0.565, 0.170, -0.2],
        [0.05, 0.934, 0.530, 0.186, -0.22], [0.19, 0.955, 0.530, 0.166, -0.32], [0.30, 1.0, 0.540, 0.118, -0.4], [0.39, 0.935, 0.575, 0.104, -0.2], [0.46, 0.83, 0.625, 0.075, 0.0],
    ],
    neck: &[[0.235, 0.745, 0.150, 0.170, 0.090], [0.33, 0.80, 0.205, 0.210, 0.098], [0.45, 0.89, 0.176, 0.195, 0.080], [0.553, 0.98, 0.138, 0.150, 0.066], [0.640, 1.070, 0.094, 0.088, 0.056], [0.686, 1.122, 0.066, 0.058, 0.050]],
    poll: (0.705, 1.175, 0.90),
    skull: &[
        &[[-0.02, -0.008, 0.0, 0.032, 0.055, 0.044], [0.03, 0.004, 0.0, 0.050, 0.072, 0.060], [0.095, 0.004, 0.0, 0.055, 0.076, 0.069], [0.16, -0.006, 0.0, 0.050, 0.066, 0.058], [0.22, -0.017, 0.0, 0.044, 0.050, 0.047], [0.268, -0.024, 0.0, 0.041, 0.042, 0.042], [0.310, -0.031, 0.0, 0.040, 0.044, 0.046], [0.342, -0.037, 0.0, 0.036, 0.038, 0.042]],
        // The round cheek, deepest below and a little before the eye, and the jaw that runs from it to the mouth.
        &[[0.055, -0.045, 0.032, 0.040, 0.045, 0.026], [0.110, -0.070, 0.038, 0.058, 0.073, 0.036], [0.162, -0.076, 0.038, 0.056, 0.075, 0.036], [0.215, -0.066, 0.030, 0.036, 0.048, 0.026]],
        &[[0.19, -0.068, 0.010, 0.030, 0.034, 0.026], [0.24, -0.060, 0.008, 0.027, 0.022, 0.024], [0.275, -0.058, 0.006, 0.023, 0.020, 0.025]],
        // The bone above the eye, and the edge of the cheek.
        &[[0.090, 0.036, 0.048, 0.014, 0.014, 0.014], [0.126, 0.036, 0.056, 0.015, 0.015, 0.015], [0.160, 0.022, 0.048, 0.011, 0.011, 0.011]],
        &[[0.148, -0.010, 0.052, 0.014, 0.014, 0.013], [0.200, -0.017, 0.043, 0.012, 0.012, 0.011], [0.240, -0.022, 0.035, 0.008, 0.008, 0.008]],
        // The edge of the nostril, and the upper lip.
        &[[0.300, -0.022, 0.026, 0.014, 0.014, 0.012], [0.328, -0.030, 0.026, 0.014, 0.014, 0.012]],
        &[[0.300, -0.052, 0.0, 0.020, 0.016, 0.035], [0.336, -0.054, 0.0, 0.019, 0.015, 0.032]],
    ],
    jaw: &[[0.228, -0.068, 0.0, 0.019, 0.020, 0.026], [0.268, -0.077, 0.0, 0.018, 0.020, 0.029], [0.300, -0.083, 0.0, 0.019, 0.021, 0.031], [0.325, -0.081, 0.0, 0.016, 0.016, 0.027]],
    hinge: (0.06, -0.03),
    stop: 0.16,
    fore: &[
        &[[0.265, 0.875, 0.058, 0.05, 0.06, 0.034], [0.33, 0.80, 0.082, 0.08, 0.09, 0.048], [0.395, 0.70, 0.104, 0.072, 0.10, 0.052], [0.345, 0.61, 0.104, 0.07, 0.085, 0.050]],
        &[[0.325, 0.66, 0.104, 0.085, 0.085, 0.052], [0.302, 0.565, 0.104, 0.074, 0.072, 0.052], [0.295, 0.47, 0.100, 0.056, 0.058, 0.044], [0.292, 0.385, 0.096, 0.039, 0.040, 0.033], [0.292, 0.325, 0.094, 0.042, 0.038, 0.038], [0.290, 0.275, 0.093, 0.032, 0.031, 0.032],
          [0.288, 0.235, 0.093, 0.024, 0.027, 0.0215], [0.288, 0.17, 0.093, 0.0235, 0.0275, 0.021], [0.291, 0.112, 0.093, 0.030, 0.037, 0.029], [0.308, 0.078, 0.093, 0.026, 0.028, 0.025], [0.325, 0.05, 0.093, 0.027, 0.029, 0.028]],
    ],
    hind: &[
        &[[-0.30, 0.91, 0.070, 0.13, 0.10, 0.055], [-0.30, 0.81, 0.095, 0.14, 0.185, 0.072], [-0.29, 0.70, 0.105, 0.135, 0.19, 0.074], [-0.275, 0.61, 0.108, 0.115, 0.165, 0.064]],
        &[[-0.275, 0.64, 0.108, 0.100, 0.155, 0.064], [-0.325, 0.54, 0.104, 0.088, 0.115, 0.058], [-0.378, 0.455, 0.098, 0.070, 0.082, 0.048], [-0.422, 0.39, 0.094, 0.048, 0.050, 0.034], [-0.446, 0.345, 0.092, 0.040, 0.044, 0.034], [-0.448, 0.295, 0.091, 0.032, 0.034, 0.029],
          [-0.443, 0.24, 0.09, 0.025, 0.029, 0.023], [-0.438, 0.17, 0.09, 0.024, 0.028, 0.022], [-0.434, 0.112, 0.09, 0.030, 0.037, 0.029], [-0.418, 0.078, 0.09, 0.026, 0.028, 0.025], [-0.402, 0.05, 0.09, 0.027, 0.029, 0.027]],
    ],
    relief: &[
        // Behind the shoulder blade down to the elbow; the breast between the forelegs; the front of the forearm.
        (Part::Fore, &[[0.20, 0.77, 0.108, 0.042, 0.042, 0.040], [0.245, 0.69, 0.124, 0.060, 0.054, 0.044], [0.29, 0.60, 0.123, 0.042, 0.042, 0.034]]),
        (Part::Fore, &[[0.435, 0.69, 0.060, 0.050, 0.050, 0.052], [0.405, 0.61, 0.066, 0.046, 0.046, 0.044], [0.36, 0.555, 0.066, 0.030, 0.030, 0.030]]),
        (Part::Fore, &[[0.338, 0.55, 0.124, 0.030, 0.030, 0.023], [0.324, 0.46, 0.114, 0.026, 0.026, 0.020], [0.31, 0.375, 0.103, 0.013, 0.013, 0.011]]),
        (Part::Neck, &[[0.655, 1.07, 0.040, 0.024, 0.024, 0.020], [0.56, 0.92, 0.062, 0.036, 0.036, 0.025], [0.45, 0.76, 0.086, 0.045, 0.045, 0.030]]),
        // The point of the hip.
        (Part::Trunk, &[[-0.30, 0.90, 0.090, 0.030, 0.030, 0.030], [-0.235, 0.895, 0.110, 0.036, 0.036, 0.034], [-0.17, 0.86, 0.110, 0.030, 0.030, 0.030]]),
        // The side of the croup and thigh, the buttock behind it, the front of the thigh down to the stifle,
        // the gaskin, and the tendon to the point of the hock.
        (Part::Hind, &[[-0.27, 0.90, 0.100, 0.060, 0.060, 0.045], [-0.33, 0.80, 0.135, 0.070, 0.070, 0.050], [-0.35, 0.69, 0.140, 0.065, 0.065, 0.048], [-0.33, 0.59, 0.130, 0.045, 0.045, 0.036]]),
        (Part::Hind, &[[-0.435, 0.84, 0.070, 0.050, 0.050, 0.050], [-0.455, 0.74, 0.085, 0.045, 0.050, 0.050], [-0.42, 0.62, 0.100, 0.040, 0.040, 0.038]]),
        (Part::Hind, &[[-0.215, 0.72, 0.135, 0.048, 0.048, 0.042], [-0.195, 0.63, 0.132, 0.040, 0.040, 0.034]]),
        (Part::Hind, &[[-0.275, 0.55, 0.126, 0.032, 0.032, 0.025], [-0.345, 0.45, 0.112, 0.025, 0.025, 0.018]]),
        (Part::Hind, &[[-0.40, 0.50, 0.099, 0.013, 0.013, 0.010], [-0.474, 0.395, 0.093, 0.013, 0.014, 0.012], [-0.490, 0.357, 0.092, 0.016, 0.016, 0.015]]),
    ],
    fore_bones: [(0.25, 0.92), (0.42, 0.70), (0.30, 0.585), (0.292, 0.32), (0.290, 0.115), (0.335, 0.03)],
    hind_bones: [(-0.31, 0.80), (-0.20, 0.60), (-0.445, 0.355), (-0.436, 0.115), (-0.39, 0.03)],
    fore_x: 0.096, hind_x: 0.095, elbow: 0.55,
    tail: (-0.485, 0.905, 0.62, 0.028),
    eye: [0.126, 0.012, 0.0560, 0.0170, 0.34, 0.05],
    ear: [0.0, 0.032, 0.034, 0.104, 0.033, 0.25, 0.25],
    nostril: Some([0.332, -0.024, 0.029, 0.0175]),
    ball: None,
    bare: 0.312,
    hoof: 1.0,
};

const DOG: Plan = Plan {
    trunk: &[
        [-0.545, 0.83, 0.72, 0.05, 0.0], [-0.48, 0.905, 0.67, 0.095, 0.0], [-0.37, 0.95, 0.64, 0.122, 0.0], [-0.22, 0.96, 0.632, 0.108, 0.05], [-0.04, 0.95, 0.565, 0.132, 0.0],
        [0.13, 0.96, 0.495, 0.142, -0.05], [0.28, 0.985, 0.465, 0.134, -0.12], [0.40, 0.95, 0.495, 0.118, -0.1], [0.485, 0.86, 0.565, 0.09, 0.0],
    ],
    neck: &[[0.32, 0.79, 0.16, 0.20, 0.130], [0.425, 0.90, 0.145, 0.175, 0.122], [0.515, 1.01, 0.125, 0.150, 0.115], [0.585, 1.09, 0.102, 0.126, 0.106]],
    poll: (0.605, 1.130, 0.14),
    skull: &[
        &[[-0.02, -0.005, 0.0, 0.060, 0.085, 0.072], [0.05, 0.004, 0.0, 0.074, 0.092, 0.096], [0.115, 0.004, 0.0, 0.076, 0.090, 0.095], [0.162, -0.006, 0.0, 0.058, 0.074, 0.077], [0.20, -0.028, 0.0, 0.040, 0.052, 0.058]],
        &[[0.15, -0.038, 0.0, 0.052, 0.060, 0.066], [0.205, -0.048, 0.0, 0.045, 0.052, 0.057], [0.255, -0.054, 0.0, 0.043, 0.047, 0.051], [0.290, -0.056, 0.0, 0.041, 0.042, 0.047], [0.312, -0.056, 0.0, 0.034, 0.034, 0.037]],
        // Cheeks with flesh on them, and the throat behind the jaw.
        &[[0.03, -0.040, 0.052, 0.058, 0.066, 0.046], [0.09, -0.050, 0.054, 0.052, 0.056, 0.044], [0.145, -0.060, 0.042, 0.038, 0.038, 0.032]],
        &[[0.01, -0.085, 0.0, 0.05, 0.062, 0.066], [0.09, -0.098, 0.0, 0.040, 0.040, 0.056], [0.165, -0.098, 0.0, 0.028, 0.030, 0.044], [0.200, -0.098, 0.0, 0.020, 0.024, 0.038]],
        &[[0.12, 0.040, 0.032, 0.014, 0.014, 0.014], [0.155, 0.034, 0.042, 0.015, 0.015, 0.015], [0.178, 0.016, 0.050, 0.010, 0.010, 0.010]],
        // The upper lip hangs a little over the lower one.
        &[[0.175, -0.072, 0.032, 0.022, 0.024, 0.020], [0.235, -0.078, 0.026, 0.020, 0.022, 0.019], [0.285, -0.078, 0.016, 0.018, 0.019, 0.018]],
    ],
    jaw: &[[0.165, -0.104, 0.0, 0.018, 0.024, 0.040], [0.220, -0.113, 0.0, 0.014, 0.019, 0.035], [0.270, -0.114, 0.0, 0.013, 0.017, 0.030]],
    hinge: (0.06, -0.05),
    stop: 0.18,
    fore: &[
        &[[0.27, 0.90, 0.075, 0.045, 0.05, 0.035], [0.35, 0.79, 0.088, 0.065, 0.075, 0.045], [0.395, 0.68, 0.092, 0.062, 0.085, 0.05], [0.34, 0.585, 0.093, 0.06, 0.075, 0.046]],
        &[[0.335, 0.62, 0.095, 0.065, 0.07, 0.046], [0.295, 0.52, 0.096, 0.047, 0.05, 0.041], [0.288, 0.42, 0.095, 0.035, 0.037, 0.033], [0.288, 0.30, 0.093, 0.027, 0.028, 0.026], [0.288, 0.20, 0.092, 0.027, 0.029, 0.029], [0.294, 0.12, 0.092, 0.024, 0.026, 0.028], [0.305, 0.065, 0.092, 0.026, 0.028, 0.032]],
        &[[0.285, 0.04, 0.092, 0.03, 0.04, 0.032], [0.325, 0.032, 0.093, 0.034, 0.04, 0.041], [0.375, 0.016, 0.094, 0.026, 0.03, 0.036]],
    ],
    hind: &[
        &[[-0.375, 0.87, 0.07, 0.10, 0.07, 0.045], [-0.36, 0.77, 0.082, 0.10, 0.13, 0.057], [-0.34, 0.66, 0.09, 0.105, 0.125, 0.055], [-0.32, 0.555, 0.094, 0.09, 0.08, 0.047]],
        &[[-0.30, 0.57, 0.095, 0.075, 0.09, 0.045], [-0.355, 0.46, 0.093, 0.05, 0.06, 0.037], [-0.43, 0.365, 0.090, 0.033, 0.036, 0.027], [-0.495, 0.285, 0.088, 0.026, 0.026, 0.021], [-0.513, 0.235, 0.087, 0.027, 0.028, 0.024], [-0.505, 0.15, 0.087, 0.021, 0.024, 0.022], [-0.49, 0.07, 0.087, 0.024, 0.026, 0.028]],
        &[[-0.505, 0.04, 0.087, 0.028, 0.04, 0.029], [-0.465, 0.030, 0.088, 0.032, 0.038, 0.037], [-0.420, 0.015, 0.089, 0.024, 0.03, 0.033]],
    ],
    relief: &[
        (Part::Fore, &[[0.235, 0.72, 0.100, 0.034, 0.034, 0.030], [0.255, 0.64, 0.112, 0.045, 0.042, 0.032], [0.285, 0.54, 0.110, 0.030, 0.032, 0.024]]),
        (Part::Fore, &[[0.45, 0.65, 0.045, 0.04, 0.04, 0.045], [0.40, 0.57, 0.06, 0.04, 0.04, 0.038]]),
        (Part::Fore, &[[0.315, 0.49, 0.108, 0.022, 0.022, 0.018], [0.302, 0.38, 0.100, 0.018, 0.018, 0.014]]),
        (Part::Hind, &[[-0.445, 0.78, 0.075, 0.045, 0.05, 0.038], [-0.43, 0.67, 0.098, 0.045, 0.05, 0.036], [-0.375, 0.55, 0.103, 0.035, 0.036, 0.026]]),
        (Part::Hind, &[[-0.265, 0.64, 0.108, 0.036, 0.036, 0.030], [-0.245, 0.55, 0.108, 0.030, 0.030, 0.025]]),
        (Part::Hind, &[[-0.44, 0.42, 0.090, 0.011, 0.012, 0.009], [-0.525, 0.30, 0.088, 0.011, 0.012, 0.010], [-0.54, 0.26, 0.087, 0.013, 0.013, 0.013]]),
    ],
    fore_bones: [(0.27, 0.92), (0.44, 0.66), (0.295, 0.525), (0.288, 0.19), (0.305, 0.055), (0.36, 0.02)],
    hind_bones: [(-0.38, 0.81), (-0.25, 0.53), (-0.51, 0.25), (-0.488, 0.055), (-0.43, 0.02)],
    fore_x: 0.09, hind_x: 0.088, elbow: 0.48,
    tail: (-0.525, 0.86, 0.62, 0.03),
    eye: [0.166, 0.012, 0.055, 0.0220, 0.88, 0.0],
    ear: [0.045, 0.045, 0.055, 0.145, 0.060, 0.22, 0.12],
    nostril: None,
    ball: Some((0.318, -0.032, 0.0205)),
    bare: 9.0,
    hoof: 0.0,
};

const CAT: Plan = Plan {
    // Measured on photographs of standing cats: a straight back, a loose belly that hangs lower than the chest, the head
    // carried right in front of the shoulders with hardly any neck to be seen.
    trunk: &[
        [-0.71, 0.80, 0.62, 0.06, 0.0], [-0.64, 0.885, 0.55, 0.108, 0.0], [-0.47, 0.970, 0.52, 0.130, 0.05], [-0.25, 1.0, 0.47, 0.142, -0.05], [-0.02, 0.985, 0.44, 0.162, -0.16],
        [0.20, 0.98, 0.44, 0.155, -0.12], [0.38, 0.985, 0.455, 0.148, -0.10], [0.51, 0.95, 0.50, 0.130, -0.05], [0.60, 0.86, 0.60, 0.09, 0.0],
    ],
    neck: &[[0.42, 0.80, 0.18, 0.24, 0.142], [0.53, 0.88, 0.165, 0.205, 0.140], [0.62, 0.95, 0.142, 0.175, 0.134], [0.69, 1.005, 0.112, 0.150, 0.126]],
    poll: (0.690, 1.040, 0.12),
    skull: &[
        &[[-0.02, -0.005, 0.0, 0.090, 0.10, 0.104], [0.05, 0.004, 0.0, 0.110, 0.114, 0.136], [0.105, 0.002, 0.0, 0.108, 0.110, 0.137], [0.150, -0.010, 0.0, 0.088, 0.092, 0.112], [0.180, -0.026, 0.0, 0.060, 0.068, 0.080]],
        // From the forehead down the nose.
        &[[0.110, 0.016, 0.0, 0.034, 0.05, 0.044], [0.150, 0.006, 0.0, 0.034, 0.05, 0.038], [0.190, -0.018, 0.0, 0.031, 0.05, 0.031], [0.228, -0.046, 0.0, 0.024, 0.034, 0.025], [0.246, -0.060, 0.0, 0.018, 0.024, 0.021]],
        // Cheeks full of fur, and the pads that whiskers grow on.
        &[[0.02, -0.050, 0.070, 0.076, 0.082, 0.064], [0.075, -0.062, 0.078, 0.070, 0.072, 0.060], [0.125, -0.070, 0.064, 0.052, 0.056, 0.048]],
        &[[0.165, -0.076, 0.032, 0.040, 0.040, 0.044], [0.213, -0.082, 0.028, 0.034, 0.031, 0.034], [0.234, -0.083, 0.021, 0.027, 0.025, 0.027]],
        // The throat.
        &[[0.00, -0.080, 0.0, 0.06, 0.075, 0.100], [0.09, -0.092, 0.0, 0.050, 0.046, 0.080], [0.150, -0.098, 0.0, 0.034, 0.030, 0.056]],
    ],
    jaw: &[[0.150, -0.112, 0.0, 0.020, 0.034, 0.034], [0.190, -0.119, 0.0, 0.018, 0.031, 0.031], [0.222, -0.119, 0.0, 0.014, 0.025, 0.024]],
    hinge: (0.08, -0.07),
    stop: 0.2,
    fore: &[
        &[[0.37, 0.86, 0.080, 0.06, 0.07, 0.045], [0.45, 0.76, 0.092, 0.075, 0.095, 0.054], [0.47, 0.65, 0.096, 0.075, 0.095, 0.058], [0.43, 0.55, 0.096, 0.070, 0.080, 0.056]],
        &[[0.43, 0.61, 0.096, 0.072, 0.085, 0.056], [0.41, 0.50, 0.094, 0.060, 0.070, 0.053], [0.400, 0.40, 0.084, 0.058, 0.066, 0.051], [0.396, 0.28, 0.076, 0.049, 0.053, 0.045], [0.396, 0.18, 0.070, 0.044, 0.046, 0.043], [0.402, 0.10, 0.067, 0.040, 0.041, 0.043], [0.415, 0.06, 0.066, 0.042, 0.042, 0.046]],
        &[[0.400, 0.045, 0.066, 0.040, 0.045, 0.043], [0.440, 0.040, 0.067, 0.042, 0.05, 0.052], [0.490, 0.026, 0.068, 0.034, 0.034, 0.045]],
    ],
    hind: &[
        &[[-0.49, 0.86, 0.080, 0.14, 0.10, 0.06], [-0.47, 0.74, 0.096, 0.16, 0.185, 0.076], [-0.44, 0.61, 0.112, 0.165, 0.200, 0.084], [-0.43, 0.50, 0.112, 0.145, 0.170, 0.074]],
        &[[-0.43, 0.54, 0.106, 0.130, 0.170, 0.068], [-0.475, 0.43, 0.102, 0.100, 0.125, 0.059], [-0.545, 0.335, 0.096, 0.066, 0.078, 0.048], [-0.600, 0.255, 0.092, 0.045, 0.044, 0.039], [-0.625, 0.200, 0.090, 0.041, 0.042, 0.038], [-0.615, 0.13, 0.089, 0.037, 0.038, 0.037], [-0.60, 0.065, 0.089, 0.039, 0.040, 0.042]],
        &[[-0.62, 0.044, 0.089, 0.038, 0.044, 0.041], [-0.575, 0.038, 0.090, 0.040, 0.044, 0.049], [-0.525, 0.024, 0.091, 0.032, 0.032, 0.043]],
    ],
    // Nothing of its bones and muscles shows through the fur of a cat.
    relief: &[],
    fore_bones: [(0.37, 0.92), (0.52, 0.65), (0.41, 0.51), (0.396, 0.17), (0.415, 0.055), (0.475, 0.02)],
    hind_bones: [(-0.49, 0.79), (-0.315, 0.455), (-0.620, 0.235), (-0.60, 0.055), (-0.53, 0.02)],
    fore_x: 0.074, hind_x: 0.094, elbow: 0.47,
    tail: (-0.665, 0.845, 1.0, 0.054),
    eye: [0.166, 0.002, 0.063, 0.0345, 1.14, 0.0],
    ear: [0.050, 0.074, 0.080, 0.120, 0.079, 0.30, 0.10],
    nostril: None,
    ball: Some((0.257, -0.054, 0.0132)),
    bare: 9.0,
    hoof: 0.0,
};

pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    pub at: Vec3,
}

/// A row of bones, with where the last one ends. Bones of legs, ears and eyes are the left ones.
pub struct Chain {
    pub part: Part,
    pub bones: Vec<usize>,
    pub points: Vec<Vec3>,
}

pub struct Eye { pub at: Vec3, pub gaze: Vec3, pub r: f32 }

/// How the head stands: its place, and forwards, up.
#[derive(Clone, Copy)]
pub struct Head { pub at: Vec3, pub ahead: Vec3, pub up: Vec3, pub size: f32 }
impl Head {
    /// Along, lift, sideways; in the measurements of the plan.
    pub fn local(&self, p: Vec3) -> Vec3 { let v = (p - self.at) / self.size; vec3(v.x, v.dot(self.up), v.dot(self.ahead)) }
    pub fn place(&self, along: f32, lift: f32, x: f32) -> Vec3 { self.at + (self.ahead * along + self.up * lift + Vec3::X * x) * self.size }
}

/// Bones that move a point, and how much.
pub type Pull = ([u8; 4], [f32; 4]);

pub struct Shape {
    pub body: Body,
    pub bones: Vec<Bone>,
    pub chains: Vec<Chain>,
    pub eye: Eye,
    pub head: Head,
    /// Middle line of the neck from the withers to the poll, on its upper edge.
    pub crest: Vec<Vec3>,
    pub tail: Vec<Vec3>,
    /// How far the jaw hangs open in the made shape.
    pub open: f32,
    pub back: f32,
    /// How far along the head it ends.
    pub nose: f32,
    /// How far the bones of trunk and legs share the skin between them.
    pub flesh: f32,
    /// How far from the stifle and the hock their skin begins to bend.
    pub fold: f32,
    /// A short coat: the forms under it are painted with light and shade.
    pub sleek: bool,
    /// How long the hair under the chin is.
    pub beard: f32,
    /// How far the tail of the made shape stands off from where it hangs, radians.
    pub hang: f32,
    /// Long hair on the front half only.
    pub cape: bool,
    pub claws: bool,
    /// Where the toes of the front and the hind foot end.
    pub fore: Vec3,
    pub hind: Vec3,
}

fn turn(v: Vec3, a: f32) -> Vec3 { vec3(v.x, v.y * cos(a) - v.z * -sin(a), v.z * cos(a) - v.y * sin(a)) }

pub fn shape(species: Species, b: &Build) -> Shape {
    let p = species.plan();
    let (horse, hoofed) = (species == Species::Horse, species.hoofed());
    // A coat that is loose all around.
    let furry = matches!(species, Species::Dog | Species::Bear);
    let cattle = matches!(species, Species::Cow | Species::Bison);
    // Longer or shorter legs move all that is above them.
    let y = |v: f32| if v < p.elbow { v * b.legs } else { v + p.elbow * (b.legs - 1.0) };
    let withers = y(1.0);
    let mut body = Body { ground: true, ..Body::default() };

    // Trunk.
    let trunk: Vec<Ring> = p.trunk.iter().map(|&[z, top, low, wide, egg]| {
        let middle = exp(-((z + 0.08) / 0.26) * ((z + 0.08) / 0.26));
        let low = low - b.belly * 0.09 * middle + b.gaunt * 0.045 * middle - b.fur * if furry { 0.045 } else { 0.03 * step(0.0, 0.35, z) } + if species == Species::Cat { (1.0 - b.bulk) * 0.35 } else { 0.0 };
        let wide = wide * b.bulk * (1.0 + b.belly * 0.22 * middle - b.gaunt * 0.2 * (0.4 + middle)) + b.fur * if furry { 0.028 } else { 0.012 };
        let mut r = ring(z, y((top + low) * 0.5), 0.0, (top - low) * 0.5, (top - low) * 0.5, wide);
        r.egg = egg - b.belly * 0.15 * middle - b.gaunt * 0.25;
        r
    }).collect();
    body.lofts.push(Loft::new(Part::Trunk, Tint::Coat, 0.05, Vec3::X, &trunk));

    // Neck, turned around where it starts; the head goes with it.
    let root = vec3(0.0, y(p.neck[0][1]), p.neck[0][0]);
    let raise = |z: f32, h: f32, k: f32| root + turn(vec3(0.0, y(h), z) - root, b.lift * k);
    let n = p.neck.len();
    let neck: Vec<Ring> = p.neck.iter().enumerate().map(|(i, &[z, h, up, down, wide])| {
        let k = i as f32 / (n - 1) as f32;
        let hair = b.fur * 0.035 * (1.0 - k * 0.4);
        Ring { at: raise(z, h, k), up: up * b.neck + hair * 0.6, down: down * (0.4 + 0.6 * b.neck) + hair * 1.3, wide: wide * b.neck + hair * 0.8, egg: if horse { -0.25 } else { 0.0 } }
    }).collect();
    let mut crest: Vec<Vec3> = neck.iter().enumerate().map(|(i, r)| { let along = (neck[(i + 1).min(n - 1)].at - neck[i.max(1) - 1].at).normalize(); r.at + along.cross(Vec3::X) * r.up }).collect();
    // The neck of a horse begins inside its shoulders; its mane does not.
    if horse { crest.remove(0); }
    body.lofts.push(Loft::new(Part::Neck, Tint::Coat, 0.12, Vec3::X, &neck).cap(0.35));

    // Head.
    let (pz, py, pitch) = p.poll;
    let at = raise(pz, py, 1.0);
    let ahead = vec3(0.0, -sin(pitch), cos(pitch));
    let head = Head { at, ahead, up: ahead.cross(Vec3::X), size: b.head };
    let place = |r: &[f32; 6]| {
        let past = step(p.stop * 0.7, p.stop * 1.3, r[0]);
        let along = if r[0] > p.stop { p.stop + (r[0] - p.stop) * b.muzzle } else { r[0] };
        let k = b.head * (1.0 + (b.snout - 1.0) * past);
        Ring { at: head.place(along, r[1] * (1.0 + (b.snout - 1.0) * past * 0.5), r[2]), up: r[3] * k, down: r[4] * k, wide: r[5] * k, egg: 0.0 }
    };
    for (i, rows) in p.skull.iter().enumerate() {
        let mut rings: Vec<Ring> = rows.iter().map(place).collect();
        // Long fur makes the cheeks broad.
        if !hoofed && i == 2 { for r in &mut rings { r.wide += b.fur * if species == Species::Cat { 0.028 } else { 0.020 * b.cheeks } * b.head; r.down += b.fur * 0.016 * b.head } }
        body.lofts.push(Loft::new(Part::Head, Tint::Coat, if i == 0 { 0.045 } else if species == Species::Cat { 0.034 } else { 0.022 } * b.head, Vec3::X, &rings));
    }
    // The jaw is made a little open, so that the mouth can move.
    let hinge = head.place(p.hinge.0, p.hinge.1, 0.0);
    let open = if hoofed { 0.010 } else { 0.02 };
    // How far it turns up until the lips meet.
    let shut = if hoofed { 0.07 } else { 0.10 };
    let jaw: Vec<Ring> = p.jaw.iter().map(place).map(|mut r| { r.at = hinge + turn(r.at - hinge, -open); r }).collect();
    body.lofts.push(Loft::new(Part::Jaw, Tint::Coat, if hoofed && !horse { 0.014 } else { 0.007 } * b.head, Vec3::X, &jaw));
    if let Some((z, l, r)) = p.ball {
        let mut ball = place(&[z, l, 0.0, r * 0.85, r * 0.85, r * 1.1]);
        let from = ball.at - ahead * 0.012 * b.head;
        ball.at += ahead * 0.002;
        body.lofts.push(Loft::new(Part::Head, Tint::Nose, 0.006 * b.head, Vec3::X, &[Ring { at: from, ..ball }, ball]).cap(if species == Species::Pig { 0.16 } else { 1.0 }));
    }

    // Eyes: a lid, a gap in it, and the ball inside (made on its own).
    let [along, lift, x, r, out, down] = p.eye;
    let gaze = (Vec3::X * cos(out) + (head.ahead * sin(out) - head.up * down)).normalize();
    let eye = Eye { at: head.place(along, lift, x), gaze, r: r * b.head * b.eyes };
    let ball = Ring { at: eye.at - gaze * eye.r * 0.1, up: eye.r * 1.2, down: eye.r * 1.2, wide: eye.r * 1.2, egg: 0.0 };
    body.lofts.push(Loft::new(Part::Head, Tint::Coat, eye.r * 0.7, Vec3::X, &[Ring { at: ball.at - gaze * eye.r * 0.5, ..ball }, ball]));
    let across = (head.ahead - gaze * gaze.dot(head.ahead)).normalize();
    let above = across.cross(gaze) * if across.cross(gaze).dot(head.up) < 0.0 { -1.0 } else { 1.0 };
    let tilt = if horse { 0.25 } else { 0.18 };
    let (across, above) = (across * cos(tilt) - above * sin(tilt), above * cos(tilt) + across * sin(tilt));
    // The upper lid of a cat hides the top of the ball.
    let (high, sunk) = if species == Species::Cat { (0.72, 0.09) } else { (0.68, 0.0) };
    body.holes.push(Hole { at: eye.at + gaze * eye.r * 1.05 - above * eye.r * sunk, axes: [across, above, gaze], size: vec3(1.02, high, 0.95) * eye.r, soft: eye.r * 0.15 });
    if let Some([along, lift, x, r]) = p.nostril {
        let mut q = place(&[along, lift, x, 0.0, 0.0, 0.0]).at;
        q.x *= b.snout;
        let out = (Vec3::X * if species == Species::Pig { 0.0 } else { 0.75 } + ahead * 0.65).normalize();
        body.holes.push(Hole { at: q + out * 0.006, axes: [out, head.up, out.cross(head.up)], size: vec3(0.98, 1.2, 0.71) * r * b.head, soft: r * 0.45 });
    }

    // Ears: a leaf that is hollowed out on one side.
    let [along, lift, x, long, wide, out, fore] = p.ear;
    let (long, wide) = (long * b.ears * b.head, wide * b.head * (0.5 + 0.5 * b.ears));
    let base = head.place(along, lift, x);
    let top = if horse { (Vec3::Y * 0.8 + head.up * 0.35).normalize() } else { head.up };
    let up = (top + Vec3::X * out + Vec3::Z * fore).normalize();
    let hang = (Vec3::X * 0.42 - Vec3::Y + Vec3::Z * 0.18).normalize();
    let open_to = (head.ahead + Vec3::X * if horse { 0.9 } else if hoofed { 0.1 } else { 0.55 }).normalize();
    let mut ear_line = vec![base - up * long * 0.12];
    for i in 1..=5 {
        let t = i as f32 / 5.0;
        let way = up.lerp(hang, (b.droop * 1.6 * step(0.0, 0.55, t)).min(1.0)).normalize_or(Vec3::X);
        let last = ear_line[i - 1];
        ear_line.push(last + way * long * if i == 1 { 0.32 } else { 0.2 });
    }
    let width: &[f32] = if species == Species::Hare { &[0.42, 0.68, 0.96, 1.0, 0.84, 0.34] } else if species == Species::Bear { &[0.80, 0.98, 1.05, 1.02, 0.84, 0.46] } else if cattle || species == Species::Deer { &[0.55, 0.80, 1.0, 1.0, 0.78, 0.22] } else if hoofed && species != Species::Pig { &[0.66, 0.90, 1.0, 0.84, 0.50, 0.10] } else if b.droop > 0.5 { &[0.8, 0.85, 0.95, 1.0, 0.85, 0.35] } else { &[0.92, 0.98, 0.84, 0.62, 0.37, 0.06] };
    let across = |i: usize| { let along = (ear_line[(i + 1).min(5)] - ear_line[i.max(1) - 1]).normalize(); along.cross(open_to).normalize() };
    let thick = (0.0065 * b.head).max(0.006);
    let leaf: Vec<Ring> = ear_line.iter().zip(width).map(|(&at, w)| Ring { at, up: thick, down: thick, wide: (wide * w).max(thick), egg: 0.0 }).collect();
    // Bent like a shell: two halves that lean back from the middle.
    let shell = |s: f32| -> Vec<Ring> { leaf.iter().enumerate().map(|(i, r)| { let a = across(i); let back = a.cross((ear_line[(i + 1).min(5)] - ear_line[i.max(1) - 1]).normalize()); Ring { at: r.at + a * (s * r.wide * 0.45) + back * (back.dot(open_to).signum() * r.wide * 0.18), wide: (r.wide * 0.62).max(thick), ..*r } }).collect() };
    for s in [1.0, -1.0] {
        let a = across(2);
        let deep = open_to * 0.62;
        body.lofts.push(Loft::new(Part::Ear, Tint::Ear, if species == Species::Cat { 0.030 } else if s > 0.0 { 0.02 } else { 0.012 } * b.head, (a * s + deep).normalize() * s, &shell(s)));
    }

    if species == Species::Cow && b.udder > 0.0 {
        let k = b.udder;
        body.lofts.push(Loft::new(Part::Trunk, Tint::Nose, 0.02, Vec3::X, &[ring(-0.36, y(0.485), 0.0, 0.05, 0.04 * k, 0.075), ring(-0.27, y(0.45), 0.0, 0.05, 0.085 * k, 0.095), ring(-0.17, y(0.44), 0.0, 0.05, 0.045 * k, 0.075)]));
        for z in [-0.30, -0.225] { body.lofts.push(Loft::new(Part::Trunk, Tint::Nose, 0.008, Vec3::X, &[ring(z, y(0.40), 0.042, 0.013, 0.013, 0.013), ring(z, y(0.45 - 0.115 * k), 0.046, 0.010, 0.010, 0.010)])) }
    }
    // Legs.
    let grow = |rows: &[[f32; 6]], front: bool, first: bool| -> Vec<Ring> {
        rows.iter().map(|&[z, h, x, f, k, w]| {
            // The bones of the lower leg get thicker, the muscles above only a little.
            let low = step(p.elbow + 0.06, p.elbow - 0.12, h);
            let t = 1.0 + (b.bone - 1.0) * (0.35 + 0.65 * low);
            let thin = 1.0 - b.gaunt * 0.22 * (1.0 - low);
            let hair = if !horse && (first || h > p.elbow) { b.fur * 0.016 } else { 0.0 };
            let trousers = if !horse && !front && h > 0.25 { b.fur * 0.03 } else { 0.0 };
            let tuft = if horse { b.feather * 0.022 * step(0.17, 0.09, h) } else { 0.0 };
            Ring { at: vec3(x * (0.35 + 0.65 * b.bulk), y(h), z), up: f * t * thin + hair + tuft * 0.3, down: k * t * thin + hair + trousers + tuft, wide: w * t * thin + hair + tuft * 0.6, egg: 0.0 }
        }).collect()
    };
    for (part, forms, front) in [(Part::Fore, p.fore, true), (Part::Hind, p.hind, false)] {
        for (i, rows) in forms.iter().enumerate() {
            body.lofts.push(Loft::new(part, Tint::Coat, [0.045, 0.026, 0.018][i] * if species == Species::Cat { 1.7 } else { 1.0 }, Vec3::X, &grow(rows, front, i == 0)));
        }
    }
    for (part, rows) in p.relief {
        // Hair hides them, hunger shows them.
        let k = (1.0 - b.fur * 0.45).max(0.5) * (1.0 + b.gaunt * 0.1);
        let mut rings = if *part == Part::Trunk || *part == Part::Neck { rows.iter().map(|&[z, h, x, f, n, w]| { let q = if *part == Part::Neck { raise(z, h, ((z - 0.42) / 0.2).clamp(0.0, 1.0)) } else { vec3(0.0, y(h), z) }; Ring { at: q + Vec3::X * x * if *part == Part::Neck { b.neck } else { b.bulk * (1.0 - b.gaunt * 0.24) }, up: f, down: n, wide: w, egg: 0.0 } }).collect() } else { grow(rows, *part == Part::Fore, true) };
        for r in &mut rings { (r.up, r.down, r.wide) = (r.up * k, r.down * k, r.wide * k) }
        body.lofts.push(Loft::new(*part, Tint::Coat, if b.gaunt > 0.5 { 0.022 } else if horse { 0.030 } else { 0.045 }, Vec3::X, &rings));
    }
    if hoofed {
        for (part, z, x) in [(Part::Fore, p.fore_bones[5].0 + 0.005, p.fore[1][p.fore[1].len() - 1][2]), (Part::Hind, p.hind_bones[4].0 + 0.003, p.hind[1][p.hind[1].len() - 1][2])] {
            let k = (0.6 + 0.4 * b.bone) * p.hoof;
            // One hoof, or two toes side by side.
            for (side, thin) in if horse { &[(0.0, 1.0)][..] } else { &[(-1.0, 0.60), (1.0, 0.60)][..] } {
                let r = |z2: f32, h: f32, f: f32, w: f32| ring(z + z2 * k, h * p.hoof, x * (0.35 + 0.65 * b.bulk) + side * 0.0215 * k, f * k, f * k * 0.92, w * k * thin);
                body.lofts.push(Loft::new(part, Tint::Hoof, 0.004, Vec3::X, &[r(-0.012, 0.062, 0.030, 0.029), r(-0.004, 0.035, 0.036, 0.034), r(0.004, 0.0, 0.042, 0.039), r(0.007, -0.02, 0.045, 0.042)]).cap(0.3));
            }
        }
    }

    // Tail: hangs, and turns up by `curl` over its length. One that hangs close to the thighs is made standing off, or it
    // would grow together with the rump and pull its skin along; every move then lets it hang.
    let hang = match species { Species::Cow | Species::Bison => 1.15, Species::Pig | Species::Sheep => 0.9, Species::Goat | Species::Deer => 0.5, _ => 0.0 };
    let (tz, ty, long, thick) = p.tail;
    let long = long * b.tail;
    let mut line = vec![vec3(0.0, y(ty) - 0.01, tz + 0.06), vec3(0.0, y(ty), tz)];
    let start: f32 = if horse { 0.75 } else if hoofed { 1.15 } else { 0.95 };
    let parts = 9;
    // A horse has only the dock here; its hair is made of strands.
    let dock = if horse { 0.30 } else { 1.0 };
    for i in 0..parts {
        let t = i as f32 / (parts - 1) as f32;
        let a = start + if horse { 0.55 * step(0.0, 0.5, t) } else { 0.30 * (1.0 - t) } - hang - b.curl * t;
        let last = line[line.len() - 1];
        line.push(last + vec3(0.0, -sin(a), -cos(a)) * (long * dock / parts as f32));
    }
    let m = line.len() - 1;
    let rings: Vec<Ring> = line.iter().enumerate().map(|(i, &at)| {
        let t = i as f32 / m as f32;
        let bone = thick * (1.0 - t * if species == Species::Cat { 0.42 } else { 0.62 }) * if i < 2 { 1.25 } else if horse { 1.0 - 0.75 * step(1.0, 5.0, i as f32) } else { 1.0 };
        let hair = b.brush * 0.075 * if cattle { 0.6 * step(0.62, 0.85, t) } else { step(0.05, 0.4, t) } * (1.0 - 0.72 * step(0.7, 1.0, t));
        // Hangs below the tail, where that is the front of the curve.
        Ring { at, up: bone + hair * 1.15, down: bone + hair * 0.55, wide: bone + hair * 0.62, egg: 0.0 }
    }).collect();
    body.lofts.push(Loft::new(Part::Tail, Tint::Coat, 0.035, Vec3::X, &rings));

    // Bones.
    let mut bones: Vec<Bone> = vec![];
    let mut chains = vec![];
    let mut add = |name: &str, parent: Option<usize>, at: Vec3| { bones.push(Bone { name: name.into(), parent, at }); bones.len() - 1 };
    let spine = |z: f32| { let r = trunk.windows(2).find(|w| z <= w[1].at.z).map_or(trunk[0].at.y, |w| w[0].at.y + (w[1].at.y - w[0].at.y) * ((z - w[0].at.z) / (w[1].at.z - w[0].at.z)).clamp(0.0, 1.0)); vec3(0.0, r + 0.1, z) };
    let (hip, chest_z) = (p.hind_bones[0].0, p.fore_bones[0].0);
    let mid = [0.12, 0.42, 0.74].map(|t| spine(hip + (chest_z - hip) * t));
    let pelvis = add("Pelvis", None, mid[0]);
    let loin = add("Spine", Some(pelvis), mid[1]);
    let chest = add("Chest", Some(loin), mid[2]);
    let front = vec3(0.0, mid[2].y - 0.02, trunk[trunk.len() - 1].at.z);
    chains.push(Chain { part: Part::Trunk, bones: vec![pelvis, loin, chest], points: vec![spine(trunk[0].at.z), mid[1], mid[2], front] });
    let along = |t: f32| { let v = t * (n - 1) as f32; let i = (v as usize).min(n - 2); neck[i].at.lerp(neck[i + 1].at, v - i as f32) };
    // The neck turns deep between the shoulders, not at its upper edge.
    let deep = if cattle || matches!(species, Species::Sheep | Species::Goat | Species::Deer) { 0.07 } else { 0.0 };
    let neck1 = add("Neck", Some(chest), along(0.12) - Vec3::Y * deep);
    let neck2 = add("Neck2", Some(neck1), along(0.55));
    let skull = add("Head", Some(neck2), at);
    chains.push(Chain { part: Part::Neck, bones: vec![chest, neck1, neck2, skull], points: vec![root - vec3(0.0, 0.12, 0.12), along(0.12) - Vec3::Y * deep, along(0.55), at, head.place(0.2, 0.0, 0.0)] });
    chains.push(Chain { part: Part::Head, bones: vec![skull], points: vec![at, head.place(0.3, 0.0, 0.0)] });
    let jaw_bone = add("Jaw", Some(skull), hinge);
    chains.push(Chain { part: Part::Jaw, bones: vec![jaw_bone], points: vec![hinge, head.place(0.3, -0.08, 0.0)] });
    let mut joints: Vec<(Part, Vec<Vec3>, &[&str], usize)> = vec![(Part::Ear, vec![base, ear_line[5]], &["Ear"], skull)];
    let leg = |list: &[(f32, f32)], x: f32| list.iter().map(|&(z, h)| vec3(x * (0.35 + 0.65 * b.bulk), y(h), z)).collect::<Vec<_>>();
    joints.push((Part::Fore, leg(&p.fore_bones, p.fore_x), &["Shoulder", "UpperArm", "Forearm", "FrontCannon", "FrontToes"], chest));
    joints.push((Part::Hind, leg(&p.hind_bones, p.hind_x), &["Thigh", "Shin", "HindCannon", "HindToes"], pelvis));
    for (part, points, names, parent) in joints {
        let mut of_left = vec![];
        for (word, s) in [("Left", 1.0), ("Right", -1.0)] {
            let mut last = parent;
            for (i, name) in names.iter().enumerate() {
                last = add(&format!("{word}{name}"), Some(last), points[i] * vec3(s, 1.0, 1.0));
                if s > 0.0 { of_left.push(last) }
            }
        }
        chains.push(Chain { part, bones: of_left, points });
    }
    let tip = |rows: &[&[[f32; 6]]]| { let [z, h, x, front, _, _] = *rows.last().and_then(|r| r.last()).expect("a foot"); vec3(x * (0.35 + 0.65 * b.bulk), y(h), z + front * 0.6) };
    let mut last = pelvis;
    let below = |k: f32| line[m].lerp(vec3(0.0, y(0.25), line[m].z), k);
    let places = if horse { [line[1], line[m / 2], line[m], below(0.45)] } else { [1, 3, 5, 8].map(|k| line[k]) };
    let tail_bones: Vec<usize> = places.iter().enumerate().map(|(i, &at)| { last = add(&format!("Tail{}", i + 1), Some(last), at); last }).collect();
    let mut points: Vec<Vec3> = places.to_vec();
    points.push(if horse { vec3(0.0, y(0.25), line[m].z) } else { line[m] });
    chains.push(Chain { part: Part::Tail, bones: tail_bones, points });
    Shape { body, bones, chains, eye, head, crest, tail: line, open: shut, back: withers, nose: p.skull[0][p.skull[0].len() - 1][0], flesh: match species { Species::Cat | Species::Hare => 0.045, Species::Horse | Species::Dog => 0.022, _ => 0.040 }, fold: if matches!(species, Species::Horse | Species::Dog | Species::Cat | Species::Hare) { 0.05 } else { 0.10 }, sleek: horse || matches!(species, Species::Cow | Species::Deer | Species::Goat), beard: b.beard, hang, cape: species == Species::Bison, claws: species == Species::Bear, fore: tip(p.fore), hind: tip(p.hind) }
}

impl Shape {
    pub fn bone(&self, name: &str) -> u8 { self.bones.iter().position(|b| b.name == name).expect("known bone") as u8 }
    /// Hair of the tail goes with the two bones next to it.
    pub fn tail_pull(&self, q: Vec3) -> Pull {
        let c = self.chains.iter().find(|c| c.part == Part::Tail).expect("a tail");
        let n = c.bones.len();
        let (mut best, mut at) = (f32::MAX, (0, 0.0));
        for i in 0..n {
            let (a, d) = (c.points[i], c.points[i + 1] - c.points[i]);
            let t = ((q - a).dot(d) / d.length_squared()).clamp(0.0, 1.0);
            let far = (q - a - d * t).length_squared();
            if far < best { (best, at) = (far, (i, t)) }
        }
        let (i, t) = at;
        let (other, w) = if t < 0.5 { (i.max(1) - 1, 0.5 - t) } else { ((i + 1).min(n - 1), t - 0.5) };
        ([c.bones[i] as u8, c.bones[other] as u8, 0, 0], [1.0 - w, w, 0.0, 0.0])
    }
}
