//! The wire's message set, pinned (invariant 13, [17](../../../docs/hld/17-wire-protocol.md)).
//!
//! The list of every message kind the server sends and accepts, with each
//! kind's field names, is built by driving the code: a full four-seat game
//! through [`Session`] (`update`, `decision`, `over`, `view`, `replay`), a
//! table through [`Host`] (`created`, `welcome`, `table`, `refused`), the
//! record header (`record`), and every candidate client kind sent to the
//! host and to a live socket (`bye` is read by the connection loop). It is
//! compared with `tests/golden/wire.txt`, one line per kind,
//! `direction kind field,field,...`, sorted. A renamed or removed kind or
//! field fails with the line that went missing; an added one fails with
//! the line to add. `GX_BLESS=1` rewrites the file.
//!
//! A client kind is found only when it is a candidate: the golden file's
//! client kinds, every server kind and `bye` are tried, so a new client
//! kind is first named in the golden file. A client kind's fields are those
//! of the message the test sends, which the host must take. A server
//! kind's fields are the union over every message of that kind the game
//! and the table produce. Skips, saying so, without the card release.

gx_alloc::install!();

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use gx_bench::real::{Real, RealBook};
use gx_server::bot::Policy;
use gx_server::host::{Caps, Host};
use gx_server::net::{self, Shared};
use gx_server::record::{Header, Pins, header_line};
use gx_server::session::{Answer, N, Session};
use gx_server::wire::{self, Value};

const GOLDEN: &str = include_str!("golden/wire.txt");

type Shape = BTreeMap<String, BTreeSet<String>>;

/// Adds `line`'s kind and keys to `shape` under `dir`.
fn note(shape: &mut Shape, dir: &str, line: &str) {
    let v = wire::read(line).unwrap_or_else(|e| panic!("{e}: {line}"));
    let kind = wire::kind(&v);
    if kind.is_empty() {
        return;
    }
    let keys = shape.entry(format!("{dir} {kind}")).or_default();
    for (k, _) in v.obj().unwrap_or_default() {
        if k != "t" {
            keys.insert(k.clone());
        }
    }
}

/// Plays a whole game with the fixed policy at every seat, noting every
/// line each seat is sent, then a resync and the export.
fn game(shape: &mut Shape, r: &Real) {
    let (book, names, setup) = gx_server::real::bench_game(gx_server::real::SEED, false)
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_else(|| panic!("the card release is present"));
    let mut s = Session::new(book, names, setup).unwrap_or_else(|e| panic!("{e}"));
    let mut bots: [Policy; N] = core::array::from_fn(|_| Policy::fixed());
    loop {
        let mut ask = None;
        for seat in 0..N as u8 {
            for line in s.take_out(seat) {
                note(shape, "server", &line);
                let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                if wire::kind(&v) == "decision" {
                    ask = Some((seat, wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"))));
                }
            }
        }
        let Some((seat, a)) = ask else { break };
        let answer = bots[usize::from(seat)].choose(&a);
        s.answer(seat, &answer)
            .unwrap_or_else(|e| panic!("{}", e.reason()));
    }
    for line in s.resync(0) {
        note(shape, "server", &line);
    }
    note(shape, "server", &s.export());
    let h = Header {
        game: "g".into(),
        pins: Pins::current(&r.names),
        seats: vec!["human".into(); N],
        setup: s.setup().clone(),
        source: None,
    };
    note(shape, "file", &header_line(&h));
}

/// Plays until the first cleanup discard (`Choose` over hand) so `wire.txt`
/// pins the pick-list `min` and `max` fields too.
fn discard_ask(shape: &mut Shape, r: &'static Real) {
    let setup = gx_server::real::setup(r, gx_server::real::SEED, false);
    let mut s = Session::new(&r.book, r.names.clone(), setup).unwrap_or_else(|e| panic!("{e}"));
    for _ in 0..200 {
        let mut ask = None;
        for seat in 0..N as u8 {
            for line in s.take_out(seat) {
                note(shape, "server", &line);
                let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                if wire::kind(&v) == "decision" {
                    if v.get("min").is_some() {
                        return;
                    }
                    ask = Some((seat, wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"))));
                }
            }
        }
        let Some((seat, a)) = ask else { break };
        let id = a
            .options
            .iter()
            .find(|o| matches!(o.act.as_str(), "keep" | "pass" | "done"))
            .or(a.options.first())
            .map_or(0, |o| o.id);
        s.answer(seat, &Answer { tag: a.tag, ids: vec![id] })
            .unwrap_or_else(|e| panic!("{}", e.reason()));
    }
    panic!("wire_golden: no Choose decision with min/max reached");
}

/// The golden file's client kinds, every server kind and `bye`.
fn candidates(shape: &Shape) -> BTreeSet<String> {
    let mut c: BTreeSet<String> = BTreeSet::new();
    for l in GOLDEN.lines() {
        let mut w = l.split(' ');
        if w.next() == Some("client") {
            c.extend(w.next().map(String::from));
        }
    }
    for k in shape.keys() {
        c.extend(k.split(' ').nth(1).map(String::from));
    }
    c.insert("bye".into());
    c
}

/// The deck message of seat 0's bench deck, as `[name, count]` lines.
fn deck_line(r: &Real) -> String {
    let mut counts: Vec<(u16, u32)> = Vec::new();
    for &c in &r.decks[0] {
        match counts.iter_mut().find(|x| x.0 == c) {
            Some(x) => x.1 += 1,
            None => counts.push((c, 1)),
        }
    }
    let main: Vec<String> = counts
        .iter()
        .map(|&(c, n)| format!("[{:?},{n}]", r.names[usize::from(c) - 1]))
        .collect();
    format!(
        "{{\"t\":\"deck\",\"v\":1,\"main\":[{}],\"commanders\":[]}}",
        main.join(",")
    )
}

const CREATE: &str =
    r#"{"t":"create","v":1,"format":2,"seats":["human","fixed","fixed","fixed"],"autopay":false}"#;

/// The message the test sends for client kind `k`: the encoders' own for
/// `hello`, `answer` and the bare kinds, a fixed one for `create`/`deck`.
fn specimen(r: &Real, k: &str, game: &str, token: &str) -> String {
    match k {
        "hello" => wire::hello(game, 0, token),
        "answer" => wire::answer(&Answer {
            tag: 0,
            ids: vec![0],
        }),
        "create" => CREATE.into(),
        "deck" => deck_line(r),
        other => wire::bare(other),
    }
}

fn kind_of(line: &str) -> String {
    wire::kind(&wire::read(line).unwrap_or_else(|e| panic!("{e}"))).to_string()
}

fn reason(line: &str) -> String {
    let v = wire::read(line).unwrap_or_else(|e| panic!("{e}"));
    v.get("reason")
        .and_then(Value::str)
        .unwrap_or("")
        .to_string()
}

/// Whether a reply to `k` says the host does not know the kind.
fn unknown(lines: &[String]) -> bool {
    lines.iter().any(|l| {
        kind_of(l) == "refused" && {
            let why = reason(l);
            why.starts_with("unknown message type")
                || why.ends_with("the table is waiting for decks")
        }
    })
}

struct Conn {
    w: TcpStream,
    r: BufReader<TcpStream>,
}

impl Conn {
    fn open(addr: SocketAddr) -> Self {
        let w = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
        let _ = w.set_read_timeout(Some(Duration::from_secs(20)));
        let r = BufReader::new(w.try_clone().unwrap_or_else(|e| panic!("{e}")));
        Self { w, r }
    }

    fn send(&mut self, line: &str) {
        writeln!(self.w, "{line}").unwrap_or_else(|e| panic!("{e}"));
    }

    fn line(&mut self) -> Option<String> {
        let mut s = String::new();
        match self.r.read_line(&mut s) {
            Ok(0) => None,
            Ok(_) => Some(s.trim_end().to_string()),
            Err(e) => panic!("no reply and no close: {e}"),
        }
    }

    /// A seated connection: `hello` until the seat is free again (a
    /// closed connection frees its seat a moment later).
    fn seated(addr: SocketAddr, game: &str, token: &str) -> Self {
        for _ in 0..200_000 {
            let mut c = Self::open(addr);
            c.send(&wire::hello(game, 0, token));
            if c.line().is_some_and(|l| kind_of(&l) != "refused") {
                return c;
            }
            std::thread::yield_now();
        }
        panic!("no seat");
    }
}

/// The candidates the connection loop takes without a reply: sent on a
/// seated socket, the server closes it instead of answering.
fn closing(r: &'static Real, cands: &BTreeSet<String>) -> BTreeSet<String> {
    let mut lobby = gx_server::real::lobby(r, None, false);
    lobby.seed = Box::new(|| Ok(7));
    let shared = Shared::new(Host::with_lobby(lobby, Caps::DEFAULT));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
    let s = Arc::clone(&shared);
    std::thread::spawn(move || net::serve(listener, s));
    let mut c = Conn::open(addr);
    c.send(CREATE);
    let made =
        wire::read(&c.line().unwrap_or_else(|| panic!("closed"))).unwrap_or_else(|e| panic!("{e}"));
    let game = made
        .get("game")
        .and_then(Value::str)
        .unwrap_or("")
        .to_string();
    let token = made
        .get("tokens")
        .and_then(Value::arr)
        .and_then(|t| t.first())
        .and_then(Value::str)
        .unwrap_or("")
        .to_string();
    drop(c);
    let mut out = BTreeSet::new();
    let mut c = Conn::seated(addr, &game, &token);
    c.line(); // the table
    for k in cands {
        if matches!(k.as_str(), "hello" | "create") {
            continue;
        }
        c.send(&wire::bare(k));
        if c.line().is_none() {
            out.insert(k.clone());
            c = Conn::seated(addr, &game, &token);
            c.line();
        }
    }
    out
}

/// A table and a game through the host: notes the server's lines and
/// returns the client kinds the host takes.
fn table(shape: &mut Shape, r: &'static Real, cands: &BTreeSet<String>) -> BTreeSet<String> {
    let mut lobby = gx_server::real::lobby(r, None, false);
    lobby.seed = Box::new(|| Ok(42));
    let mut host = Host::with_lobby(lobby, Caps::DEFAULT);
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let created = host.create(CREATE).unwrap_or_else(|e| panic!("{e}"));
    note(shape, "server", &created);
    taken.insert("create".into());
    let v = wire::read(&created).unwrap_or_else(|e| panic!("{e}"));
    let game = v.get("game").and_then(Value::str).unwrap_or("").to_string();
    let token = v
        .get("tokens")
        .and_then(Value::arr)
        .and_then(|t| t.first())
        .and_then(Value::str)
        .unwrap_or("")
        .to_string();
    let (k, seat) = host
        .hello(&specimen(r, "hello", &game, &token))
        .unwrap_or_else(|e| panic!("hello is not taken: {e}"));
    taken.insert("hello".into());
    // The table before its game: every candidate but the deck.
    let mut see = |host: &mut Host<&'static RealBook>, shape: &mut Shape, kind: &str| {
        host.handle(k, seat, &specimen(r, kind, &game, &token));
        let lines = host.take(k, seat);
        for l in &lines {
            note(shape, "server", l);
        }
        if !unknown(&lines) {
            taken.insert(kind.to_string());
        }
    };
    for kind in cands {
        if !matches!(kind.as_str(), "hello" | "create" | "deck" | "bye") {
            see(&mut host, shape, kind);
        }
    }
    see(&mut host, shape, "deck");
    // The game: the same candidates, the concession last.
    for kind in cands {
        if !matches!(
            kind.as_str(),
            "hello" | "create" | "deck" | "bye" | "concede"
        ) {
            see(&mut host, shape, kind);
        }
    }
    see(&mut host, shape, "concede");
    taken
}

/// The set as text: `direction kind field,field,...`, sorted.
fn render(shape: &Shape) -> String {
    let mut out = String::new();
    for (k, f) in shape {
        let f: Vec<&str> = f.iter().map(String::as_str).collect();
        out.push_str(&format!("{k} {}\n", f.join(",")));
    }
    out
}

fn parse(text: &str) -> Shape {
    let mut m = Shape::new();
    for l in text.lines() {
        let mut w = l.splitn(3, ' ');
        let (Some(d), Some(k)) = (w.next(), w.next()) else {
            continue;
        };
        let f = w.next().unwrap_or("");
        m.insert(
            format!("{d} {k}"),
            f.split(',')
                .filter(|x| !x.is_empty())
                .map(String::from)
                .collect(),
        );
    }
    m
}

/// Every kind and field of the wire is in the golden file and the file
/// has nothing else.
#[test]
fn the_wire_message_set_is_pinned() {
    let Some(r) = gx_server::real::program().unwrap_or_else(|e| panic!("{e}")) else {
        println!("wire_golden: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let mut shape = Shape::new();
    game(&mut shape, r);
    discard_ask(&mut shape, r);
    let cands = candidates(&shape);
    let mut taken = table(&mut shape, r, &cands);
    taken.extend(closing(r, &cands));
    for k in &taken {
        let sample = specimen(r, k, "g", "t");
        note(&mut shape, "client", &sample);
    }
    for k in &taken {
        assert!(
            shape.contains_key(&format!("client {k}")),
            "client {k}: the specimen carries a type"
        );
    }
    let got = render(&shape);
    if std::env::var_os("GX_BLESS").is_some() {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/wire.txt");
        std::fs::write(p, &got).unwrap_or_else(|e| panic!("{e}"));
        return;
    }
    let want = parse(GOLDEN);
    let mut bad: Vec<String> = Vec::new();
    for (k, f) in &want {
        match shape.get(k) {
            None => bad.push(format!("missing kind, was in the golden file: {k}")),
            Some(g) => {
                for x in f.difference(g) {
                    bad.push(format!("missing field {x:?} of {k}"));
                }
            }
        }
    }
    for (k, g) in &shape {
        match want.get(k) {
            None => bad.push(format!("new kind; add the line: {k} {}", join(g))),
            Some(f) => {
                for x in g.difference(f) {
                    bad.push(format!(
                        "new field {x:?}; the line becomes: {k} {}",
                        join(g)
                    ));
                }
            }
        }
    }
    assert!(
        bad.is_empty(),
        "the wire's message set moved (GX_BLESS=1 rewrites tests/golden/wire.txt):\n{}",
        bad.join("\n")
    );
}

fn join(f: &BTreeSet<String>) -> String {
    f.iter().map(String::as_str).collect::<Vec<_>>().join(",")
}
