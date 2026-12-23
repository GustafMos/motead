//! The door for agents outside the process: HTTP on 127.0.0.1 with a secret token.
//!
//! `POST /mcp` speaks MCP, `POST /call` takes `{"cmd": "...", "params": {...}}` and answers
//! `{"ok": true, "text": ..., "images": [{"caption", "png"}]}` or `{"ok": false, "error": ...}`.
//! Threads read requests; the game thread answers them in [`Server::poll`].

use crate::{mcp, Reply, Session};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

const MAX_BODY: usize = 4 << 20;
const MAX_HEAD: usize = 16 << 10;
const MAX_CONNECTIONS: usize = 32;

/// Content of `<project>/.mote/live.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Live {
    pub url: String,
    pub token: String,
    pub pid: u32,
    /// Someone sees the game in a window.
    #[serde(default)]
    pub window: bool,
}

struct Request {
    path: String,
    body: Json,
    http: mcp::Http,
    answer: mpsc::Sender<Answer>,
}
struct Answer {
    status: u16,
    body: Option<Json>,
}

pub struct Server {
    pub live: Live,
    file: PathBuf,
    requests: mpsc::Receiver<Request>,
    /// Requests in work, with the time since when.
    waiting: Vec<(Request, Option<Instant>)>,
    stop: Arc<AtomicBool>,
    /// When the last request came.
    pub last_used: Instant,
}

impl Server {
    /// Listen for a game in a window. Replaces an earlier server's `live.json`.
    pub fn start(root: &Path) -> Result<Server, String> {
        Self::start_for(root, true)
    }

    pub fn start_for(root: &Path, window: bool) -> Result<Server, String> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| format!("cannot listen on 127.0.0.1: {e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let mut secret = [0u8; 24];
        getrandom::fill(&mut secret).map_err(|e| format!("no random numbers from the system: {e}"))?;
        let token: String = secret.iter().map(|b| format!("{b:02x}")).collect();
        let live = Live { url: format!("http://127.0.0.1:{port}"), token: token.clone(), pid: std::process::id(), window };
        let dir = root.join(".mote");
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let file = dir.join("live.json");
        write_private(&file, &serde_json::to_string(&live).unwrap()).map_err(|e| format!("{}: {e}", file.display()))?;
        let (tx, requests) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (halt, count) = (stop.clone(), Arc::new(AtomicUsize::new(0)));
        std::thread::spawn(move || {
            for c in listener.incoming() {
                if halt.load(Ordering::Relaxed) {
                    return;
                }
                let Ok(c) = c else { continue };
                if count.fetch_add(1, Ordering::Relaxed) >= MAX_CONNECTIONS {
                    count.fetch_sub(1, Ordering::Relaxed);
                    continue;
                }
                let (tx, token, count) = (tx.clone(), token.clone(), count.clone());
                std::thread::spawn(move || {
                    let _ = connection(c, port, &token, &tx);
                    count.fetch_sub(1, Ordering::Relaxed);
                });
            }
        });
        Ok(Server { live, file, requests, waiting: vec![], stop, last_used: Instant::now() })
    }

    /// Answer the requests that have arrived. Call often from the game's thread; never waits.
    pub fn poll(&mut self, s: &mut Session) {
        while let Ok(r) = self.requests.try_recv() {
            self.waiting.push((r, None));
            self.last_used = Instant::now();
        }
        self.waiting.retain_mut(|(r, since)| {
            // Above 0 also when the clock did not move.
            s.waited = since.map_or(0.0, |t| t.elapsed().as_secs_f64().max(1e-6));
            let answer = serve(s, r);
            s.waited = 0.0;
            match answer {
                Ok(a) => {
                    let _ = r.answer.send(a);
                    false
                }
                Err(started) => {
                    if started {
                        since.get_or_insert_with(Instant::now);
                    }
                    true
                }
            }
        });
    }

    /// Wait up to `time` for a request, for hosts without a clock of their own.
    pub fn wait(&mut self, time: Duration) {
        if self.waiting.is_empty() {
            if let Ok(r) = self.requests.recv_timeout(time) {
                self.waiting.push((r, None));
                self.last_used = Instant::now();
            }
        } else {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// `live.json` still names this server; otherwise another host has taken over.
    pub fn current(&self) -> bool {
        read_live_file(&self.file).is_some_and(|l| l.token == self.live.token)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Wakes the accepting thread so that it sees the flag.
        let _ = TcpStream::connect(self.live.url.trim_start_matches("http://"));
        if self.current() {
            let _ = std::fs::remove_file(&self.file);
        }
    }
}

/// `Err`: ask again later; the flag tells whether the command has begun.
fn serve(s: &mut Session, r: &Request) -> Result<Answer, bool> {
    if r.path == "/mcp" {
        // Version errors and unknown methods have their own status, see "Protocol Version Header"
        // in the Streamable HTTP part of the specification.
        let mut wait = None;
        let answer = mcp::handle(&r.body, Some(&r.http), &mut |cmd, params| {
            let a = s.handle(cmd, params);
            wait = a.as_ref().ok().filter(|a| a.pending).map(|a| !a.is_queued());
            a
        });
        if let Some(started) = wait {
            return Err(started);
        }
        let status = match &answer {
            None => 202,
            Some(a) => match a["error"]["code"].as_i64() {
                Some(-32601) => 404,
                Some(-32700 | -32600 | -32020 | -32022) => 400,
                _ => 200,
            },
        };
        return Ok(Answer { status, body: answer });
    }
    match s.handle(r.body["cmd"].as_str().unwrap_or(""), r.body["params"].clone()) {
        Ok(a) if a.pending => Err(!a.is_queued()),
        a => Ok(Answer { status: 200, body: Some(encode(a)) }),
    }
}

fn encode(r: Result<Reply, String>) -> Json {
    match r {
        Ok(r) => {
            let images: Vec<Json> = r.images.iter().map(|(c, png)| json!({"caption": c, "png": mcp::base64(png)})).collect();
            json!({"ok": true, "text": r.body, "images": images})
        }
        Err(e) => json!({"ok": false, "error": e}),
    }
}

#[cfg(unix)]
fn write_private(p: &Path, text: &str) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let _ = std::fs::remove_file(p);
    std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(p)?.write_all(text.as_bytes())
}
#[cfg(not(unix))]
fn write_private(p: &Path, text: &str) -> std::io::Result<()> {
    std::fs::write(p, text)
}

fn connection(mut c: TcpStream, port: u16, token: &str, tx: &mpsc::Sender<Request>) -> std::io::Result<()> {
    c.set_nodelay(true)?;
    c.set_read_timeout(Some(Duration::from_secs(120)))?;
    let mut input = BufReader::new(c.try_clone()?);
    loop {
        let (status, body, close) = match read_request(&mut input, port, token) {
            Ok(None) => return Ok(()),
            Ok(Some((path, body, http, close))) => {
                let (answer, get) = mpsc::channel();
                let sent = tx.send(Request { path, body, http, answer });
                match sent.ok().and_then(|_| get.recv().ok()) {
                    Some(a) => (a.status, a.body, close),
                    None => (503, Some(json!({"ok": false, "error": "the game has closed"})), true),
                }
            }
            Err(Refusal(status, why)) => (status, Some(json!({"ok": false, "error": why})), true),
        };
        let reason = match status { 200 => "OK", 202 => "Accepted", 400 => "Bad Request", 401 => "Unauthorized", 403 => "Forbidden", 404 => "Not Found", 405 => "Method Not Allowed", 413 => "Content Too Large", _ => "Error" };
        let body = body.map(|b| b.to_string()).unwrap_or_default();
        write!(c, "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: {}\r\n\r\n", body.len(), if close { "close" } else { "keep-alive" })?;
        c.write_all(body.as_bytes())?;
        c.flush()?;
        if close {
            return Ok(());
        }
    }
}

struct Refusal(u16, String);
type Parsed = (String, Json, mcp::Http, bool);

/// One request that has passed every check. A web page on this computer can send requests here,
/// but cannot fake `Host` or `Origin`, and does not know the token.
fn read_request(input: &mut impl BufRead, port: u16, token: &str) -> Result<Option<Parsed>, Refusal> {
    let no = |status, why: &str| Err(Refusal(status, why.into()));
    let mut left = MAX_HEAD;
    let mut line = |input: &mut dyn BufRead| -> Result<Option<String>, Refusal> {
        let mut s = Vec::new();
        let n = input.take(left as u64).read_until(b'\n', &mut s).map_err(|e| Refusal(400, e.to_string()))?;
        left -= n;
        if left == 0 {
            return Err(Refusal(413, "the request head is too long".into()));
        }
        Ok((n > 0).then(|| String::from_utf8_lossy(&s).trim_end().to_string()))
    };
    let Ok(Some(first)) = line(input) else { return Ok(None) };
    let mut words = first.split(' ');
    let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or("").to_string());
    let (mut host, mut origin, mut auth, mut length, mut close) = (None, None, None, None, false);
    let mut http = mcp::Http::default();
    loop {
        let Some(l) = line(input)? else { return no(400, "the request ends in its head") };
        if l.is_empty() {
            break;
        }
        let Some((k, v)) = l.split_once(':') else { return no(400, "malformed header") };
        let v = v.trim().to_string();
        match k.to_ascii_lowercase().as_str() {
            "host" => host = Some(v),
            "origin" => origin = Some(v),
            "authorization" => auth = Some(v),
            "mcp-protocol-version" => http.version = Some(v),
            "mcp-method" => http.method = Some(v),
            "mcp-name" => http.name = Some(v),
            "content-length" => length = Some(v.parse::<usize>().map_err(|_| Refusal(400, "bad Content-Length".into()))?),
            "transfer-encoding" => return no(400, "send the body with Content-Length"),
            "connection" => close = v.eq_ignore_ascii_case("close"),
            _ => {}
        }
    }
    let names = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    if !host.is_some_and(|h| names.contains(&h)) {
        return no(403, "wrong Host header");
    }
    if origin.is_some_and(|o| !names.iter().any(|n| o == format!("http://{n}"))) {
        return no(403, "requests from web pages are refused");
    }
    let given = auth.as_deref().and_then(|a| a.strip_prefix("Bearer ")).unwrap_or("").as_bytes();
    // Takes the same time wherever the first difference is.
    if given.len() != token.len() || given.iter().zip(token.bytes()).fold(0, |a, (x, y)| a | (x ^ y)) != 0 {
        return no(401, "send `Authorization: Bearer <token>` with the token from .mote/live.json");
    }
    if !matches!(path.as_str(), "/mcp" | "/call") {
        return no(404, "the paths are /mcp and /call");
    }
    if method != "POST" {
        return no(405, "use POST");
    }
    let length = length.unwrap_or(0);
    if length > MAX_BODY {
        return no(413, "the request is larger than 4 MB");
    }
    let mut body = vec![0; length];
    input.read_exact(&mut body).map_err(|e| Refusal(400, e.to_string()))?;
    match serde_json::from_slice(&body) {
        Ok(j) => Ok(Some((path, j, http, close))),
        Err(e) => no(400, &format!("the body is not JSON: {e}")),
    }
}

fn read_live_file(p: &Path) -> Option<Live> {
    serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
}

/// A connection to the game that a project's `live.json` names.
pub struct Client {
    pub live: Live,
    input: BufReader<TcpStream>,
}

impl Client {
    /// `None` when no game of this project runs. A file left by a crash is ignored.
    pub fn connect(root: &Path) -> Option<Client> {
        Self::open(read_live_file(&root.join(".mote/live.json"))?)
    }

    fn open(live: Live) -> Option<Client> {
        let at = live.url.strip_prefix("http://")?.parse().ok()?;
        let c = TcpStream::connect_timeout(&at, Duration::from_millis(500)).ok()?;
        c.set_nodelay(true).ok()?;
        Some(Client { live, input: BufReader::new(c) })
    }

    /// The project's `live.json` still points to this game.
    pub fn current(&self, root: &Path) -> bool {
        read_live_file(&root.join(".mote/live.json")).is_some_and(|l| l == self.live)
    }

    /// Run a command there. `Err(None)`: the connection broke; the game has closed.
    pub fn call(&mut self, cmd: &str, params: &Json) -> Result<Reply, Option<String>> {
        let body = json!({"cmd": cmd, "params": params}).to_string();
        let a = self.post("/call", &body).map_err(|_| None)?;
        if a["ok"] != json!(true) {
            return Err(Some(a["error"].as_str().unwrap_or("malformed answer").into()));
        }
        let images = a["images"].as_array().into_iter().flatten().map(|i| (i["caption"].as_str().unwrap_or("").to_string(), mcp::unbase64(i["png"].as_str().unwrap_or("")))).collect();
        Ok(Reply { body: a["text"].clone(), images, pending: false })
    }

    pub fn post(&mut self, path: &str, body: &str) -> std::io::Result<Json> {
        let host = self.live.url.trim_start_matches("http://");
        let head = format!("POST {path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n", self.live.token, body.len());
        let c = self.input.get_mut();
        c.write_all(head.as_bytes())?;
        c.write_all(body.as_bytes())?;
        let (mut length, mut line) = (0, String::new());
        loop {
            line.clear();
            if self.input.read_line(&mut line)? == 0 {
                return Err(std::io::ErrorKind::UnexpectedEof.into());
            }
            if line.trim().is_empty() {
                break;
            }
            if let Some((k, v)) = line.split_once(':') {
                if k.eq_ignore_ascii_case("content-length") {
                    length = v.trim().parse().unwrap_or(0);
                }
            }
        }
        let mut body = vec![0; length];
        self.input.read_exact(&mut body)?;
        Ok(serde_json::from_slice(&body).unwrap_or(Json::Null))
    }
}
