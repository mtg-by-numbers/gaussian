//! A `view?seq=N` naming a position other than the current one is refused,
//! not answered with the live board (#772): a past view cannot be rebuilt
//! from the game record yet (#646). The current position still answers with
//! the live view, and a `seq` that is not a number is a bad request. Skips,
//! saying so, when the card release is absent.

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
    let s = table::commander_session(r, 5, true, None).unwrap_or_else(|e| panic!("{e}"));
    let t = Table::new(s, cfg("premade")).unwrap_or_else(|e| panic!("{e}"));
    let shared = Shared::new(t, None, Limits::default());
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

#[test]
fn a_past_seq_is_refused_and_the_current_position_answers() {
    let Some((sh, a)) = start() else {
        println!("web_past_view: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    drive_to(&sh, 2);
    let head = sh.lock().table().head();
    assert!(head >= 2, "head {head}");
    let (st, plain) = http(a, VIEW);
    assert_eq!(st, 200, "{plain:?}");
    let (st, past) = http(a, &format!("{VIEW}&seq={}", head - 1));
    assert_eq!(st, 409, "{past:?}");
    assert_eq!(s(&past, "code"), "unsupported", "{past:?}");
    let msg = s(&past, "message");
    assert!(
        msg.contains(&(head - 1).to_string()) && msg.contains(&head.to_string()),
        "the refusal names neither the requested seq nor the current position: {msg}"
    );
    let (st, now) = http(a, &format!("{VIEW}&seq={head}"));
    assert_eq!(st, 200, "{now:?}");
    assert_eq!(
        now.get("turn").and_then(Value::int),
        plain.get("turn").and_then(Value::int),
        "the current position answers the live view: {now:?} vs {plain:?}"
    );
    let (st, bad) = http(a, &format!("{VIEW}&seq=abc"));
    assert_eq!((st, s(&bad, "code")), (400, "bad_request"), "{bad:?}");
}
