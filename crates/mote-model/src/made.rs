//! Models that are made while the game runs, from a text of `mote-kit`: a person as a player put them together.
//! Each lives in memory under `made/`, named after its text, so the same description is the same file on every
//! computer and nothing about it ever changes.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};

enum State {
    Pending,
    Done(Result<Arc<[u8]>, String>),
}

static MADE: Mutex<Option<HashMap<String, State>>> = Mutex::new(None);
/// Those that were built are read beside the game too: a head for close up has tens of thousands of points and large pictures.
static READ: Mutex<Option<HashMap<String, crate::Model>>> = Mutex::new(None);
static DONE: Condvar = Condvar::new();

/// The path under which the model of this description is, or will be in a moment. It is built beside the
/// game, so nothing stops meanwhile; see [`ready`].
pub fn make(text: &str) -> String {
    // FNV-1a.
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    let path = format!("made/{hash:016x}.glb");
    let new = {
        let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
        let made = made.get_or_insert_with(HashMap::new);
        !made.contains_key(&path) && made.insert(path.clone(), State::Pending).is_none()
    };
    if new {
        let (text, path) = (text.to_string(), path.clone());
        let build = move || {
            let result = std::panic::catch_unwind(|| {
                let bytes: Arc<[u8]> = mote_kit::build(&text).map(Arc::from).map_err(|e| e.to_string())?;
                if let Ok(mut m) = crate::load::load(&crate::One(&path, bytes.clone()), &path, true) {
                    m.smaller = m.images.iter().map(|i| i.smaller()).collect();
                    READ.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(path.clone(), m);
                }
                Ok(bytes)
            }).unwrap_or_else(|_| Err("mote-kit failed on this description".into()));
            MADE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(path, State::Done(result));
            DONE.notify_all();
        };
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(build);
        // A page has no second thread.
        #[cfg(target_arch = "wasm32")]
        build();
    }
    path
}

/// Whether the model at this path can be shown without waiting for it.
pub fn ready(path: &str) -> bool {
    !matches!(MADE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(path)), Some(State::Pending))
}

/// Free the bytes of a model. One that is still being built stays.
pub(crate) fn forget(path: &str) {
    take(path);
    if let Some(m) = MADE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        m.retain(|p, s| p != path || matches!(s, State::Pending));
    }
}

/// The model itself, once; whoever asks later gets the bytes.
pub(crate) fn take(path: &str) -> Option<crate::Model> {
    READ.lock().unwrap_or_else(|e| e.into_inner()).as_mut()?.remove(path)
}

/// The bytes of a made model, waiting for them if they are still being built.
pub(crate) fn read(path: &str) -> Result<Arc<[u8]>, String> {
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        match made.as_ref().and_then(|m| m.get(path)) {
            Some(State::Done(r)) => return r.clone(),
            Some(State::Pending) => made = DONE.wait(made).unwrap_or_else(|e| e.into_inner()),
            None => return Err(format!("{path}: nothing was made under this name; call models.make first")),
        }
    }
}

#[cfg(test)]
mod tests {
    use mote_core::{AssetSource, MemoryAssets};
    use std::rc::Rc;

    #[test]
    fn a_person_made_while_running_loads_as_a_model() {
        let text = r#"{"kind": "person", "figure": 0.5, "outfit": "town", "triangles": 1000, "light": 1.5}"#;
        let path = super::make(text);
        assert_eq!(path, super::make(text), "the same text is the same model");
        let none: Rc<dyn AssetSource> = Rc::new(MemoryAssets::new(&[]));
        let model = crate::load(&none, &path).expect("made");
        assert!(super::ready(&path));
        assert!(model.human.is_ok(), "moves of people fit it");
        assert!(crate::load(&none, "made/0000000000000000.glb").is_err());
    }
}
