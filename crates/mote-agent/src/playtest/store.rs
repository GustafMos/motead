//! Where notes and pictures go. On computers a thread writes them, so the game never waits for
//! the disk or for PNG compression; in a browser they stay in memory for `playtest_report`.

use mote_render::{encode_png, Image};
use std::collections::BTreeMap;

pub enum Job {
    Append(String, String),
    Write(String, Vec<u8>),
    Replay(String, Box<mote_runtime::Replay>),
    /// Save a picture, and hand back a small one for Claude.
    Picture { id: u64, file: String, image: Image },
    /// Save a picture and nothing else.
    Keep(String, Image),
}

/// Largest width of saved pictures, and of those sent to Claude.
const SAVED: u32 = 1280;
const SENT: u32 = 800;

/// Average whole blocks of pixels, enough for looking at.
pub fn shrink(i: &Image, width: u32) -> Image {
    if i.width <= width {
        return Image { width: i.width, height: i.height, rgba: i.rgba.clone() };
    }
    let (w, h) = (width, (i.height as u64 * width as u64 / i.width as u64).max(1) as u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let (y0, y1) = (y * i.height / h, ((y + 1) * i.height).div_ceil(h).min(i.height));
        for x in 0..w {
            let (x0, x1) = (x * i.width / w, ((x + 1) * i.width).div_ceil(w).min(i.width));
            let mut sum = [0u32; 4];
            for sy in y0..y1 {
                let row = (sy * i.width) as usize * 4;
                for p in i.rgba[row + x0 as usize * 4..row + x1 as usize * 4].chunks_exact(4) {
                    sum.iter_mut().zip(p).for_each(|(s, v)| *s += *v as u32);
                }
            }
            let n = (y1 - y0) * (x1 - x0);
            rgba.extend(sum.map(|s| (s / n) as u8));
        }
    }
    Image { width: w, height: h, rgba }
}

fn picture(image: &Image) -> (Vec<u8>, Vec<u8>) {
    let big = shrink(image, SAVED);
    let small = shrink(&big, SENT);
    (encode_png(&big).unwrap_or_default(), encode_png(&small).unwrap_or_default())
}

#[cfg(target_arch = "wasm32")]
#[derive(Default)]
pub struct Store {
    pub files: BTreeMap<String, Vec<u8>>,
    done: Vec<(u64, Vec<u8>)>,
}

#[cfg(target_arch = "wasm32")]
impl Store {
    pub fn put(&mut self, j: Job) {
        match j {
            Job::Append(f, t) => self.files.entry(f).or_default().extend(t.as_bytes()),
            Job::Write(f, d) => {
                self.files.insert(f, d);
            }
            Job::Replay(f, r) => {
                self.files.insert(f, serde_json::to_vec(&r).unwrap_or_default());
            }
            Job::Picture { id, file, image } => {
                let (big, small) = picture(&image);
                self.files.insert(file, big);
                self.done.push((id, small));
            }
            Job::Keep(file, image) => {
                self.files.insert(file, encode_png(&shrink(&image, SAVED)).unwrap_or_default());
            }
        }
    }
    pub fn pictures(&mut self) -> Vec<(u64, Vec<u8>)> {
        std::mem::take(&mut self.done)
    }
    pub fn problem(&mut self) -> Option<String> {
        None
    }
    pub fn close(&mut self) {}
}

#[cfg(not(target_arch = "wasm32"))]
pub struct Store {
    pub dir: std::path::PathBuf,
    jobs: Option<std::sync::mpsc::Sender<Job>>,
    done: std::sync::mpsc::Receiver<Result<(u64, Vec<u8>), String>>,
    thread: Option<std::thread::JoinHandle<()>>,
    problem: Option<String>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Store {
    pub fn new(dir: std::path::PathBuf) -> Result<Store, String> {
        std::fs::create_dir_all(dir.join("shots")).map_err(|e| format!("{}: {e}", dir.display()))?;
        let (jobs, todo) = std::sync::mpsc::channel::<Job>();
        let (tx, done) = std::sync::mpsc::channel();
        let to = dir.clone();
        let thread = std::thread::spawn(move || {
            while let Ok(first) = todo.recv() {
                // Of several versions of a file only the last one matters.
                let mut list = vec![first];
                list.extend(todo.try_iter());
                let last: BTreeMap<String, usize> = list.iter().enumerate().filter_map(|(i, j)| if let Job::Write(f, _) = j { Some((f.clone(), i)) } else { None }).collect();
                for (i, j) in list.into_iter().enumerate() {
                    let r = match j {
                        Job::Write(f, _) if last[&f] != i => Ok(()),
                        Job::Write(f, d) => write(&to.join(f), &d),
                        Job::Replay(f, r) => write(&to.join(f), &serde_json::to_vec(&r).unwrap_or_default()),
                        Job::Append(f, t) => std::fs::OpenOptions::new().create(true).append(true).open(to.join(f)).and_then(|mut o| std::io::Write::write_all(&mut o, t.as_bytes())),
                        Job::Picture { id, file, image } => {
                            let (big, small) = picture(&image);
                            let _ = tx.send(Ok((id, small)));
                            write(&to.join(file), &big)
                        }
                        Job::Keep(file, image) => write(&to.join(file), &encode_png(&shrink(&image, SAVED)).unwrap_or_default()),
                    };
                    if let Err(e) = r {
                        let _ = tx.send(Err(format!("{}: {e}", to.display())));
                    }
                }
            }
        });
        Ok(Store { dir, jobs: Some(jobs), done, thread: Some(thread), problem: None })
    }

    pub fn put(&mut self, j: Job) {
        if let Some(t) = &self.jobs {
            let _ = t.send(j);
        }
    }
    /// Small versions of saved pictures that are ready.
    pub fn pictures(&mut self) -> Vec<(u64, Vec<u8>)> {
        let mut out = vec![];
        for r in self.done.try_iter() {
            match r {
                Ok(p) => out.push(p),
                Err(e) => self.problem = Some(e),
            }
        }
        out
    }
    pub fn problem(&mut self) -> Option<String> {
        self.problem.take()
    }
    /// Wait until everything is written.
    pub fn close(&mut self) {
        self.jobs = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Aside first, so that a reader never sees half a file.
#[cfg(not(target_arch = "wasm32"))]
fn write(to: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    let mut tmp = to.as_os_str().to_owned();
    tmp.push("~");
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, to)
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for Store {
    fn drop(&mut self) {
        self.close();
    }
}
