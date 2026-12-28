//! `view?seq=N` for a past event answers with the seat's own view as of that
//! event, rebuilt from the game record (#646, CR 400.2): equal to the view
//! sent live then (the pending decision apart), naming no card learned later
//! and no card of another seat's hand, while the live table keeps taking
//! intents during a rebuild. A `seq` below 1 or past the head is refused
//! (409), the current position answers with the live view, and a `seq` that
//! is not a number is a bad request. Skips, saying so, when the card release
//! is absent.

gx_alloc::install!();

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;

use gx_front::json::{self, Value};
use gx_web::book::Book;
use gx_web::http::Limits;
use gx_web::serve::{self, Shared};
use gx_web::table::{self, Config, Table};

fn cfg(token: &str) -> Config {
    Config {
        id: "g1".into(),
        human: 0,
        token: token.into(),
        policy: "fixed".into(),
        seed: 5,
        bot_seed: 6,
        autopay: true,
    }
}

/// A server with the pre-made Commander table, no lobby and no card data.
fn start() -> Option<(Arc<Shared<Book>>, SocketAddr)> {
    let r = gx_server::real::commander().unwrap_or_else(|e| panic!("{e}"))?;
    let s = table::commander_session(r, table::Seeds::named(5), true, None).unwrap_or_else(|e| panic!("{e}"));
    let t = Table::new(s, cfg("premade")).unwrap_or_else(|e| panic!("{e}"));
    let shared = Shared::new(t, None, Limits::default());
    shared.enable_past();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
    let sh = Arc::clone(&shared);
    std::thread::spawn(move || serve::serve(listener, sh));
    Some((shared, addr))
}

fn http(addr: SocketAddr, path: &str) -> (u16, Value) {
    let mut s = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    s.write_all(req.as_bytes())
        .unwrap_or_else(|e| panic!("{e}"));
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    let status = out.get(9..12).and_then(|x| x.parse().ok()).unwrap_or(0);
    let b = out.split_once("\r\n\r\n").map_or("", |(_, b)| b);
    (status, json::parse(b.as_bytes()).unwrap_or(Value::Null))
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::str).unwrap_or("")
}

/// Answers the human seat's decisions with their first option until the
/// table's head reaches `n` (two events is enough for a past position).
fn drive_to(sh: &Arc<Shared<Book>>, n: i64) {
    for _ in 0..20 {
        if sh.lock().table().head() >= n {
            return;
        }
        let p = sh.lock().table().pending().map(str::to_owned);
        let Some(p) = p else {
            let head = sh.lock().table().head();
            panic!("head {head} with no decision pending");
        };
        let v = json::parse(p.as_bytes()).unwrap_or_else(|e| panic!("{e:?}: {p}"));
        let seq = v.get("seq").and_then(Value::int).unwrap_or(0);
        sh.lock()
            .table_mut()
            .intent(seq, 0, &[0])
            .unwrap_or_else(|e| panic!("{e:?}"));
    }
    let head = sh.lock().table().head();
    panic!("head stayed at {head}");
}

/// The base view URL, with the seat and token a read route needs.
const VIEW: &str = "/api/tables/g1/matches/1/view?seat=0&token=premade";

/// A view without its pending decision, as text.
fn board(v: &Value) -> String {
    let rest: Vec<_> = v
        .obj()
        .unwrap_or_default()
        .iter()
        .filter(|(k, _)| k != "decision")
        .collect();
    format!("{rest:?}")
}

/// Plays the human seat's first options until turn `turns` begins, keeping
/// the live view and head at the first decision of each new turn.
fn play_turns(sh: &Arc<Shared<Book>>, a: SocketAddr, turns: i64) -> Vec<(i64, Value)> {
    let mut kept: Vec<(i64, Value)> = Vec::new();
    let mut last = -1;
    for _ in 0..2000 {
        let (head, turn) = {
            let g = sh.lock();
            (g.table().head(), g.table().turn())
        };
        if turn != last {
            last = turn;
            let (st, v) = http(a, VIEW);
            assert_eq!(st, 200, "{v:?}");
            kept.push((head, v));
        }
        if turn >= turns || sh.lock().table().over() {
            return kept;
        }
        drive_to(sh, head + 1);
        serve::bots(sh, "g1");
    }
    panic!("turn {turns} not reached");
}

fn view_at(a: SocketAddr, seq: i64) -> Value {
    let (st, v) = http(a, &format!("{VIEW}&seq={seq}"));
    assert_eq!(st, 200, "seq {seq}: {v:?}");
    v
}

#[test]
fn a_past_view_equals_the_one_sent_live() {
    let Some((sh, a)) = start() else {
        println!("web_past_view: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let kept = play_turns(&sh, a, 3);
    assert!(kept.len() >= 3, "{} turn starts", kept.len());
    for (seq, live) in &kept {
        let past = view_at(a, *seq);
        assert_eq!(board(&past), board(live), "seq {seq}");
    }
}

#[test]
fn a_current_or_missing_position_is_not_rebuilt() {
    let Some((sh, a)) = start() else {
        println!("web_past_view: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    drive_to(&sh, 2);
    let head = sh.lock().table().head();
    let (st, plain) = http(a, VIEW);
    assert_eq!(st, 200, "{plain:?}");
    let (st, now) = http(a, &format!("{VIEW}&seq={head}"));
    assert_eq!(st, 200, "{now:?}");
    assert_eq!(board(&now), board(&plain));
    for seq in [0, -3, head + 1] {
        let (st, e) = http(a, &format!("{VIEW}&seq={seq}"));
        assert_eq!((st, s(&e, "code")), (409, "unsupported"), "seq {seq}: {e:?}");
        let msg = s(&e, "message");
        assert!(msg.contains(&seq.to_string()) && msg.contains(&head.to_string()), "{msg}");
    }
    let (st, bad) = http(a, &format!("{VIEW}&seq=abc"));
    assert_eq!((st, s(&bad, "code")), (400, "bad_request"), "{bad:?}");
}

/// Every card name a view states (the `name` of an object that is no seat).
fn card_names(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Obj(m) => {
            let seat = m.iter().any(|(k, _)| k == "seat");
            for (k, x) in m {
                match (k.as_str(), x.str()) {
                    ("name", Some(n)) if !seat => out.push(n.to_owned()),
                    _ => card_names(x, out),
                }
            }
        }
        Value::Arr(a) => a.iter().for_each(|x| card_names(x, out)),
        _ => {}
    }
}

#[test]
fn a_past_view_names_nothing_learned_later_and_no_other_hand() {
    let Some((sh, a)) = start() else {
        println!("web_past_view: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let kept = play_turns(&sh, a, 3);
    let (Some((first, early)), Some((_, late))) = (kept.first(), kept.last()) else {
        panic!("no views kept");
    };
    let (mut then, mut later) = (Vec::new(), Vec::new());
    card_names(early, &mut then);
    card_names(late, &mut later);
    let learned: Vec<_> = later.iter().filter(|n| !then.contains(n)).collect();
    assert!(!learned.is_empty(), "the late view names nothing new: {later:?}");
    let past = view_at(a, *first);
    let mut named = Vec::new();
    card_names(&past, &mut named);
    for n in &learned {
        assert!(!named.contains(n), "the view at seq {first} names {n}, learned later");
    }
    for (seq, _) in &kept {
        let v = view_at(a, *seq);
        for p in v.get("players").and_then(Value::arr).unwrap_or_default() {
            if p.get("seat").and_then(Value::int) != Some(0) {
                let hand = p.get("hand").and_then(Value::arr).unwrap_or_default();
                assert!(hand.is_empty(), "seq {seq}: another seat's hand is named: {p:?}");
            }
        }
    }
}

#[test]
fn the_live_table_takes_an_intent_while_past_views_rebuild() {
    let Some((sh, a)) = start() else {
        println!("web_past_view: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let kept = play_turns(&sh, a, 3);
    let seq = kept.first().map_or(1, |k| k.0);
    let readers: Vec<_> = (0..2)
        .map(|_| std::thread::spawn(move || http(a, &format!("{VIEW}&seq={seq}")).0))
        .collect();
    let head = sh.lock().table().head();
    drive_to(&sh, head + 1);
    for r in readers {
        assert_eq!(r.join().unwrap_or(0), 200);
    }
    assert!(sh.lock().table().head() > head);
}
