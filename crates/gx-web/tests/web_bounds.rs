//! The browser adapter's bounds, each hit (W6-3, W6-4, W6-12; 17,
//! "Adapter to the reference web client"): an event stream without the
//! seat's token is answered 401 and closed at once, so the audit's probe
//! (70 such streams, then the seated client's request) no longer locks the
//! seat out; a seat's streams are capped, the oldest closed; a stream that
//! never subscribes, or idles, is closed after counted keep-alives; a
//! request that trickles in is closed after its counted reads; the gate
//! answers 503 past its cap and frees its places; the bots play in slices
//! that end where one whole run ends; the seed is drawn, not the constant.
//! Every table here is `--demo`'s invented cards: no card release needed.

gx_alloc::install!();

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use gx_scenario::run::engine::ScenarioProgram;
use gx_server::session::Session;
use gx_web::http::Limits;
use gx_web::serve::{self, Shared};
use gx_web::table::{Config, Seeds, Table};

const TOKEN: &str = "bounds-token-0";

type Sh = Arc<Shared<ScenarioProgram>>;

fn table(seed: u64) -> Table<ScenarioProgram> {
    let (prog, names, setup) = gx_web::demo::game(seed, true).unwrap_or_else(|e| panic!("{e}"));
    let session = Session::new(prog, names, setup).unwrap_or_else(|e| panic!("{e}"));
    let cfg = Config {
        id: "g1".into(),
        human: 0,
        token: TOKEN.into(),
        policy: "random".into(),
        seed,
        bot_seed: seed ^ 0x5eed,
        autopay: true,
    };
    Table::new(session, cfg).unwrap_or_else(|e| panic!("{e}"))
}

fn start(limits: Limits) -> (Sh, SocketAddr) {
    let shared = Shared::new(table(9), None, limits);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
    let s = Arc::clone(&shared);
    std::thread::spawn(move || serve::serve(listener, s));
    (shared, addr)
}

fn connect(addr: SocketAddr) -> TcpStream {
    let s = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    s
}

/// Everything the server sends until it closes: (status, text).
fn rest(mut s: TcpStream) -> (u16, String) {
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    let out = String::from_utf8_lossy(&out).into_owned();
    (
        out.get(9..12).and_then(|x| x.parse().ok()).unwrap_or(0),
        out,
    )
}

fn get(addr: SocketAddr, path: &str) -> (u16, String) {
    let mut s = connect(addr);
    let req = format!("GET {path} HTTP/1.1\r\nHost: t\r\n\r\n");
    s.write_all(req.as_bytes())
        .unwrap_or_else(|e| panic!("{e}"));
    rest(s)
}

fn pending(addr: SocketAddr) -> (u16, String) {
    get(
        addr,
        &format!("/api/tables/g1/matches/1/pending?seat=0&token={TOKEN}"),
    )
}

/// A stream request; the socket, its first bytes read (the `hello`).
fn open_stream(addr: SocketAddr, token: Option<&str>) -> TcpStream {
    let mut s = connect(addr);
    let q = token.map(|t| format!("?token={t}")).unwrap_or_default();
    let req = format!("GET /api/stream{q} HTTP/1.1\r\nHost: t\r\n\r\n");
    s.write_all(req.as_bytes())
        .unwrap_or_else(|e| panic!("{e}"));
    s
}

/// Reads a stream until `want` has been seen.
fn read_until(s: &mut TcpStream, want: &str) -> String {
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    while !String::from_utf8_lossy(&out).contains(want) {
        let n = s.read(&mut buf).unwrap_or_else(|e| panic!("{e}"));
        assert!(
            n > 0,
            "closed before {want}: {}",
            String::from_utf8_lossy(&out)
        );
        out.extend_from_slice(buf.get(..n).unwrap_or_default());
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Waits, a bounded count of 5 ms timed waits (no clock is read), for `f`.
fn eventually(mut f: impl FnMut() -> bool) -> bool {
    let (_tx, rx) = mpsc::channel::<()>();
    for _ in 0..2000 {
        if f() {
            return true;
        }
        let _ = rx.recv_timeout(Duration::from_millis(5));
    }
    f()
}

/// W6-3, the audit's probe as a test: 70 event streams without the token
/// (more than the gate's 64 places) are each answered 401 and closed at
/// once; none holds a place; the seated client's next request is answered.
#[test]
fn streams_without_the_token_are_refused_at_once_and_hold_no_place() {
    let (sh, addr) = start(Limits::default());
    // The gate rightly answers 503 while 64 handlers are still reading, and
    // a handler's place is freed only once it has answered and the socket
    // reads EOF. So the 70 go in waves of 35 (under the cap), each wave read
    // to its close before the next opens: the waited-on condition is the
    // places coming back, not the clock. Together they exceed the cap, so a
    // stream that held its place would show as a 503 in a later wave.
    for _ in 0..2 {
        let wave: Vec<TcpStream> = (0..35).map(|_| open_stream(addr, None)).collect();
        for s in wave {
            let (status, body) = rest(s);
            assert_eq!(status, 401, "{body}");
        }
    }
    let wrong = open_stream(addr, Some("not-the-token"));
    assert_eq!(rest(wrong).0, 401);
    assert!(eventually(|| sh.open() == 0), "places held: {}", sh.open());
    assert_eq!(sh.streams(), 0);
    assert_eq!(pending(addr).0, 200, "the seat is not locked out");
}

/// W6-3: a seat's streams are capped (`Limits::streams`); a new one closes
/// the oldest, so a page that reloads never locks its seat out, and a
/// stream gives its gate place back once it is admitted.
#[test]
fn a_seats_streams_are_capped_and_the_oldest_is_closed() {
    let lim = Limits {
        streams: 2,
        ..Limits::default()
    };
    let (sh, addr) = start(lim);
    let mut a = open_stream(addr, Some(TOKEN));
    read_until(&mut a, "event: hello");
    let mut b = open_stream(addr, Some(TOKEN));
    read_until(&mut b, "event: hello");
    assert_eq!(sh.streams(), 2);
    let mut c = open_stream(addr, Some(TOKEN));
    read_until(&mut c, "event: hello");
    let (_, tail) = rest(a);
    assert!(!tail.contains("event:"), "the oldest is closed: {tail}");
    assert!(eventually(|| sh.streams() == 2), "{}", sh.streams());
    assert!(eventually(|| sh.open() == 0), "streams hold no gate place");
    assert_eq!(pending(addr).0, 200);
    drop((b, c));
}

/// W6-3: the idle bounds are counted keep-alives, not a clock: a stream
/// that never subscribes is closed after `unfocused_pings`; a subscribed
/// one is sent its primer, then closed after `idle_pings` with no frame.
#[test]
fn idle_streams_are_closed_after_counted_keepalives() {
    let lim = Limits {
        ping: Duration::from_millis(20),
        unfocused_pings: 2,
        idle_pings: 3,
        ..Limits::default()
    };
    let (_, addr) = start(lim);
    let mut lone = open_stream(addr, Some(TOKEN));
    // The pings are counted wherever they arrive: a read that returns the
    // hello may already hold the first of them.
    let seen = read_until(&mut lone, "event: hello");
    let (_, tail) = rest(lone);
    let pings = seen.matches(": ping").count() + tail.matches(": ping").count();
    assert_eq!(pings, 2, "{seen}{tail}");

    // A second table whose unfocused bound is out of reach, so the stream
    // cannot be closed before the subscription arrives, however slowly.
    let lim = Limits {
        unfocused_pings: u32::MAX,
        ..lim
    };
    let (sh, addr) = start(lim);
    let mut s = open_stream(addr, Some(TOKEN));
    let hello = read_until(&mut s, "event: hello");
    let session = hello
        .split("\"session\":\"")
        .nth(1)
        .and_then(|x| x.split('"').next())
        .unwrap_or_else(|| panic!("{hello}"))
        .to_owned();
    let body = format!(r#"{{"session":"{session}","table":"g1","mode":"focus"}}"#);
    let mut sub = connect(addr);
    let req = format!(
        "POST /api/subscribe HTTP/1.1\r\nHost: t\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    sub.write_all(req.as_bytes())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(rest(sub).0, 200);
    let (_, tail) = rest(s);
    assert!(tail.contains("event: snapshot"), "{tail:.300}");
    // Only the keep-alives after the primer count: those before the
    // subscription arrived reset to nothing, however long it took.
    let after = tail.split("event: snapshot").nth(1).unwrap_or_default();
    assert_eq!(after.matches(": ping").count(), 3, "{tail:.300}");
    assert!(eventually(|| sh.streams() == 0));
}

/// W6-3: one bound for the whole request: a request that arrives a byte at
/// a time is answered 408 after `Limits::reads` reads, whatever each read's
/// own timeout.
#[test]
fn a_trickled_request_is_closed_after_its_reads() {
    let lim = Limits {
        reads: 4,
        ..Limits::default()
    };
    let (sh, addr) = start(lim);
    let mut s = connect(addr);
    let mut sent = 0;
    // One byte at a time, each only once the server has taken it (its next
    // read has begun), so no two bytes share a read; the server's answer
    // follows its refused read, whenever that is scheduled.
    for &b in b"GET /api/tables HTTP/1.1\r\nHost: t\r\n\r\n" {
        if s.write_all(&[b]).is_err() {
            break;
        }
        sent += 1;
        assert!(
            eventually(|| sh.reads() > sent),
            "the server took byte {sent}"
        );
        if sent >= lim.reads {
            break;
        }
    }
    let mut got = Vec::new();
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    let mut tail = Vec::new();
    let _ = s.read_to_end(&mut tail);
    got.extend(tail);
    let text = String::from_utf8_lossy(&got);
    assert!(
        text.starts_with("HTTP/1.1 408"),
        "after {sent} bytes: {text}"
    );
    assert!(sent <= 5, "closed after {sent} bytes");
    assert!(eventually(|| sh.open() == 0));
}

/// The gate's cap: connections being read are answered 503 past
/// `Limits::connections`; the held places come back when their reads time
/// out.
#[test]
fn the_gate_refuses_past_its_cap_and_frees_its_places() {
    let lim = Limits {
        connections: 3,
        // The silent connections must still be held when the third request
        // is answered; their timeout is what frees them, so it is long
        // against any scheduling stall and the test waits it out.
        head_timeout: Duration::from_secs(2),
        ..Limits::default()
    };
    let (sh, addr) = start(lim);
    let silent: Vec<TcpStream> = (0..3).map(|_| connect(addr)).collect();
    assert!(eventually(|| sh.open() == 3));
    assert_eq!(get(addr, "/api/tables").0, 503);
    for s in silent {
        assert_eq!(rest(s).0, 408);
    }
    assert!(eventually(|| sh.open() == 0));
    assert_eq!(get(addr, "/api/tables").0, 200);
}

/// W6-12: the bots play in slices (the lock let go between them) and the
/// slices end exactly where one whole run ends: the same frames, view and
/// pending decision. While they play no decision is pending, so a second
/// intent is refused, not interleaved.
#[test]
fn bots_in_slices_end_where_one_run_ends() {
    let mut whole = table(21);
    let mut sliced = table(21);
    let mut most = 0;
    for turn in 0..12 {
        let Some(p) = whole.pending().map(str::to_owned) else {
            break;
        };
        let v = gx_front::json::parse(p.as_bytes()).unwrap_or_else(|e| panic!("{e:?}"));
        let seq = v
            .get("seq")
            .and_then(gx_front::json::Value::int)
            .unwrap_or(0);
        whole
            .intent(seq, 0, &[0])
            .unwrap_or_else(|e| panic!("{e:?}"));
        sliced
            .answer(seq, 0, &[0])
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(
            sliced.answer(seq, 0, &[0]).map_err(|e| e.0),
            Err(409),
            "turn {turn}: nothing is pending while the bots play"
        );
        let mut slices = 1;
        while !sliced.drain_some(1) {
            slices += 1;
        }
        most = most.max(slices);
        assert_eq!(sliced.frames_from(0), whole.frames_from(0), "turn {turn}");
        assert_eq!(sliced.view(), whole.view());
        assert_eq!(sliced.pending(), whole.pending());
    }
    assert!(most > 1, "some run took several slices: {most}");
}

/// W6-4: with no seed named, the game's seed is a draw from the system's
/// random source and the bots' a second draw; a named seed is kept, the
/// bots' still drawn. Two draws differ.
#[test]
fn the_seed_is_drawn_unless_the_host_names_one() {
    let mut n = 100u64;
    let mut fake = || {
        n += 1;
        Ok(n)
    };
    assert_eq!(
        Seeds::draw(None, &mut fake),
        Ok(Seeds {
            game: 101,
            bots: 102,
            mask: 103
        })
    );
    assert_eq!(
        Seeds::draw(Some(7), &mut fake),
        Ok(Seeds {
            game: 7,
            bots: 104,
            mask: 0
        })
    );
    let a = Seeds::draw(None, gx_server::real::fresh_seed).unwrap_or_else(|e| panic!("{e}"));
    let b = Seeds::draw(None, gx_server::real::fresh_seed).unwrap_or_else(|e| panic!("{e}"));
    assert_ne!(a, b);
    assert_ne!(a.game, gx_server::real::SEED);
    assert_ne!(a.game, a.bots);
}

/// S9: a table takes a bounded number of answers, then halts: the events
/// and frames of one table cannot grow without end.
#[test]
fn a_table_halts_past_its_answer_cap() {
    let mut t = table(31);
    t.set_answer_cap(1);
    let seq = |t: &Table<ScenarioProgram>| {
        let p = t.pending().map(str::to_owned).unwrap_or_default();
        gx_front::json::parse(p.as_bytes())
            .ok()
            .and_then(|v| v.get("seq").and_then(gx_front::json::Value::int))
            .unwrap_or(0)
    };
    let first = seq(&t);
    assert_eq!(t.answer(first, 0, &[0]).map_err(|e| e.1), Ok(()));
    while !t.drain_some(64) {}
    let second = seq(&t);
    let out = t.answer(second, 0, &[0]);
    assert_eq!(out.map_err(|e| e.1), Err("limit"));
    assert!(t.over(), "the table halted");
    assert!(t.halted().is_some_and(|h| h.contains("answer limit")));
}

/// The seat's token is compared in constant time (`gx_server::host::same`):
/// an equal token passes; one of the same length that differs at the end,
/// at the start, a prefix, an extension and none do not.
#[test]
fn the_seats_token_is_compared_whole() {
    let t = table(3);
    assert!(t.token_ok(Some(TOKEN)));
    assert!(t.authorised(Some(0), Some(TOKEN)));
    let last = TOKEN.len() - 1;
    let (head, tail) = (
        TOKEN.get(..last).unwrap_or(""),
        TOKEN.get(1..).unwrap_or(""),
    );
    for bad in [
        format!("{head}X"),
        format!("X{tail}"),
        head.to_owned(),
        format!("{TOKEN}0"),
    ] {
        assert!(!t.token_ok(Some(&bad)), "{bad}");
        assert!(!t.authorised(Some(0), Some(&bad)), "{bad}");
    }
    assert!(!t.token_ok(None));
    assert!(!t.authorised(Some(1), Some(TOKEN)), "the wrong seat");
}
