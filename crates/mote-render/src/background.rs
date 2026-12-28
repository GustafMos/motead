//! Pipelines made while the game goes on. A driver takes from a few milliseconds to seconds for one, and a picture that
//! waited for it would stand still. See [`crate::Renderer::set_background`].

#[cfg(not(target_arch = "wasm32"))]
pub use threads::Background;

/// A browser has no second thread to give, and its graphics objects stay on the one they were made on.
#[cfg(target_arch = "wasm32")]
pub struct Background<K, R>(std::marker::PhantomData<(K, R)>);

#[cfg(target_arch = "wasm32")]
impl<K, R> Background<K, R> {
    #[allow(dead_code)]
    pub fn new() -> Option<Self> {
        None
    }
    pub fn ask(&mut self, _: K, _: impl FnOnce() -> Box<dyn FnOnce() -> R>) {}
    pub fn ready(&mut self) -> Vec<(K, R)> {
        Vec::new()
    }
    pub fn waiting(&self) -> usize {
        0
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod threads {
    use std::collections::HashSet;
    use std::hash::Hash;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;

    type Job<R> = Box<dyn FnOnce() -> R + Send>;

    /// A few threads that make things by key, each once.
    pub struct Background<K, R> {
        jobs: Option<Sender<(K, Job<R>)>>,
        made: Receiver<(K, Option<R>)>,
        asked: HashSet<K>,
        stop: Arc<AtomicBool>,
        threads: Vec<JoinHandle<()>>,
    }

    impl<K: Copy + Eq + Hash + Send + 'static, R: Send + 'static> Background<K, R> {
        /// None where no thread can be started, as in a browser.
        pub fn new() -> Option<Self> {
            let (jobs, todo) = channel::<(K, Job<R>)>();
            let (done, made) = channel();
            let todo = Arc::new(Mutex::new(todo));
            let stop = Arc::new(AtomicBool::new(false));
            // Half of the computer, so that the game keeps its pace beside them.
            let count = std::thread::available_parallelism().map_or(1, |n| n.get() / 2).clamp(1, 6);
            let threads: Vec<_> = (0..count).filter_map(|_| {
                let (todo, done, stop) = (todo.clone(), done.clone(), stop.clone());
                std::thread::Builder::new().name("pipelines".into()).spawn(move || loop {
                    let next = todo.lock().unwrap_or_else(|e| e.into_inner()).recv();
                    let Ok((key, job)) = next else { break };
                    if stop.load(Relaxed) {
                        break;
                    }
                    // One that fails must not take the thread with it, nor be waited for.
                    let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).ok();
                    if done.send((key, made)).is_err() {
                        break;
                    }
                }).ok()
            }).collect();
            (!threads.is_empty()).then(|| Background { jobs: Some(jobs), made, asked: HashSet::new(), stop, threads })
        }

        /// Make it, unless that was asked for before.
        pub fn ask(&mut self, key: K, job: impl FnOnce() -> Box<dyn FnOnce() -> R + Send>) {
            if self.asked.insert(key) {
                if let Some(j) = &self.jobs {
                    let _ = j.send((key, job()));
                }
            }
        }

        /// What is ready since the last time. One that failed stays asked for, and is not tried again.
        pub fn ready(&mut self) -> Vec<(K, R)> {
            let ready: Vec<_> = self.made.try_iter().filter_map(|(k, r)| Some((k, r?))).collect();
            for (k, _) in &ready {
                self.asked.remove(k);
            }
            ready
        }

        pub fn waiting(&self) -> usize {
            self.asked.len()
        }
    }

    impl<K, R> Drop for Background<K, R> {
        fn drop(&mut self) {
            // What is being made is finished: a program that ends while the driver compiles may crash.
            self.stop.store(true, Relaxed);
            self.jobs = None;
            for t in self.threads.drain(..) {
                let _ = t.join();
            }
        }
    }
}
