//! What can be seen from one place on the ground of the crowd. Each cell is visited once, however long the walls are.

use mote_crowd::{blocks_sight, Cell, Grid};

/// Every cell within `radius` metres that can be seen from the middle of `eye`, and the walls that end the view.
/// Only whole numbers and divisions, so all computers find the same.
pub fn see(grid: &Grid, eye: Cell, radius: i32, mut found: impl FnMut(Cell)) {
    found(eye);
    for (xx, xz, zx, zz) in [(1, 0, 0, 1), (0, 1, 1, 0), (0, -1, 1, 0), (-1, 0, 0, 1), (-1, 0, 0, -1), (0, -1, -1, 0), (0, 1, -1, 0), (1, 0, 0, -1)] {
        // Rows still to look through: distance, and the slopes between which the view is free.
        let mut open = vec![(1, 1.0f64, 0.0f64)];
        while let Some((row, mut start, end)) = open.pop() {
            for far in row..=radius {
                let mut walled = false;
                let mut next = start;
                for side in (0..=far).rev() {
                    let (left, right) = ((side as f64 + 0.5) / (far as f64 - 0.5), (side as f64 - 0.5) / (far as f64 + 0.5));
                    if start < right {
                        continue;
                    }
                    if end > left {
                        break;
                    }
                    let c = Cell::new(eye.x + side * xx + far * xz, eye.z + side * zx + far * zz);
                    if side * side + far * far <= radius * radius {
                        found(c);
                    }
                    let wall = blocks_sight(grid.get(c));
                    if walled {
                        if wall {
                            next = right;
                        } else {
                            walled = false;
                            start = next;
                        }
                    } else if wall {
                        walled = true;
                        if left <= start && far < radius {
                            open.push((far + 1, start, left));
                        }
                        next = right;
                    }
                }
                if walled {
                    break;
                }
            }
        }
    }
}
