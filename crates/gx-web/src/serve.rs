//! `gx-web::serve`: the routes the reference web client calls, its event
//! stream, and its static files.
//!
//! One thread per connection, admitted through [`Gate`]; every request is
//! read under [`Limits`]. A request without the seat's token for a route
//! that reads the seat's view or holds the connection (the event stream) is
//! answered 401 and closed at once. An event stream gives its gate place
//! back once it shows the token: streams are bounded by their own cap per
//! token (a new one closes the oldest) and by counted keep-alives (one
//! never subscribed, or idle too long, is closed), with no clock read.
//! The table sits behind one lock; an answer is applied under it, then the
//! bot seats play in slices of [`SLICE`] answers, the lock let go between
//! slices, and every stream is woken after each.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md), "Adapter to the reference web client".

use std::collections::BTreeMap;
use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;

use gx_front::json::{self, Value};
use gx_view::ce::part::Program;

use crate::frames;
use crate::http::{self, Gate, Limits, Pass, Request};
use crate::table::Table;

/// Bot answers run under one hold of the table's lock.
pub const SLICE: usize = 64;

/// One stream connection's subscription. Every stream showed the human
/// seat's token; one closed by a newer stream is removed from the hub.
#[derive(Clone, Copy, Debug, Default)]
struct Sub {
    /// The client subscribed to the table.
    focused: bool,
}

/// The table and the open streams.
pub struct Hub<P: Program> {
    /// The table.
    pub table: Table<P>,
    subs: BTreeMap<u64, Sub>,
    next: u64,
}

/// What every connection shares.
pub struct Shared<P: Program> {
    hub: Mutex<Hub<P>>,
    changed: Condvar,
    web: Option<PathBuf>,
    limits: Limits,
    gate: Arc<Gate>,
}

impl<P: Program> Shared<P> {
    /// Shares `table`, serving the client's files from `web` when given.
    pub fn new(table: Table<P>, web: Option<PathBuf>, limits: Limits) -> Arc<Self> {
        Arc::new(Self {
            hub: Mutex::new(Hub {
                table,
                subs: BTreeMap::new(),
                next: 1,
            }),
            changed: Condvar::new(),
            web,
            gate: Gate::new(limits.connections),
            limits,
        })
    }

    /// The hub, locked (a poisoned lock is taken as is).
    pub fn lock(&self) -> MutexGuard<'_, Hub<P>> {
        self.hub
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Connections being read or answered now (event streams apart).
    pub fn open(&self) -> usize {
        self.gate.open()
    }

    /// Event streams open now.
    pub fn streams(&self) -> usize {
        self.lock().subs.len()
    }
}

/// Accepts connections on `listener` forever, one thread each.
pub fn serve<P: Program + Send + 'static>(listener: TcpListener, shared: Arc<Shared<P>>) {
    for s in listener.incoming() {
        let Ok(mut s) = s else {
            continue;
        };
        let Some(pass) = shared.gate.admit() else {
            http::error(&mut s, 503, "busy", "too many connections");
            continue;
        };
        let sh = Arc::clone(&shared);
        thread::spawn(move || handle(s, &sh, pass));
    }
}

fn handle<P: Program>(mut s: TcpStream, sh: &Shared<P>, pass: Pass) {
    let _ = s.set_write_timeout(Some(sh.limits.head_timeout));
    let req = match http::read(&s, &sh.limits) {
        Ok(r) => r,
        Err(http::Bad(code)) => {
            http::error(&mut s, code, "bad_request", http::reason(code));
            return;
        }
    };
    if req.method == "GET" && req.path.trim_end_matches('/') == "/api/stream" {
        stream(&mut s, sh, &req, pass);
    } else if req.path.starts_with("/api/") {
        api(&mut s, sh, &req);
    } else if req.path.starts_with("/art/") {
        http::error(&mut s, 404, "not_found", "no art: placeholders only");
    } else if req.method == "GET" {
        files(&mut s, sh, &req.path);
    } else {
        http::error(&mut s, 405, "method", "method not allowed");
    }
}

fn body(req: &Request) -> Option<Value> {
    json::parse(&req.body).ok()
}

fn api<P: Program>(s: &mut TcpStream, sh: &Shared<P>, req: &Request) {
    let parts: Vec<&str> = req.path.trim_end_matches('/').split('/').skip(2).collect();
    match (req.method.as_str(), parts.as_slice()) {
        ("POST", ["subscribe"]) => subscribe(s, sh, req, true),
        ("POST", ["unsubscribe"]) => subscribe(s, sh, req, false),
        ("GET", ["tables"]) => {
            let t = frames::table_info(&sh.lock().table);
            http::json(s, 200, &format!("[{t}]"));
        }
        ("GET", ["capabilities"]) => {
            // Manual mana is offered when the table pays by hand (`--no-autopay`).
            let manual = !sh.lock().table.config().autopay;
            let c = format!(
                r#"{{"events":false,"engine":"gaussian","manual_mana":{manual},"paired_bots":[]}}"#
            );
            http::json(s, 200, &c);
        }
        (m, ["tables", t, rest @ ..]) => table_route(s, sh, req, m, t, rest),
        _ => http::error(s, 404, "not_found", "no such route"),
    }
}

fn table_route<P: Program>(
    s: &mut TcpStream,
    sh: &Shared<P>,
    req: &Request,
    method: &str,
    table: &str,
    rest: &[&str],
) {
    let mut hub = sh.lock();
    if hub.table.config().id != table {
        drop(hub);
        return http::error(s, 404, "not_found", "no such table");
    }
    let seat = req.param("seat").and_then(|x| x.parse().ok());
    let token = req.param("token").or_else(|| req.bearer.clone());
    let authed = match rest {
        [_, _, "intent"] => hub.table.token_ok(req.bearer.as_deref()),
        ["matches"] => true,
        _ => hub.table.authorised(seat, token.as_deref()),
    };
    if !authed {
        drop(hub);
        return http::error(s, 401, "unauthorized", "this seat's token is required");
    }
    match (method, rest) {
        ("GET", ["matches"]) => {
            let m = frames::match_infos(&hub.table);
            drop(hub);
            http::json(s, 200, &m);
        }
        ("GET", ["matches", k, what]) if *k == "1" => {
            let out = read_route(&hub.table, what, req);
            drop(hub);
            match out {
                Ok(b) => http::json(s, 200, &b),
                Err((st, c, m)) => http::error(s, st, c, &m),
            }
        }
        ("POST", ["matches", "1", "intent"]) => {
            let out = intent(&mut hub.table, req);
            drop(hub);
            sh.changed.notify_all();
            if out.is_ok() {
                bots(sh);
            }
            match out {
                Ok(()) => http::json(s, 200, "{}"),
                Err((st, c, m)) => http::error(s, st, c, &m),
            }
        }
        ("POST", ["matches", "1", "undo"]) => {
            drop(hub);
            http::error(s, 409, "unsupported", "undo is not offered")
        }
        _ => {
            drop(hub);
            http::error(s, 404, "not_found", "no such route")
        }
    }
}

fn read_route<P: Program>(
    t: &Table<P>,
    what: &str,
    req: &Request,
) -> Result<String, crate::table::Refused> {
    match what {
        "view" => Ok(t.view()),
        "events" => {
            let since = req.param("since").and_then(|x| x.parse().ok()).unwrap_or(0);
            Ok(t.events_since(since))
        }
        "pending" => t.pending().map(str::to_owned).ok_or((
            409,
            "conflict",
            "no decision is pending for this seat".into(),
        )),
        _ => Err((404, "not_found", "no such route".into())),
    }
}

fn intent<P: Program>(t: &mut Table<P>, req: &Request) -> Result<(), crate::table::Refused> {
    let v = body(req).ok_or((400, "bad_request", "the intent is not JSON".into()))?;
    let i = |k: &str| v.get(k).and_then(Value::int);
    let (Some(seq), Some(player)) = (i("seq"), i("player")) else {
        return Err((400, "bad_request", "seq and player are required".into()));
    };
    let choices: Vec<i64> = v
        .get("choices")
        .and_then(Value::arr)
        .unwrap_or_default()
        .iter()
        .filter_map(Value::int)
        .collect();
    t.answer(seq, player, &choices)
}

/// Runs the bot seats to the human seat's next decision, [`SLICE`] answers
/// per hold of the lock, waking the streams after each slice. No other
/// intent can start meanwhile: no decision is pending until the bots are
/// done.
fn bots<P: Program>(sh: &Shared<P>) {
    loop {
        let done = sh.lock().table.drain_some(SLICE);
        sh.changed.notify_all();
        if done {
            return;
        }
    }
}

fn subscribe<P: Program>(s: &mut TcpStream, sh: &Shared<P>, req: &Request, on: bool) {
    let v = body(req).unwrap_or(Value::Null);
    let session = v.get("session").and_then(Value::str).unwrap_or("");
    let table = v.get("table").and_then(Value::str).unwrap_or("");
    let id = session
        .strip_prefix('s')
        .and_then(|x| x.parse::<u64>().ok());
    let mut hub = sh.lock();
    let mine = hub.table.config().id == table;
    let found = match id.and_then(|i| hub.subs.get_mut(&i)) {
        Some(sub) => {
            if mine {
                sub.focused = on;
            }
            true
        }
        None => false,
    };
    drop(hub);
    sh.changed.notify_all();
    if found {
        http::json(s, 200, "{}");
    } else {
        http::error(s, 404, "not_found", "no such stream session");
    }
}

/// The event stream: `hello`, then once subscribed `match_start`,
/// `snapshot` and every frame after. Only for the seat's token (W6-3): any
/// other request is answered 401 and closed before it holds anything. The
/// gate's place is given back, and the stream counted under the token's own
/// cap instead: past [`Limits::streams`] the oldest stream is closed, so a
/// reloading page never locks its seat out.
fn stream<P: Program>(s: &mut TcpStream, sh: &Shared<P>, req: &Request, pass: Pass) {
    let token = req.param("token").or_else(|| req.bearer.clone());
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: keep-alive\r\n\r\n";
    let (id, hello) = {
        let mut hub = sh.lock();
        if !hub.table.token_ok(token.as_deref()) {
            drop(hub);
            return http::error(s, 401, "unauthorized", "this seat's token is required");
        }
        while hub.subs.len() >= sh.limits.streams.max(1) {
            let Some(oldest) = hub.subs.keys().next().copied() else {
                break;
            };
            hub.subs.remove(&oldest);
        }
        let id = hub.next;
        hub.next += 1;
        hub.subs.insert(id, Sub { focused: false });
        (id, frames::hello(&hub.table, &format!("s{id}")))
    };
    drop(pass);
    sh.changed.notify_all();
    let ok = s
        .write_all(head.as_bytes())
        .and_then(|()| s.write_all(hello.as_bytes()));
    if ok.and_then(|()| s.flush()).is_ok() {
        follow(s, sh, id);
    }
    sh.lock().subs.remove(&id);
}

/// What one wait of a stream gave.
enum Next {
    /// Frames to write.
    Frames(String),
    /// A keep-alive comment.
    Ping,
    /// The stream is closed: a newer one took its place, or it waited too
    /// long.
    Close,
}

fn follow<P: Program>(s: &mut TcpStream, sh: &Shared<P>, id: u64) {
    let mut cursor: Option<usize> = None;
    let mut idle = 0u32;
    loop {
        let next = {
            let mut hub = sh.lock();
            loop {
                let Some(sub) = hub.subs.get(&id).copied() else {
                    break Next::Close;
                };
                let out = pending_frames(&hub.table, sub, &mut cursor);
                if !out.is_empty() {
                    break Next::Frames(out);
                }
                let bound = if sub.focused {
                    sh.limits.idle_pings
                } else {
                    sh.limits.unfocused_pings
                };
                if idle >= bound {
                    break Next::Close;
                }
                let (h, w) = sh
                    .changed
                    .wait_timeout(hub, sh.limits.ping)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                hub = h;
                if w.timed_out() {
                    break Next::Ping;
                }
            }
        };
        let out = match next {
            Next::Close => return,
            Next::Ping => {
                idle += 1;
                ": ping\n\n".to_owned()
            }
            Next::Frames(f) => {
                idle = 0;
                f
            }
        };
        if s.write_all(out.as_bytes())
            .and_then(|()| s.flush())
            .is_err()
        {
            return;
        }
    }
}

/// What stream `sub` is owed: the primer once, then frames past `cursor`.
fn pending_frames<P: Program>(t: &Table<P>, sub: Sub, cursor: &mut Option<usize>) -> String {
    if !sub.focused {
        return String::new();
    }
    match cursor {
        None => {
            *cursor = Some(t.frame_count());
            frames::primer(t)
        }
        Some(c) => {
            let out: String = t.frames_from(*c).concat();
            *c = t.frame_count();
            out
        }
    }
}

fn content_type(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript",
        "css" => "text/css",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "json" | "map" => "application/json",
        "woff2" => "font/woff2",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// A static file of the client, or its `index.html` for a client route.
fn files<P: Program>(s: &mut TcpStream, sh: &Shared<P>, path: &str) {
    let Some(root) = &sh.web else {
        return http::error(s, 404, "not_found", "no client directory was given");
    };
    let rel = Path::new(path.trim_start_matches('/'));
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return http::error(s, 404, "not_found", "no such file");
    }
    let mut file = root.join(rel);
    if !file.is_file() {
        if rel.extension().is_some() {
            return http::error(s, 404, "not_found", "no such file");
        }
        file = root.join("index.html");
    }
    match std::fs::read(&file) {
        Ok(b) => http::respond(s, 200, content_type(&file), &b),
        Err(_) => http::error(s, 404, "not_found", "no such file"),
    }
}
