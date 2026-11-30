//! `gx-web::serve`: the routes the browser client calls, its event
//! stream, and its static files, for the pre-made table and the tables the
//! lobby starts ([`crate::lobby`]).
//!
//! Tables: the pre-made table is always first and never removed; a table
//! the lobby starts is added beside it, each with its own id, seat token
//! and streams, up to [`Shared::table_cap`] of them. At the limit a new
//! table takes the place of a finished one, one whose person has left, or
//! the stalest one with no open stream that has had no request showing
//! its token for [`IDLE_REQUESTS`] requests to the hub (a counted age,
//! never a clock): a table whose tab was closed cannot lock the lobby.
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
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;

use gx_front::json::{self, Value};
use gx_view::ce::part::Program;

use crate::frames;
use crate::http::{self, Gate, Limits, Pass, Request};
use crate::lobby::{self, Lobby};
use crate::table::Table;

/// Tables the lobby may hold besides the pre-made one, by default.
pub const TABLES: usize = 8;

/// Makes a lobby table from checked deck lists (the person's first, then
/// the bots'); `Err` is the refusal's status, code and text.
pub type Creator<P> =
    Box<dyn FnMut(&[crate::pool::List]) -> Result<Table<P>, crate::table::Refused> + Send>;

/// Bot answers run under one hold of the table's lock.
pub const SLICE: usize = 64;

/// Hub requests a lobby table may go without one of its own before a new
/// table may take its place when the table limit is reached. Counted, not
/// timed: the service reads no wall clock.
pub const IDLE_REQUESTS: u64 = 256;

/// The largest `POST /api/table` body, in bytes.
pub const TABLE_BODY: usize = 4 * 1024;

/// The most card names a `POST /api/table` deck may carry (its main lines
/// and commanders together).
pub const TABLE_NAMES: usize = 100;

/// Makes a new table for the seat's token from an optional deck request
/// (`{"main": [...], "commanders": [...]}`, the names and `[name, count]`
/// pairs of 17's `deck` message); `Err` is the refusal's text.
pub type Maker<P> = Box<dyn FnMut(Option<&Value>) -> Result<Table<P>, String> + Send>;

/// One stream connection's subscription. Every stream showed the human
/// seat's token; one closed by a newer stream is removed from the hub.
#[derive(Clone, Copy, Debug, Default)]
struct Sub {
    /// The client subscribed to the table.
    focused: bool,
}

/// One table and its open streams.
pub struct Slot<P: Program> {
    /// The table.
    pub table: Table<P>,
    subs: BTreeMap<u64, Sub>,
    /// The hub's request count at the last request that showed this
    /// table's token (or at its start): its age is counted from it.
    seen: u64,
    /// Tables made in this slot so far: a stream whose table was replaced
    /// (`POST /api/table`) is primed again.
    epoch: u64,
    /// Makes the slot's next table (`POST /api/table`); `None` for a table
    /// that takes no deck.
    maker: Option<Maker<P>>,
}

impl<P: Program> Slot<P> {
    fn new(table: Table<P>, maker: Option<Maker<P>>) -> Self {
        Self {
            table,
            subs: BTreeMap::new(),
            seen: 0,
            epoch: 0,
            maker,
        }
    }
}

/// The tables and the open streams.
pub struct Hub<P: Program> {
    /// The pre-made table.
    first: Slot<P>,
    /// The tables the lobby started, oldest first.
    more: Vec<Slot<P>>,
    next: u64,
    /// Requests to `/api/` so far: the counted age of every table.
    clock: u64,
}

impl<P: Program> Hub<P> {
    /// The pre-made table.
    pub fn table(&self) -> &Table<P> {
        &self.first.table
    }

    /// The pre-made table, to change.
    pub fn table_mut(&mut self) -> &mut Table<P> {
        &mut self.first.table
    }

    /// Every table, the pre-made one first.
    pub fn tables(&self) -> impl Iterator<Item = &Table<P>> {
        core::iter::once(&self.first)
            .chain(&self.more)
            .map(|s| &s.table)
    }

    /// The lobby's tables.
    pub fn started(&self) -> usize {
        self.more.len()
    }

    fn slots_mut(&mut self) -> impl Iterator<Item = &mut Slot<P>> {
        core::iter::once(&mut self.first).chain(self.more.iter_mut())
    }

    fn by_id(&mut self, id: &str) -> Option<&mut Slot<P>> {
        self.slots_mut().find(|s| s.table.config().id == id)
    }

    fn by_token(&mut self, token: Option<&str>) -> Option<&mut Slot<P>> {
        token?;
        self.slots_mut().find(|s| s.table.token_ok(token))
    }

    fn by_sub(&mut self, sub: u64) -> Option<&mut Slot<P>> {
        self.slots_mut().find(|s| s.subs.contains_key(&sub))
    }

    /// Streams open over every table.
    fn stream_count(&self) -> usize {
        core::iter::once(&self.first)
            .chain(&self.more)
            .map(|s| s.subs.len())
            .sum()
    }

    /// Which table gives way for one more lobby table under `cap`:
    /// `Some(None)` when there is room, `Some(Some(i))` when table `i`
    /// may be dropped, `None` when every table is in play. Dropped first:
    /// the oldest finished table with no open stream, any finished one, one
    /// whose person has left; then the stalest table with no open stream
    /// that has had no request of its own for [`IDLE_REQUESTS`] requests.
    fn victim(&self, cap: usize) -> Option<Option<usize>> {
        if self.more.len() < cap {
            return Some(None);
        }
        let find = |f: &dyn Fn(&Slot<P>) -> bool| self.more.iter().position(f);
        let stale = self
            .more
            .iter()
            .enumerate()
            .filter(|(_, s)| s.subs.is_empty() && self.clock - s.seen >= IDLE_REQUESTS)
            .min_by_key(|(_, s)| s.seen)
            .map(|(i, _)| i);
        find(&|s| s.table.over() && s.subs.is_empty())
            .or_else(|| find(&|s| s.table.over()))
            .or_else(|| find(&|s| s.table.human_left()))
            .or(stale)
            .map(Some)
    }

    /// Makes room for one more lobby table under `cap`, conceding and
    /// dropping the table [`Hub::victim`] names; `false` when every table
    /// is in play.
    fn room(&mut self, cap: usize) -> bool {
        match self.victim(cap) {
            Some(Some(i)) => {
                let mut gone = self.more.remove(i);
                let _ = gone.table.concede();
                true
            }
            Some(None) => true,
            None => false,
        }
    }
}

/// What every connection shares.
pub struct Shared<P: Program> {
    hub: Mutex<Hub<P>>,
    changed: Condvar,
    web: Option<PathBuf>,
    limits: Limits,
    gate: Arc<Gate>,
    /// The deck store and card data, when the server runs a lobby.
    lobby: Option<Mutex<Lobby>>,
    /// Makes a lobby table (outside the hub's lock: linking a program and
    /// running the bots to the first decision take a while).
    create: Mutex<Option<Creator<P>>>,
    /// Lobby tables held at most besides the pre-made one.
    pub table_cap: usize,
}

impl<P: Program> Shared<P> {
    /// Shares `table`, serving the client's files from `web` when given.
    pub fn new(table: Table<P>, web: Option<PathBuf>, limits: Limits) -> Arc<Self> {
        Self::with_maker(table, web, limits, None)
    }

    /// [`Shared::new`] with a maker for `POST /api/table`.
    pub fn with_maker(
        table: Table<P>,
        web: Option<PathBuf>,
        limits: Limits,
        maker: Option<Maker<P>>,
    ) -> Arc<Self> {
        Self::with_lobby(table, web, limits, maker, None)
    }

    /// [`Shared::with_maker`] with a lobby: its store and card data, the
    /// maker of its tables, and how many it may hold.
    pub fn with_lobby(
        table: Table<P>,
        web: Option<PathBuf>,
        limits: Limits,
        maker: Option<Maker<P>>,
        lobby: Option<(Lobby, Creator<P>, usize)>,
    ) -> Arc<Self> {
        let (lobby, create, table_cap) = match lobby {
            Some((l, c, n)) => (Some(Mutex::new(l)), Some(c), n),
            None => (None, None, 0),
        };
        Arc::new(Self {
            hub: Mutex::new(Hub {
                first: Slot::new(table, maker),
                more: Vec::new(),
                next: 1,
                clock: 0,
            }),
            changed: Condvar::new(),
            web,
            gate: Gate::new(limits.connections),
            limits,
            lobby,
            create: Mutex::new(create),
            table_cap,
        })
    }

    /// The hub, locked (a poisoned lock is taken as is).
    pub fn lock(&self) -> MutexGuard<'_, Hub<P>> {
        self.hub
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The lobby, locked, if the server runs one.
    pub fn lobby(&self) -> Option<MutexGuard<'_, Lobby>> {
        self.lobby
            .as_ref()
            .map(|l| l.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    /// Connections being read or answered now (event streams apart).
    pub fn open(&self) -> usize {
        self.gate.open()
    }

    /// Socket reads begun by requests so far (refused ones too).
    pub fn reads(&self) -> usize {
        self.gate.reads()
    }

    /// Event streams open now.
    pub fn streams(&self) -> usize {
        self.lock().stream_count()
    }

    /// `POST /api/tables`: a new lobby table for checked deck lists.
    /// Refused with 503 when no lobby runs, 429 when every table is being
    /// played; the creator's refusal otherwise. Gives the table's
    /// `TableInfo`, its id and seat token.
    pub fn start(
        &self,
        lists: &[crate::pool::List],
    ) -> Result<(String, String, String), crate::table::Refused> {
        let full = || {
            (
                429,
                "table_limit",
                format!(
                    "all {} tables are being played; finish or leave one and try again",
                    self.table_cap
                ),
            )
        };
        if self.lobby.is_none() {
            return Err((503, "no_lobby", "this server starts no tables".into()));
        }
        if self.lock().victim(self.table_cap).is_none() {
            return Err(full());
        }
        let t = {
            let mut c = self
                .create
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let f =
                c.as_mut()
                    .ok_or((503, "no_lobby", "this server starts no tables".to_owned()))?;
            f(lists)?
        };
        let mut hub = self.lock();
        if !hub.room(self.table_cap) {
            return Err(full());
        }
        let out = (
            frames::table_info(&t),
            t.config().id.clone(),
            t.config().token.clone(),
        );
        let mut slot = Slot::new(t, None);
        slot.seen = hub.clock;
        hub.more.push(slot);
        Ok(out)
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
    let req = match http::read(&s, &sh.limits, &sh.gate) {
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
        let root = sh.lobby().and_then(|l| l.art.clone());
        lobby::art(&mut s, root.as_deref(), &req.path);
    } else if req.method == "GET" {
        crate::files::serve(&mut s, sh.web.as_deref(), &req.path);
    } else {
        http::error(&mut s, 405, "method", "method not allowed");
    }
}

fn body(req: &Request) -> Option<Value> {
    json::parse(&req.body).ok()
}

fn api<P: Program>(s: &mut TcpStream, sh: &Shared<P>, req: &Request) {
    sh.lock().clock += 1;
    let parts: Vec<&str> = req.path.trim_end_matches('/').split('/').skip(2).collect();
    match (req.method.as_str(), parts.as_slice()) {
        ("POST", ["subscribe"]) => subscribe(s, sh, req, true),
        ("POST", ["unsubscribe"]) => subscribe(s, sh, req, false),
        ("GET", ["tables"]) => {
            let t: Vec<String> = sh.lock().tables().map(frames::table_info).collect();
            http::json(s, 200, &format!("[{}]", t.join(",")));
        }
        ("POST", ["tables"]) => lobby::start(s, sh, req),
        ("GET", ["capabilities"]) => {
            // Manual mana is offered when the table pays by hand (`--no-autopay`).
            let manual = !sh.lock().table().config().autopay;
            let c = format!(
                r#"{{"events":false,"engine":"gaussian","manual_mana":{manual},"paired_bots":[]}}"#
            );
            http::json(s, 200, &c);
        }
        ("POST", ["concede"]) => concede(s, sh, req),
        ("POST", ["table"]) => make_table(s, sh, req),
        (m, ["tables", t, rest @ ..]) => table_route(s, sh, req, m, t, rest),
        (m, rest) => lobby::route(s, sh, req, m, rest),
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
    let now = hub.clock;
    let Some(slot) = hub.by_id(table) else {
        drop(hub);
        return http::error(
            s,
            404,
            "gone",
            "no such table: it ended or the server restarted",
        );
    };
    let seat = req.param("seat").and_then(|x| x.parse().ok());
    let token = req.param("token").or_else(|| req.bearer.clone());
    let authed = match rest {
        [_, _, "intent"] => slot.table.token_ok(req.bearer.as_deref()),
        ["matches"] => true,
        _ => slot.table.authorised(seat, token.as_deref()),
    };
    if !authed {
        drop(hub);
        return http::error(s, 401, "unauthorized", "this seat's token is required");
    }
    if rest != ["matches"] {
        slot.seen = now;
    }
    match (method, rest) {
        ("GET", ["matches"]) => {
            let m = frames::match_infos(&slot.table);
            drop(hub);
            http::json(s, 200, &m);
        }
        ("GET", ["matches", k, what]) if *k == "1" => {
            let out = read_route(&slot.table, what, req);
            drop(hub);
            match out {
                Ok(b) => http::json(s, 200, &b),
                Err((st, c, m)) => http::error(s, st, c, &m),
            }
        }
        ("POST", ["matches", "1", "intent"]) => {
            let out = intent(&mut slot.table, req);
            let id = slot.table.config().id.clone();
            drop(hub);
            sh.changed.notify_all();
            if out.is_ok() {
                bots(sh, &id);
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
fn bots<P: Program>(sh: &Shared<P>, id: &str) {
    loop {
        let done = sh
            .lock()
            .by_id(id)
            .is_none_or(|s| s.table.drain_some(SLICE));
        sh.changed.notify_all();
        if done {
            return;
        }
    }
}

/// The seat's token from `?token=` or the bearer header.
fn token_of(req: &Request) -> Option<String> {
    req.param("token").or_else(|| req.bearer.clone())
}

/// `POST /api/concede`: the seated token's concession (CR 104.3a), through
/// the session's own; the bots then play to the end, and the stream gets
/// the last frame. 401 without the token, before anything is read.
fn concede<P: Program>(s: &mut TcpStream, sh: &Shared<P>, req: &Request) {
    let mut hub = sh.lock();
    let now = hub.clock;
    let Some(slot) = hub.by_token(token_of(req).as_deref()) else {
        drop(hub);
        return http::error(s, 401, "unauthorized", "this seat's token is required");
    };
    slot.seen = now;
    let out = slot.table.concede();
    let id = slot.table.config().id.clone();
    drop(hub);
    sh.changed.notify_all();
    if out.is_ok() {
        bots(sh, &id);
    }
    match out {
        Ok(()) => http::json(s, 200, "{}"),
        Err((st, c, m)) => http::error(s, st, c, &m),
    }
}

/// The deck request's card names: main lines and commanders together.
fn names_in(v: &Value) -> usize {
    ["main", "commanders"]
        .iter()
        .map(|k| v.get(k).and_then(Value::arr).map_or(0, <[Value]>::len))
        .sum()
}

/// `POST /api/table`: a new table for the seat's token, with an optional
/// `deck` for the human seat, checked by the maker (`table::read_deck`,
/// then `format::deck::check`). Bounded before it is parsed: the token
/// first (401), then at most [`TABLE_BODY`] bytes (413), then at most
/// [`TABLE_NAMES`] names (400).
fn make_table<P: Program>(s: &mut TcpStream, sh: &Shared<P>, req: &Request) {
    let tok = token_of(req);
    if sh.lock().by_token(tok.as_deref()).is_none() {
        return http::error(s, 401, "unauthorized", "this seat's token is required");
    }
    if req.body.len() > TABLE_BODY {
        return http::error(s, 413, "too_large", "a deck request is at most 4 KiB");
    }
    let v = if req.body.iter().all(u8::is_ascii_whitespace) {
        Value::Null
    } else {
        match body(req) {
            Some(v) => v,
            None => return http::error(s, 400, "bad_request", "the request is not JSON"),
        }
    };
    let deck = v.get("deck");
    if deck.map_or(0, names_in) > TABLE_NAMES {
        return http::error(s, 400, "too_many", "a deck request names at most 100 cards");
    }
    let mut hub = sh.lock();
    let now = hub.clock;
    let Some(slot) = hub.by_token(tok.as_deref()) else {
        drop(hub);
        return http::error(s, 401, "unauthorized", "this seat's token is required");
    };
    slot.seen = now;
    let Some(maker) = slot.maker.as_mut() else {
        drop(hub);
        return http::error(s, 409, "unsupported", "this table takes no deck");
    };
    let out = maker(deck);
    let out = out.map(|t| {
        let info = frames::table_info(&t);
        slot.table = t;
        slot.epoch += 1;
        info
    });
    drop(hub);
    sh.changed.notify_all();
    match out {
        Ok(info) => http::json(s, 200, &info),
        Err(m) => http::error(s, 400, "refused", &m),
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
    let found = match id.and_then(|i| hub.by_sub(i).map(|s| (i, s))) {
        Some((i, slot)) => {
            let mine = slot.table.config().id == table;
            if let Some(sub) = slot.subs.get_mut(&i).filter(|_| mine) {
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
        let (id, now) = (hub.next, hub.clock);
        let Some(slot) = hub.by_token(token.as_deref()) else {
            drop(hub);
            return http::error(s, 401, "unauthorized", "this seat's token is required");
        };
        slot.seen = now;
        while slot.subs.len() >= sh.limits.streams.max(1) {
            let Some(oldest) = slot.subs.keys().next().copied() else {
                break;
            };
            slot.subs.remove(&oldest);
        }
        slot.subs.insert(id, Sub { focused: false });
        let hello = frames::hello(&slot.table, &format!("s{id}"));
        hub.next += 1;
        (id, hello)
    };
    drop(pass);
    sh.changed.notify_all();
    let ok = s
        .write_all(head.as_bytes())
        .and_then(|()| s.write_all(hello.as_bytes()));
    if ok.and_then(|()| s.flush()).is_ok() {
        follow(s, sh, id);
    }
    if let Some(slot) = sh.lock().by_sub(id) {
        slot.subs.remove(&id);
    }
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
    let mut epoch = sh.lock().by_sub(id).map_or(0, |s| s.epoch);
    loop {
        let next = {
            let mut hub = sh.lock();
            loop {
                let Some(slot) = hub.by_sub(id) else {
                    break Next::Close;
                };
                if slot.epoch != epoch {
                    epoch = slot.epoch;
                    cursor = None;
                }
                let Some(sub) = slot.subs.get(&id).copied() else {
                    break Next::Close;
                };
                let out = pending_frames(&slot.table, sub, &mut cursor);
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
