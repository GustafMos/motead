//! A small client for MCP servers on this computer: over HTTP at 127.0.0.1, or a program that speaks on its
//! standard input and output. <https://modelcontextprotocol.io>

use base64::Engine;
use serde_json::{json, Value as Json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const VERSION: &str = "2025-06-18";
const MOST: u64 = 64 << 20;

/// Where a server is. With both, the address is tried first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Server {
    pub url: Option<String>,
    pub run: Vec<String>,
}

/// What a tool answered.
#[derive(Debug, Default)]
pub struct Answer {
    pub text: String,
    /// PNG, JPEG or others, with their type.
    pub images: Vec<(String, Vec<u8>)>,
}

enum Line {
    Http { address: String, path: String, session: Option<String> },
    Program { child: Child, input: ChildStdin, lines: mpsc::Receiver<String> },
}

/// A connection that has said hello.
pub struct Client {
    line: Line,
    next: u64,
    pub instructions: String,
    pub how: String,
}

impl Drop for Client {
    fn drop(&mut self) {
        if let Line::Program { child, .. } = &mut self.line {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Client {
    pub fn connect(s: &Server) -> Result<Client, String> {
        let mut why = vec![];
        if let Some(u) = &s.url {
            match Self::http(u).and_then(Self::hello) {
                Ok(c) => return Ok(c),
                Err(e) => why.push(format!("{u}: {e}")),
            }
        }
        if !s.run.is_empty() {
            match Self::program(&s.run).and_then(Self::hello) {
                Ok(c) => return Ok(c),
                Err(e) => why.push(format!("{}: {e}", s.run.join(" "))),
            }
        }
        Err(if why.is_empty() { "has no MCP server".into() } else { why.join("; ") })
    }

    fn http(url: &str) -> Result<Client, String> {
        let rest = url.strip_prefix("http://").ok_or("only http:// on this computer; for others name a command that connects")?;
        let (address, path) = rest.split_once('/').map_or((rest, "/".to_string()), |(a, p)| (a, format!("/{p}")));
        let host = address.rsplit_once(':').map_or(address, |x| x.0);
        if !matches!(host, "127.0.0.1" | "localhost" | "[::1]") {
            return Err("only servers on this computer; for others name a command that connects".into());
        }
        let address = if address.contains(':') { address.to_string() } else { format!("{address}:80") };
        Ok(Client { line: Line::Http { address, path, session: None }, next: 1, instructions: String::new(), how: url.into() })
    }

    fn program(run: &[String]) -> Result<Client, String> {
        let mut child = crate::command(run).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
        let input = child.stdin.take().expect("piped");
        let from = BufReader::new(child.stdout.take().expect("piped"));
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || from.lines().map_while(Result::ok).take_while(|l| tx.send(l.clone()).is_ok()).count());
        Ok(Client { line: Line::Program { child, input, lines }, next: 1, instructions: String::new(), how: run.join(" ") })
    }

    fn hello(mut self) -> Result<Client, String> {
        let r = self.ask("initialize", json!({"protocolVersion": VERSION, "capabilities": {}, "clientInfo": {"name": "mote", "version": env!("CARGO_PKG_VERSION")}}), 20)?;
        self.instructions = r["instructions"].as_str().unwrap_or("").into();
        self.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), None, 20)?;
        Ok(self)
    }

    fn ask(&mut self, method: &str, params: Json, seconds: u64) -> Result<Json, String> {
        let id = self.next;
        self.next += 1;
        let r = self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}), Some(id), seconds)?;
        match r.get("error") {
            Some(e) => Err(e["message"].as_str().unwrap_or("refused").into()),
            None => Ok(r["result"].clone()),
        }
    }

    /// Send a message and wait for the answer with this id.
    fn send(&mut self, m: &Json, id: Option<u64>, seconds: u64) -> Result<Json, String> {
        let end = Instant::now() + Duration::from_secs(seconds);
        let mine = |t: &str| serde_json::from_str::<Json>(t).ok().filter(|j| j["id"].as_u64() == id && (j.get("result").is_some() || j.get("error").is_some()));
        match &mut self.line {
            Line::Program { input, lines, .. } => {
                writeln!(input, "{m}").and_then(|_| input.flush()).map_err(|_| "it has stopped")?;
                if id.is_none() {
                    return Ok(Json::Null);
                }
                loop {
                    let left = end.saturating_duration_since(Instant::now());
                    match lines.recv_timeout(left) {
                        Ok(l) => {
                            if let Some(j) = mine(&l) {
                                return Ok(j);
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => return Err(format!("no answer within {seconds} s")),
                        Err(_) => return Err("it has stopped".into()),
                    }
                }
            }
            Line::Http { address, path, session } => {
                let (status, head, body) = post(address, path, session.as_deref(), &m.to_string(), seconds)?;
                if let Some(s) = head.iter().find(|h| h.0 == "mcp-session-id") {
                    *session = Some(s.1.clone());
                }
                if !(200..300).contains(&status) {
                    let said = serde_json::from_str::<Json>(&body).ok().and_then(|j| j["error"]["message"].as_str().or(j["error"].as_str()).map(str::to_string));
                    return Err(format!("status {status}{}", said.map(|s| format!(": {s}")).unwrap_or_default()));
                }
                if id.is_none() {
                    return Ok(Json::Null);
                }
                // One JSON document, or events with one in each.
                mine(&body).or_else(|| body.lines().filter_map(|l| l.strip_prefix("data:")).find_map(|l| mine(l.trim()))).ok_or_else(|| "an answer that is no MCP".into())
            }
        }
    }

    /// Name, description and parameters of each tool.
    pub fn tools(&mut self) -> Result<Vec<Json>, String> {
        let (mut out, mut cursor) = (vec![], Json::Null);
        loop {
            let r = self.ask("tools/list", if cursor.is_null() { json!({}) } else { json!({"cursor": cursor}) }, 30)?;
            out.extend(r["tools"].as_array().cloned().unwrap_or_default());
            cursor = r["nextCursor"].clone();
            if cursor.is_null() || out.len() > 2000 {
                return Ok(out);
            }
        }
    }

    pub fn call(&mut self, tool: &str, args: Json, seconds: u64) -> Result<Answer, String> {
        let r = self.ask("tools/call", json!({"name": tool, "arguments": args}), seconds)?;
        let mut a = Answer::default();
        for c in r["content"].as_array().into_iter().flatten() {
            match c["type"].as_str() {
                Some("text") => a.text += &format!("{}{}", if a.text.is_empty() { "" } else { "\n" }, c["text"].as_str().unwrap_or("")),
                Some("image") => {
                    let data = base64::engine::general_purpose::STANDARD.decode(c["data"].as_str().unwrap_or("")).map_err(|_| "a damaged picture")?;
                    a.images.push((c["mimeType"].as_str().unwrap_or("image/png").into(), data));
                }
                Some("resource_link") => a.text += &format!("\n{}", c["uri"].as_str().unwrap_or("")),
                _ => {}
            }
        }
        if a.text.is_empty() && !r["structuredContent"].is_null() {
            a.text = r["structuredContent"].to_string();
        }
        if r["isError"] == json!(true) { Err(a.text) } else { Ok(a) }
    }
}

type Head = Vec<(String, String)>;

fn post(address: &str, path: &str, session: Option<&str>, body: &str, seconds: u64) -> Result<(u16, Head, String), String> {
    let at = address.to_socket_addrs().ok().and_then(|mut a| a.next()).ok_or("no such address")?;
    let mut c = TcpStream::connect_timeout(&at, Duration::from_millis(800)).map_err(|_| "nothing answers there; is the program open and its server on?")?;
    let fail = |e: std::io::Error| if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) { format!("no answer within {seconds} s") } else { e.to_string() };
    c.set_read_timeout(Some(Duration::from_secs(seconds))).map_err(fail)?;
    let session = session.map(|s| format!("Mcp-Session-Id: {s}\r\n")).unwrap_or_default();
    write!(c, "POST {path} HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nMCP-Protocol-Version: {VERSION}\r\n{session}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()).map_err(fail)?;
    c.write_all(body.as_bytes()).map_err(fail)?;
    let mut r = BufReader::new(c.take(MOST));
    let mut line = String::new();
    r.read_line(&mut line).map_err(fail)?;
    let status = line.split(' ').nth(1).and_then(|s| s.parse().ok()).ok_or("no HTTP answer")?;
    let mut head = vec![];
    loop {
        line.clear();
        r.read_line(&mut line).map_err(fail)?;
        let Some((k, v)) = line.trim_end().split_once(':') else { break };
        head.push((k.to_lowercase(), v.trim().to_string()));
    }
    let of = |k: &str| head.iter().find(|h| h.0 == k).map(|h| h.1.as_str());
    let mut data = vec![];
    if of("transfer-encoding").is_some_and(|t| t.eq_ignore_ascii_case("chunked")) {
        loop {
            line.clear();
            r.read_line(&mut line).map_err(fail)?;
            let n = u64::from_str_radix(line.trim().split(';').next().unwrap_or(""), 16).map_err(|_| "a damaged answer")?;
            if n == 0 {
                break;
            }
            (&mut r).take(n).read_to_end(&mut data).map_err(fail)?;
            line.clear();
            r.read_line(&mut line).map_err(fail)?;
        }
    } else if let Some(n) = of("content-length").and_then(|n| n.parse().ok()) {
        (&mut r).take(n).read_to_end(&mut data).map_err(fail)?;
    } else {
        r.read_to_end(&mut data).map_err(fail)?;
    }
    Ok((status, head, String::from_utf8_lossy(&data).into_owned()))
}
