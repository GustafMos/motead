//! Browsers: what `web/page.js` calls. The page owns devices and the frame loop; events come in
//! through the methods of [`Page`].

use crate::keys;
use crate::pads::{PadState, AXES, BUTTONS};
use crate::play::{Play, Scripted, Session};
use mote_core::input::{InputEvent, TouchPhase};
use mote_core::world::Level;
use mote_render::Renderer;
use mote_runtime::{Game, Options};
use mote_script::{BrowserBridge, CSharpHost};
use mote_core::saves::{read_info, User};
use mote_runtime::{decode_data, encode_data, MemoryStore, Storage, Store};
use std::rc::Rc;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = performance)]
    fn now() -> f64;
    /// Set by the page: keeps a crash report and tells the player.
    #[wasm_bindgen(js_namespace = globalThis, js_name = __moteCrash)]
    fn mote_crash(text: &str, replay: &str);
    /// The page has read the browser's database before the start, and writes it in the background.
    #[wasm_bindgen(js_namespace = __moteStore, js_name = names)]
    fn stored_names() -> Vec<String>;
    #[wasm_bindgen(js_namespace = __moteStore, js_name = get)]
    fn stored(name: &str) -> Option<Vec<u8>>;
    #[wasm_bindgen(js_namespace = __moteStore, js_name = put)]
    fn keep(name: &str, data: Vec<u8>);
    #[wasm_bindgen(js_namespace = __moteStore, js_name = remove)]
    fn forget(name: &str);
    #[wasm_bindgen(js_namespace = __moteStore, js_name = problems)]
    fn store_problems() -> Vec<String>;
}

struct WebStore;
impl Store for WebStore {
    fn user(&self) -> User {
        let mut u = User { data: stored("user.data").and_then(|b| decode_data(&b)).unwrap_or_default(), ..Default::default() };
        for n in stored_names() {
            if let (Some(slot), Some(Ok(i))) = (n.strip_suffix(".save"), stored(&n).map(|b| read_info(&b))) {
                u.saves.insert(slot.into(), i);
            }
        }
        u
    }
    fn read(&self, slot: &str) -> Result<Vec<u8>, String> {
        stored(&format!("{slot}.save")).ok_or(format!("there is no saved game `{slot}`"))
    }
    fn write(&self, slot: &str, data: Vec<u8>) {
        keep(&format!("{slot}.save"), data);
    }
    fn delete(&self, slot: &str) {
        forget(&format!("{slot}.save"));
    }
    fn write_data(&self, data: &std::collections::BTreeMap<String, mote_core::Value>) {
        keep("user.data", encode_data(data));
    }
    fn problems(&self) -> Vec<String> {
        store_problems()
    }
}

pub fn crashed(text: &str, replay: &str) {
    mote_crash(text, replay);
}

pub fn console(level: Level, line: &str) {
    let line = line.into();
    match level {
        Level::Error => web_sys::console::error_1(&line),
        Level::Warning => web_sys::console::warn_1(&line),
        _ => web_sys::console::log_1(&line),
    }
}

fn js(e: String) -> JsValue {
    js_sys::Error::new(&e).into()
}

#[wasm_bindgen]
pub struct Page {
    play: Play,
    pads: PadState,
    problem: Option<String>,
    canvas: web_sys::HtmlCanvasElement,
}

/// Open the game. With `scripts`, the page has awaited `startScripts` and `connectEngine` before.
/// `scripted` is the JSON of a [`Scripted`] run, or empty. `rewind`: megabytes for going back in time, which
/// costs time in every tick; only with the feature `tools`.
#[wasm_bindgen]
pub async fn start(canvas: web_sys::HtmlCanvasElement, names: Vec<String>, packs: Vec<js_sys::Uint8Array>, scripts: bool, scripted: String, rewind: u32) -> Result<Page, JsValue> {
    let scripted: Option<Scripted> = if scripted.is_empty() { None } else { Some(serde_json::from_str(&scripted).map_err(|e| js(e.to_string()))?) };
    let tools = cfg!(feature = "tools") && scripted.is_none();
    let store: Rc<dyn Store> = if scripted.is_some() { Rc::new(MemoryStore::default()) } else { Rc::new(WebStore) };
    let options = Options { store: Storage(store), date: if scripted.is_some() { || 0 } else { || (js_sys::Date::now() / 1000.0) as i64 }, clock: now, rewind_memory: if tools { (rewind as usize) << 20 } else { 0 }, ..Default::default() };
    let host = if scripts { Some(Rc::new(CSharpHost::new(BrowserBridge::new()).map_err(js)?)) } else { None };
    let packs = names.into_iter().zip(&packs).map(|(n, p)| (n, p.to_vec().into())).collect();
    let assets = Rc::new(mote_runtime::PackAssets::from_memory(packs).map_err(js)?);
    let game = Game::from_assets(assets, host, options).map_err(js)?;
    let (w, h) = (canvas.width(), canvas.height());
    let renderer = Renderer::new_for_surface(mote_render::wgpu::SurfaceTarget::Canvas(canvas.clone()), w, h, true).await.map_err(js)?;
    crate::crash::watch(&game, &renderer.adapter());
    let mut session = Session::new(game);
    session.renderer = Some(renderer);
    #[cfg(feature = "tools")]
    {
        session.live = true;
    }
    Ok(Page { play: Play::new(session, scripted), pads: PadState::default(), problem: None, canvas })
}

#[wasm_bindgen]
impl Page {
    /// Run and draw. False when the game has ended.
    pub fn frame(&mut self, seconds: f64) -> bool {
        match self.play.frame(seconds, true) {
            Ok(()) => self.problem = None,
            Err(e) if self.problem.as_ref() != Some(&e) => {
                self.play.warn("render", e.clone());
                self.problem = Some(e);
            }
            Err(_) => {}
        }
        !self.play.quit()
    }
    /// The browser took the graphics device away; call `recover` before the next frame.
    pub fn lost(&self) -> bool {
        self.play.session.renderer.as_ref().is_some_and(Renderer::is_lost)
    }
    pub async fn recover(&mut self) -> Result<(), JsValue> {
        match &mut self.play.session.renderer {
            Some(r) => r.recover_on(mote_render::wgpu::SurfaceTarget::Canvas(self.canvas.clone())).await.map_err(js),
            None => Ok(()),
        }
    }
    /// Draw less for a slow device: 0 is everything. False when there is nothing left to take away.
    pub fn set_detail(&mut self, level: usize) -> bool {
        let Some(d) = mote_render::Detail::LEVELS.get(level) else { return false };
        if let Some(r) = &mut self.play.session.renderer {
            r.detail = *d;
        }
        true
    }
    /// The page may be closed at any time from now on.
    pub fn leave(&mut self) {
        self.play.session.game.close();
    }
    /// New size of the canvas in real pixels, and how many of them make one pixel of the page.
    pub fn resize(&mut self, width: u32, height: u32, density: f32) {
        if let Some(r) = &mut self.play.session.renderer {
            r.density = density;
            r.resize(width, height);
        }
    }

    // ------------------------------------------------------------ input; positions in canvas pixels

    pub fn key(&mut self, code: &str, pressed: bool) {
        if let Some(k) = keys::from_code(code) {
            self.play.input(InputEvent::Key { key: k.into(), pressed });
        }
    }
    pub fn text(&mut self, text: String) {
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        if !text.is_empty() {
            self.play.input(InputEvent::Text { text });
        }
    }
    pub fn mouse(&mut self, x: f64, y: f64) {
        self.play.mouse_at(x, y);
    }
    pub fn push(&mut self, dx: f64, dy: f64) {
        self.play.mouse_pushed(dx, dy);
    }
    /// `button` as in `MouseEvent.button`.
    pub fn button(&mut self, button: u8, pressed: bool) {
        if let Some(b) = ["left", "middle", "right"].get(button as usize) {
            self.play.input(InputEvent::MouseButton { button: (*b).into(), pressed });
        }
    }
    /// Steps of a wheel, up is positive.
    pub fn wheel(&mut self, dx: f32, dy: f32) {
        self.play.input(InputEvent::Wheel { dx, dy });
    }
    /// `phase`: 0 start, 1 move, 2 end.
    pub fn touch(&mut self, id: f64, x: f64, y: f64, phase: u8) {
        let (x, y) = self.play.at(x, y);
        let phase = [TouchPhase::Start, TouchPhase::Move, TouchPhase::End][phase.min(2) as usize];
        self.play.input(InputEvent::Touch { id: id as u64, x, y, phase });
    }
    /// Whole state of a gamepad: 16 buttons and 4 axes in the browser's standard order; empty
    /// when it was unplugged.
    pub fn pad(&mut self, pad: u8, values: &[f32]) {
        let mut out = vec![];
        if values.is_empty() {
            self.pads.unplugged(pad, &mut out);
        }
        for (name, v) in BUTTONS.iter().chain(&AXES).zip(values) {
            self.pads.set(pad, name, *v, &mut out);
        }
        out.into_iter().for_each(|e| self.play.input(e));
    }
    pub fn release_all(&mut self) {
        self.pads.forget();
        self.play.input(InputEvent::ReleaseAll);
    }

    // ------------------------------------------------------------ what the page must show

    pub fn captured(&self) -> bool {
        self.play.captured()
    }
    pub fn cursor(&mut self) -> String {
        self.play.cursor().into()
    }
    pub fn wants_text(&mut self) -> bool {
        self.play.wants_text()
    }
    pub fn take_copied(&mut self) -> Option<String> {
        self.play.take_copied()
    }

    // ------------------------------------------------------------ sound

    /// Hold the sound while the page is hidden.
    pub fn suspend_sound(&mut self, on: bool) {
        self.play.suspend_sound(on);
    }
    /// The next samples: all of the left side, then all of the right.
    pub fn sound(&mut self, rate: u32, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames * 2];
        let (l, r) = out.split_at_mut(frames);
        self.play.session.game.audio(|_, a| {
            if !a.is_attached() {
                a.attach_output(rate);
            }
            a.render(l, r);
        });
        out
    }

    // ------------------------------------------------------------ tools

    /// Result of a scripted run once it has ended, as JSON.
    pub async fn report(&mut self) -> Option<String> {
        if !self.play.quit() {
            return None;
        }
        let picture = match &self.play.session.renderer {
            Some(r) => r.capture_async().await.ok(),
            None => None,
        };
        let (_, r) = self.play.scripted_report(picture.as_ref().map_or(&[], |p| &p.rgba))?;
        serde_json::to_string(&r).ok()
    }

    /// Run an agent command. `waited`: seconds since it was first asked. Answers
    /// `{pending: true}` when it must be asked again after the next frame.
    #[cfg(feature = "tools")]
    pub fn call(&mut self, cmd: &str, params: &str, waited: f64) -> Result<String, JsValue> {
        let params = serde_json::from_str(params).map_err(|e| js(format!("parameters are not JSON: {e}")))?;
        let s = &mut self.play.session;
        s.waited = waited;
        let r = s.handle(cmd, params);
        s.waited = 0.0;
        let r = r.map_err(js)?;
        Ok(serde_json::json!({"pending": r.pending, "body": r.body}).to_string())
    }
}
