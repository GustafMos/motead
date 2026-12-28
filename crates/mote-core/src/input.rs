//! Input state. Devices, agents and replays all feed the same `InputEvent`s, so a recorded
//! event list reproduces a session exactly.

use glam::Vec2;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Buttons of a gamepad, in the order of the browsers' standard gamepad.
pub const PAD: [&str; 16] = ["south", "east", "west", "north", "l1", "r1", "l2", "r2", "select", "start", "l3", "r3", "up", "down", "left", "right"];
/// Sticks; y is down.
pub const AXES: [&str; 4] = ["left_x", "left_y", "right_x", "right_y"];
pub const MOUSE: [&str; 3] = ["left", "right", "middle"];
pub const WHEEL: [&str; 2] = ["up", "down"];
/// Physical keys besides `A` to `Z`, `Digit0` to `Digit9` and `F1` to `F35`: the W3C codes that
/// windows and browsers can deliver.
pub const KEYS: &[&str] = &[
    "Space", "Enter", "Escape", "Tab", "Backspace", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "ShiftLeft", "ShiftRight", "ControlLeft", "ControlRight", "AltLeft", "AltRight", "MetaLeft",
    "MetaRight", "Delete", "Insert", "Home", "End", "PageUp", "PageDown", "CapsLock", "Minus", "Equal", "Comma", "Period", "Slash", "Semicolon", "Quote", "Backquote", "BracketLeft", "BracketRight",
    "Backslash", "Numpad0", "Numpad1", "Numpad2", "Numpad3", "Numpad4", "Numpad5", "Numpad6", "Numpad7", "Numpad8", "Numpad9", "NumpadAdd", "NumpadSubtract", "NumpadMultiply", "NumpadDivide",
    "NumpadDecimal", "NumpadEnter", "NumpadEqual", "NumpadComma", "ContextMenu", "PrintScreen", "ScrollLock", "Pause", "NumLock",
    // Rare: other layouts, media keys and old terminals.
    "IntlBackslash", "IntlRo", "IntlYen", "Convert", "NonConvert", "KanaMode", "Lang1", "Lang2", "Lang3", "Lang4", "Lang5", "Hiragana", "Katakana", "Help", "Fn", "FnLock", "NumpadBackspace",
    "NumpadClear", "NumpadClearEntry", "NumpadHash", "NumpadStar", "NumpadMemoryAdd", "NumpadMemoryClear", "NumpadMemoryRecall", "NumpadMemoryStore", "NumpadMemorySubtract", "NumpadParenLeft",
    "NumpadParenRight", "NumpadChangeSign", "BrowserBack", "BrowserFavorites", "BrowserForward", "BrowserHome", "BrowserRefresh", "BrowserSearch", "BrowserStop", "Eject", "LaunchApp1", "LaunchApp2",
    "LaunchControlPanel", "LaunchMail", "LaunchMediaPlayer", "LaunchScreenSaver", "LaunchAssistant", "MailForward", "MailReply", "MailSend", "MediaFastForward", "MediaPause", "MediaPlay",
    "MediaPlayPause", "MediaRecord", "MediaRewind", "MediaSelect", "MediaStop", "MediaTrackNext", "MediaTrackPrevious", "Power", "Sleep", "WakeUp", "AudioVolumeDown", "AudioVolumeMute",
    "AudioVolumeUp", "VolumeDown", "VolumeMute", "VolumeUp", "BrightnessDown", "BrightnessUp", "DisplayToggleIntExt", "KeyboardLayoutSelect", "MicrophoneMuteToggle", "PrivacyScreenToggle",
    "SelectTask", "ShowAllWindows", "ZoomToggle", "Meta", "Hyper", "Super", "Turbo", "Abort", "Resume", "Suspend", "Again", "Copy", "Cut", "Find", "Open", "Paste", "Props", "Select", "Undo",
];

/// Every name that a binding can have, for people.
pub const NAMES: &str = "\
key:     A to Z, Digit0 to Digit9, F1 to F35, Space Enter Escape Tab Backspace Delete Insert Home End PageUp PageDown
         ArrowLeft ArrowRight ArrowUp ArrowDown ShiftLeft ShiftRight ControlLeft ControlRight AltLeft AltRight MetaLeft MetaRight
         Minus Equal Comma Period Slash Semicolon Quote Backquote BracketLeft BracketRight Backslash CapsLock
         Numpad0 to Numpad9, NumpadAdd NumpadSubtract NumpadMultiply NumpadDivide NumpadDecimal NumpadEnter
         and the rarer W3C codes. A key is its place on a US keyboard, whatever is printed on it.
mouse:   left right middle
wheel:   up down
pad:     south east west north (A B X Y on an Xbox pad), l1 r1 (shoulders), l2 r2 (triggers), l3 r3 (sticks pressed),
         select start, up down left right (the cross)
axis:    left_x- left_x+ left_y- left_y+ right_x- right_x+ right_y- right_y+; y+ is down";

/// The name of a key however it is written: `w`, `KeyW`, `5`, `shift`, `esc`.
pub fn key_name(s: &str) -> Option<String> {
    let s = s.trim();
    if KEYS.contains(&s) {
        return Some(s.into());
    }
    let low = s.to_ascii_lowercase();
    let alias = match low.as_str() {
        "shift" => "ShiftLeft",
        "ctrl" | "control" => "ControlLeft",
        "alt" => "AltLeft",
        "meta" | "super" | "win" | "cmd" | "command" | "osleft" | "superleft" => "MetaLeft",
        "osright" | "superright" => "MetaRight",
        "esc" => "Escape",
        "return" => "Enter",
        "del" => "Delete",
        "spacebar" => "Space",
        "leftarrow" => "ArrowLeft",
        "rightarrow" => "ArrowRight",
        "uparrow" => "ArrowUp",
        "downarrow" => "ArrowDown",
        _ => "",
    };
    if !alias.is_empty() {
        return Some(alias.into());
    }
    if let Some(k) = KEYS.iter().find(|k| k.eq_ignore_ascii_case(s)) {
        return Some(k.to_string());
    }
    let one = |t: &str| t.chars().next().filter(|_| t.len() == 1);
    if let Some(c) = one(&low).or(low.strip_prefix("key").and_then(one)).filter(char::is_ascii_alphabetic) {
        return Some(c.to_ascii_uppercase().into());
    }
    if let Some(d) = one(&low).or(low.strip_prefix("digit").and_then(one)).filter(char::is_ascii_digit) {
        return Some(format!("Digit{d}"));
    }
    let f = low.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=35).contains(n));
    f.map(|n| format!("F{n}"))
}

/// Check a binding such as `key:Space`, `pad:south` or `axis:left_x-`. The error names the closest
/// valid one, because an unknown name would never be pressed.
pub fn check_binding(b: &str) -> Result<(), String> {
    let Some((kind, name)) = b.split_once(':').filter(|(k, _)| ["key", "mouse", "pad", "axis", "wheel"].contains(k)) else {
        let hint = key_name(b).map(|k| format!(". Did you mean `key:{k}`?")).unwrap_or_default();
        return Err(format!("`{b}` must start with key:, mouse:, pad:, axis: or wheel:{hint}"));
    };
    let bare = name.trim_end_matches(['+', '-']);
    let low = name.to_ascii_lowercase().replace([' ', '-', '+'], "_");
    let pad = match low.trim_matches('_') {
        "a" | "cross" => "south",
        "b" | "circle" => "east",
        "x" | "square" => "west",
        "y" | "triangle" => "north",
        "lb" | "left_shoulder" | "left_bumper" => "l1",
        "rb" | "right_shoulder" | "right_bumper" => "r1",
        "lt" | "zl" | "left_trigger" => "l2",
        "rt" | "zr" | "right_trigger" => "r2",
        "ls" | "left_stick" | "left_thumb" => "l3",
        "rs" | "right_stick" | "right_thumb" => "r3",
        "back" | "share" | "view" => "select",
        "menu" | "options" => "start",
        n => PAD.iter().find(|p| **p == n || n.strip_prefix("dpad").is_some_and(|d| d.trim_matches('_') == **p)).copied().unwrap_or(""),
    };
    let near = |list: &[&str]| crate::registry::suggest(name, list.iter().copied()).map(|n| format!("{kind}:{n}"));
    let (ok, hint, all) = match kind {
        "key" => (key_name(name).as_deref() == Some(name), key_name(name).map(|k| format!("key:{k}")).or_else(|| near(KEYS)), "Keys are named by place: `A`, `Digit1`, `Space`, `ArrowLeft`, `ShiftLeft`".to_string()),
        "mouse" => (MOUSE.contains(&name), near(&MOUSE), format!("There are {}", MOUSE.join(", "))),
        "wheel" => (WHEEL.contains(&name), near(&WHEEL), format!("There are {}", WHEEL.join(", "))),
        "pad" => (PAD.contains(&name), if pad.is_empty() { near(&PAD) } else { Some(format!("pad:{pad}")) }, format!("There are {}", PAD.join(", "))),
        _ => {
            let axis = AXES.iter().find(|a| **a == bare.to_ascii_lowercase());
            let sign = if name.ends_with('-') { '-' } else { '+' };
            let hint = axis.map(|a| format!("axis:{a}{sign}")).or_else(|| (!pad.is_empty() && pad.len() == 2).then(|| format!("pad:{pad}"))).or_else(|| crate::registry::suggest(bare, AXES).map(|a| format!("axis:{a}{sign}")));
            (AXES.contains(&bare) && name.len() <= bare.len() + 1, hint, format!("There are {}, each with `-` or `+` for its direction", AXES.join(", ")))
        }
    };
    if ok {
        return Ok(());
    }
    let what = match kind { "key" => "key", "pad" => "button of a gamepad", "axis" => "stick axis", "wheel" => "direction of the wheel", _ => "mouse button" };
    Err(format!("`{b}` is no {what}. {}", hint.map(|h| format!("Did you mean `{h}`?")).unwrap_or(all)))
}

/// One input change. Serialised in replays and accepted by the agent `input` command.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InputEvent {
    /// Physical key by W3C code name without prefix: `A`, `Space`, `ArrowLeft`, `ShiftLeft`, `Digit1`.
    Key { key: String, pressed: bool },
    /// Window position in UI pixels, and relative motion for captured mice.
    MouseMove { x: f32, y: f32, #[serde(default)] dx: f32, #[serde(default)] dy: f32 },
    /// `left`, `right` or `middle`.
    MouseButton { button: String, pressed: bool },
    Wheel { #[serde(default)] dx: f32, dy: f32 },
    /// `south east west north l1 r1 l2 r2 select start l3 r3 up down left right`, value 0..1.
    PadButton { #[serde(default)] pad: u8, button: String, value: f32 },
    /// `left_x left_y right_x right_y`, value -1..1, y down.
    PadAxis { #[serde(default)] pad: u8, axis: String, value: f32 },
    Touch { id: u64, x: f32, y: f32, phase: TouchPhase },
    /// Typed text for UI inputs.
    Text { text: String },
    /// Press an action directly, without a device. Strength 0 releases it.
    Action { action: String, strength: f32 },
    /// Visible area in UI pixels. Hosts send it when it changes, which happens with the stretch
    /// mode `expand`; before that it is the design size.
    Screen { width: f32, height: f32 },
    /// News from a service outside of the game, such as Steam, for the module of that name. Scripts do
    /// not see it in `_Input`.
    Service { name: String, data: serde_json::Value },
    /// Release everything, for example when the window loses focus.
    ReleaseAll,
    /// Something a player wants in the shared game. On every computer in the same beat.
    Order(crate::net::Order),
    /// The shared game stands still in this tick, see `net.rs`.
    Waiting,
    /// The connection to the other players changed.
    Link(Box<crate::net::Link>),
    /// Something changed in the voice chat.
    Voice(Box<crate::net::Voice>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TouchPhase {
    Start,
    Move,
    End,
}

/// Input state during one tick.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Input {
    /// Bindings by action: `key:Space`, `mouse:left`, `pad:south`, `axis:left_x-`, `wheel:up`.
    pub bindings: BTreeMap<String, Vec<String>>,
    pub deadzone: f32,
    /// Active sources and their strength, keyed as in `bindings`.
    down: BTreeMap<String, f32>,
    forced: BTreeMap<String, f32>,
    actions: BTreeMap<String, f32>,
    previous: BTreeMap<String, f32>,
    /// Pressed and released within one tick still counts as pressed once.
    tapped: BTreeSet<String>,
    /// Sources pressed this tick.
    taps: BTreeSet<String>,
    /// Sources used up by the UI: invisible to actions until released.
    blocked: BTreeSet<String>,
    pub mouse: Vec2,
    pub mouse_delta: Vec2,
    pub wheel: Vec2,
    pub touches: BTreeMap<u64, (f32, f32)>,
    /// See `InputEvent::Screen`.
    pub screen: Option<(f32, f32)>,
    /// Script request: hide and lock the mouse.
    pub mouse_captured: bool,
    /// Ticks in which the shared game went on, see `net.rs`.
    #[serde(default)]
    pub beat: u64,
    #[serde(default, skip_serializing_if = "is_plain")]
    pub link: crate::net::Link,
    #[serde(default, skip_serializing_if = "is_silent")]
    pub voice: crate::net::Voice,
    /// Events of this tick, for `_Input` and the UI.
    pub events: Vec<InputEvent>,
}

fn is_silent(v: &crate::net::Voice) -> bool {
    *v == Default::default()
}
fn is_plain(l: &crate::net::Link) -> bool {
    *l == Default::default()
}

impl Input {
    pub fn new(bindings: BTreeMap<String, Vec<String>>, deadzone: f32) -> Self {
        Input { bindings, deadzone, ..Default::default() }
    }

    /// Start a tick: apply this tick's events and work out action states.
    pub fn begin_tick(&mut self, events: Vec<InputEvent>) {
        self.previous = std::mem::take(&mut self.actions);
        self.tapped.clear();
        self.mouse_delta = Vec2::ZERO;
        self.wheel = Vec2::ZERO;
        self.down.retain(|k, _| !k.starts_with("wheel:"));
        let mut taps = BTreeSet::new();
        for e in &events {
            self.apply(e, &mut taps);
        }
        self.events = events;
        let down = &self.down;
        self.blocked.retain(|b| down.contains_key(b));
        self.taps = taps;
        self.update_actions();
    }

    /// Hide a source such as `mouse:left` or `key:Space` from game actions until it is released.
    /// The UI calls this for input it has handled.
    pub fn block(&mut self, source: &str) {
        self.blocked.insert(source.into());
        self.tapped.clear();
        self.actions.clear();
        self.update_actions();
    }

    /// The UI has used this source up; it is not meant for the game.
    pub fn is_blocked(&self, source: &str) -> bool {
        self.blocked.contains(source)
    }

    fn update_actions(&mut self) {
        let taps = &self.taps;
        for (action, binds) in &self.bindings {
            let mut s = self.forced.get(action).copied().unwrap_or(0.0);
            for b in binds {
                s = s.max(self.source_strength(b));
                if taps.contains(b) && !self.blocked.contains(b) {
                    self.tapped.insert(action.clone());
                }
            }
            if taps.contains(&format!("action:{action}")) {
                self.tapped.insert(action.clone());
            }
            if s > 0.0 {
                self.actions.insert(action.clone(), s);
            }
        }
    }

    fn source_strength(&self, binding: &str) -> f32 {
        if self.blocked.contains(binding) { 0.0 } else { self.raw_strength(binding) }
    }

    fn raw_strength(&self, binding: &str) -> f32 {
        let Some(axis) = binding.strip_prefix("axis:") else { return self.down.get(binding).copied().unwrap_or(0.0) };
        let (name, sign) = match axis.strip_suffix('-') {
            Some(n) => (n, -1.0),
            None => (axis.trim_end_matches('+'), 1.0),
        };
        let v = self.down.get(&format!("axis:{name}")).copied().unwrap_or(0.0) * sign;
        if v > self.deadzone { ((v - self.deadzone) / (1.0 - self.deadzone)).min(1.0) } else { 0.0 }
    }

    fn set(&mut self, key: String, value: f32, taps: &mut BTreeSet<String>) {
        if value > 0.0 {
            taps.insert(key.clone());
            self.down.insert(key, value);
        } else {
            self.down.remove(&key);
        }
    }

    fn apply(&mut self, e: &InputEvent, taps: &mut BTreeSet<String>) {
        match e {
            InputEvent::Key { key, pressed } => self.set(format!("key:{key}"), *pressed as u8 as f32, taps),
            InputEvent::MouseMove { x, y, dx, dy } => {
                self.mouse = Vec2::new(*x, *y);
                self.mouse_delta += Vec2::new(*dx, *dy);
            }
            InputEvent::MouseButton { button, pressed } => self.set(format!("mouse:{button}"), *pressed as u8 as f32, taps),
            InputEvent::Wheel { dx, dy } => {
                self.wheel += Vec2::new(*dx, *dy);
                if *dy != 0.0 {
                    self.set(if *dy > 0.0 { "wheel:up" } else { "wheel:down" }.into(), 1.0, taps);
                }
            }
            InputEvent::PadButton { button, value, .. } => self.set(format!("pad:{button}"), *value, taps),
            InputEvent::PadAxis { axis, value, .. } => {
                self.down.insert(format!("axis:{axis}"), *value);
            }
            InputEvent::Touch { id, x, y, phase } => match phase {
                TouchPhase::End => {
                    self.touches.remove(id);
                }
                _ => {
                    self.touches.insert(*id, (*x, *y));
                }
            },
            InputEvent::Text { .. } | InputEvent::Service { .. } => {}
            InputEvent::Link(l) => self.link = (**l).clone(),
            InputEvent::Voice(v) => self.voice = (**v).clone(),
            InputEvent::Order(_) | InputEvent::Waiting => {}
            InputEvent::Screen { width, height } => self.screen = Some((width.max(1.0), height.max(1.0))),
            InputEvent::Action { action, strength } => {
                if *strength > 0.0 {
                    taps.insert(format!("action:{action}"));
                    self.forced.insert(action.clone(), strength.min(1.0));
                } else {
                    self.forced.remove(action);
                }
            }
            InputEvent::ReleaseAll => {
                self.down.clear();
                self.forced.clear();
                self.touches.clear();
            }
        }
    }

    pub fn strength(&self, action: &str) -> f32 {
        self.actions.get(action).copied().unwrap_or(0.0)
    }
    pub fn pressed(&self, action: &str) -> bool {
        self.actions.contains_key(action)
    }
    pub fn just_pressed(&self, action: &str) -> bool {
        !self.previous.contains_key(action) && (self.pressed(action) || self.tapped.contains(action))
    }
    pub fn just_released(&self, action: &str) -> bool {
        (self.previous.contains_key(action) || self.tapped.contains(action)) && !self.pressed(action)
    }
    /// Movement vector with length at most 1; +y is down, as in Godot's `Input.get_vector`.
    pub fn vector(&self, left: &str, right: &str, up: &str, down: &str) -> Vec2 {
        let v = Vec2::new(self.strength(right) - self.strength(left), self.strength(down) - self.strength(up));
        if v.length_squared() > 1.0 { v.normalize() } else { v }
    }
    /// For the UI itself: strength of a source whether or not it is blocked, and whether it was
    /// pressed during this tick. `action:name` asks for actions pressed without a device.
    pub fn raw(&self, source: &str) -> (f32, bool) {
        let down = match source.strip_prefix("action:") {
            Some(a) => self.forced.get(a).copied().unwrap_or(0.0),
            None => self.raw_strength(source),
        };
        (down, self.taps.contains(source))
    }
    /// State of one source written as in a binding, such as `key:Space`.
    pub fn source(&self, binding: &str) -> f32 {
        self.source_strength(binding)
    }
    pub fn active_actions(&self) -> impl Iterator<Item = (&str, f32)> {
        self.actions.iter().map(|(k, v)| (k.as_str(), *v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrong_names_are_refused_with_the_right_one() {
        for ok in ["key:A", "key:Digit7", "key:F12", "key:NumpadEnter", "key:IntlBackslash", "mouse:middle", "wheel:up", "pad:r1", "axis:left_y-", "axis:right_x"] {
            assert_eq!(check_binding(ok), Ok(()));
        }
        for (bad, hint) in [
            ("pad:rb", "`pad:r1`"), ("pad:right_shoulder", "`pad:r1`"), ("pad:a", "`pad:south`"), ("pad:dpad_up", "`pad:up`"), ("pad:nroth", "`pad:north`"), ("key:w", "`key:W`"), ("key:KeyW", "`key:W`"),
            ("key:Esc", "`key:Escape`"), ("key:Spcae", "`key:Space`"), ("key:1", "`key:Digit1`"), ("key:F40", "named by place"), ("axis:l2+", "`pad:l2`"), ("axis:Left_X-", "`axis:left_x-`"),
            ("axis:foo", "left_x"), ("mouse:1", "middle"), ("wheel:upp", "`wheel:up`"), ("space", "`key:Space`"), ("axis:left_x+-", "`axis:left_x-`"),
        ] {
            let e = check_binding(bad).unwrap_err();
            assert!(e.contains(hint), "{bad}: {e}");
        }
    }
}
