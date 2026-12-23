//! Gamepads. Systems report the whole pad or single changes, with noise; the game gets events
//! only for real changes, under the names in `mote-core/src/input.rs`.

use mote_core::input::InputEvent;
use std::collections::BTreeMap;

/// Buttons in the order of the browsers' standard gamepad.
pub const BUTTONS: [&str; 16] = ["south", "east", "west", "north", "l1", "r1", "l2", "r2", "select", "start", "l3", "r3", "up", "down", "left", "right"];
pub const AXES: [&str; 4] = ["left_x", "left_y", "right_x", "right_y"];
/// Triggers rest a little above zero, and any value above zero counts as pressed.
const TRIGGER_REST: f32 = 0.1;

#[derive(Default)]
pub struct PadState {
    now: BTreeMap<(u8, &'static str), f32>,
}

impl PadState {
    /// A button or axis has this value now. Adds an event when that is news.
    pub fn set(&mut self, pad: u8, name: &str, value: f32, out: &mut Vec<InputEvent>) {
        let axis = AXES.iter().find(|a| **a == name);
        let Some(name) = axis.or(BUTTONS.iter().find(|b| **b == name)).copied() else { return };
        let value = if !value.is_finite() || (axis.is_none() && value < TRIGGER_REST) { 0.0 } else { value.clamp(-1.0, 1.0) };
        let old = self.now.get(&(pad, name)).copied().unwrap_or(0.0);
        // Noise of a resting stick would fill recordings; both ends are always reached.
        let end = value == 0.0 || value.abs() == 1.0;
        if value == old || (!end && (value - old).abs() < 0.004) {
            return;
        }
        self.now.insert((pad, name), value);
        out.push(Self::event(pad, name, value));
    }

    fn event(pad: u8, name: &str, value: f32) -> InputEvent {
        if AXES.contains(&name) {
            InputEvent::PadAxis { pad, axis: name.into(), value }
        } else {
            InputEvent::PadButton { pad, button: name.into(), value }
        }
    }

    /// The pad was unplugged: let go of everything on it.
    pub fn unplugged(&mut self, pad: u8, out: &mut Vec<InputEvent>) {
        self.now.retain(|(p, name), v| {
            if *p == pad && *v != 0.0 {
                out.push(Self::event(pad, name, 0.0));
            }
            *p != pad
        });
    }

    /// The game was told to release everything; whatever is still held counts anew.
    pub fn forget(&mut self) {
        self.now.clear();
    }
}

#[cfg(all(feature = "window", not(target_arch = "wasm32")))]
pub use native::Pads;

#[cfg(all(feature = "window", not(target_arch = "wasm32")))]
mod native {
    use super::PadState;
    use mote_core::input::InputEvent;
    use gilrs::{Axis, Button, EventType, GamepadId, Gilrs};

    pub const ALL: [Button; 16] = [
        Button::South, Button::East, Button::West, Button::North, Button::LeftTrigger, Button::RightTrigger, Button::LeftTrigger2, Button::RightTrigger2,
        Button::Select, Button::Start, Button::LeftThumb, Button::RightThumb, Button::DPadUp, Button::DPadDown, Button::DPadLeft, Button::DPadRight,
    ];

    pub struct Pads {
        gilrs: Option<Gilrs>,
        /// Pads by number, in the order they were plugged in; a free place is used again.
        slots: Vec<Option<GamepadId>>,
        state: PadState,
        focused: bool,
    }

    pub fn button(b: Button) -> Option<&'static str> {
        Some(match b {
            Button::South => "south",
            Button::East => "east",
            Button::West => "west",
            Button::North => "north",
            Button::LeftTrigger => "l1",
            Button::RightTrigger => "r1",
            Button::LeftTrigger2 => "l2",
            Button::RightTrigger2 => "r2",
            Button::Select => "select",
            Button::Start => "start",
            Button::LeftThumb => "l3",
            Button::RightThumb => "r3",
            Button::DPadUp => "up",
            Button::DPadDown => "down",
            Button::DPadLeft => "left",
            Button::DPadRight => "right",
            _ => return None,
        })
    }

    /// Name and direction: gilrs has y up, the engine has y down.
    pub fn axis(a: Axis) -> Option<(&'static str, f32)> {
        Some(match a {
            Axis::LeftStickX => ("left_x", 1.0),
            Axis::LeftStickY => ("left_y", -1.0),
            Axis::RightStickX => ("right_x", 1.0),
            Axis::RightStickY => ("right_y", -1.0),
            _ => return None,
        })
    }

    impl Pads {
        /// A computer on which gamepads cannot be read still plays.
        pub fn new() -> (Pads, Option<String>) {
            let (gilrs, problem) = match Gilrs::new() {
                Ok(g) => (Some(g), None),
                Err(gilrs::Error::NotImplemented(g)) => (Some(g), None),
                Err(e) => (None, Some(format!("gamepads do not work: {e}"))),
            };
            (Pads { gilrs, slots: vec![], state: PadState::default(), focused: true }, problem)
        }

        fn slot(&mut self, id: GamepadId) -> u8 {
            let at = self.slots.iter().position(|s| *s == Some(id)).unwrap_or_else(|| {
                let free = self.slots.iter().position(Option::is_none).unwrap_or(self.slots.len());
                self.slots.resize(self.slots.len().max(free + 1), None);
                self.slots[free] = Some(id);
                free
            });
            at as u8
        }

        /// Everything since the last call.
        pub fn poll(&mut self, focused: bool, out: &mut Vec<InputEvent>) {
            let Some(mut g) = self.gilrs.take() else { return };
            let back = focused && !self.focused;
            self.focused = focused;
            while let Some(e) = g.next_event() {
                let pad = self.slot(e.id);
                match e.event {
                    EventType::Disconnected => {
                        self.state.unplugged(pad, out);
                        self.slots[pad as usize] = None;
                    }
                    EventType::ButtonChanged(b, v, _) if focused => {
                        if let Some(b) = button(b) {
                            self.state.set(pad, b, v, out);
                        }
                    }
                    EventType::AxisChanged(a, v, _) if focused => {
                        if let Some((a, dir)) = axis(a) {
                            self.state.set(pad, a, v * dir, out);
                        }
                    }
                    _ => {}
                }
            }
            if back {
                // Held since before the window lost focus and still down.
                self.state.forget();
                let held: Vec<_> = g.gamepads().flat_map(|(id, p)| {
                    let axes = [Axis::LeftStickX, Axis::LeftStickY, Axis::RightStickX, Axis::RightStickY].into_iter().filter_map(axis_value(p));
                    let buttons = ALL.into_iter().filter_map(|b| Some((button(b)?, p.button_data(b)?.value())));
                    axes.chain(buttons).map(|(n, v)| (id, n, v)).collect::<Vec<_>>()
                }).collect();
                for (id, name, v) in held {
                    let pad = self.slot(id);
                    self.state.set(pad, name, v, out);
                }
            }
            self.gilrs = Some(g);
        }
    }

    fn axis_value(p: gilrs::Gamepad<'_>) -> impl FnMut(Axis) -> Option<(&'static str, f32)> + '_ {
        move |a| axis(a).map(|(n, dir)| (n, p.value(a) * dir))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changes_become_events() {
        let mut p = PadState::default();
        let mut out = vec![];
        p.set(0, "left_x", 0.001, &mut out);
        p.set(0, "l2", 0.04, &mut out);
        p.set(0, "paddle9", 1.0, &mut out);
        assert!(out.is_empty(), "noise: {out:?}");
        p.set(0, "south", 1.0, &mut out);
        p.set(0, "south", 1.0, &mut out);
        p.set(0, "left_y", -0.5, &mut out);
        p.set(1, "l2", 0.6, &mut out);
        assert_eq!(out.len(), 3);
        out.clear();
        p.unplugged(0, &mut out);
        assert_eq!(out, [InputEvent::PadAxis { pad: 0, axis: "left_y".into(), value: 0.0 }, InputEvent::PadButton { pad: 0, button: "south".into(), value: 0.0 }]);
        out.clear();
        p.forget();
        p.set(1, "l2", 0.6, &mut out);
        assert_eq!(out.len(), 1, "still held after coming back");
    }

    #[test]
    #[cfg(feature = "window")]
    fn every_name_can_be_reached() {
        use gilrs::Axis as A;
        assert_eq!(native::ALL.map(|b| native::button(b).unwrap()), BUTTONS);
        assert_eq!([A::LeftStickX, A::LeftStickY, A::RightStickX, A::RightStickY].map(|a| native::axis(a).unwrap().0), AXES);
    }
}
