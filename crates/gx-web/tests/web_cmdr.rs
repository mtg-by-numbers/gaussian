//! A four-seat Commander game of real cards played over HTTP the way the
//! reference web client plays it (17, "Commander at the table"): a scripted
//! person at seat 0 against three fixed bots, to the end.
//!
//! The person casts its commander whenever that is offered (CR 903.8),
//! answers yes to every commander move offer (CR 903.9a, 903.9b), blocks
//! with its first listed blocker, declares no attackers, plays a land when
//! one is listed (so the commander can be paid for), and otherwise takes
//! the first option. Checked on the way: 40 life at the start (CR 903.7);
//! every seat shows a commander in the command zone (903.6); once the
//! commander is cast, dies and is cast again, `commander_casts` is 2 and
//! the second listed cost carries the tax (903.8); no other seat's hand is
//! ever in a view (CR 400.2); the last frame has a winner and each losing
//! seat's cause. Then the new routes: 401 without the token, the deck
//! request's bounds and refusals, a person's own deck, and a concession.
//! Skips, saying so, when the card release is absent.

gx_alloc::install!();

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;

use gx_front::json::{self, Value};
use gx_server::real::RealCmdr;
use gx_view::ce::part::Program;
use gx_web::http::Limits;
use gx_web::serve::{self, Shared};
use gx_web::table::{self, Config, Table};

const TOKEN: &str = "cmdr-token-0";
const SEED: u64 = 3;

type Sh = Arc<Shared<gx_web::book::Book>>;

fn start() -> Option<(Sh, SocketAddr, &'static RealCmdr)> {
    let r = gx_server::real::commander().unwrap_or_else(|e| panic!("{e}"))?;
    let cfg = || Config {
        id: "g1".into(),
        human: 0,
        token: TOKEN.into(),
        policy: "fixed".into(),
        seed: SEED,
        bot_seed: SEED,
        autopay: true,
    };
    let s = table::commander_session(r, table::Seeds::named(SEED), true, None).unwrap_or_else(|e| panic!("{e}"));
    let t = Table::new(s, cfg()).unwrap_or_else(|e| panic!("{e}"));
    let mut next = SEED;
    let maker = table::commander_maker(r, cfg(), move || {
        next += 1;
        Ok(next)
    });
    let shared = Shared::with_maker(t, None, Limits::default(), Some(maker));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
    let sh = Arc::clone(&shared);
    std::thread::spawn(move || serve::serve(listener, sh));
    Some((shared, addr, r))
}

fn http(addr: SocketAddr, head: &str, body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
    let req = format!(
        "{head}\r\nHost: test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes())
        .unwrap_or_else(|e| panic!("{e}"));
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    let status = out.get(9..12).and_then(|x| x.parse().ok()).unwrap_or(0);
    let body = out.split_once("\r\n\r\n").map_or("", |(_, b)| b).to_owned();
    (status, body)
}

fn get(addr: SocketAddr, path: &str) -> (u16, String) {
    http(addr, &format!("GET {path} HTTP/1.1"), "")
}

fn post(addr: SocketAddr, path: &str, auth: bool, body: &str) -> (u16, String) {
    let head = if auth {
        format!("POST {path} HTTP/1.1\r\nAuthorization: Bearer {TOKEN}")
    } else {
        format!("POST {path} HTTP/1.1")
    };
    http(addr, &head, body)
}

fn parse(s: &str) -> Value {
    json::parse(s.as_bytes()).unwrap_or_else(|e| panic!("{e:?}: {s}"))
}

fn arr<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k).and_then(Value::arr).unwrap_or_default()
}

fn int(v: &Value, k: &str) -> i64 {
    v.get(k).and_then(Value::int).unwrap_or(-1)
}

fn st<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::str).unwrap_or("")
}

const Q: &str = "seat=0&token=cmdr-token-0";

fn view(addr: SocketAddr) -> Value {
    let (code, v) = get(addr, &format!("/api/tables/g1/matches/1/view?{Q}"));
    assert_eq!(code, 200, "view: {v}");
    let v = parse(&v);
    // CR 400.2: another seat's hand never reaches seat 0.
    for p in arr(&v, "players").iter().skip(1) {
        assert!(arr(p, "hand").is_empty(), "another seat's hand in a view");
    }
    v
}

/// What the script saw of its commander.
#[derive(Default)]
struct Seen {
    /// Labels of command-zone casts offered, in order of the casts made.
    casts: Vec<String>,
    /// Commander offers answered yes.
    offers: usize,
    /// `commander_casts` of seat 0 once it reached 2.
    casts_two: bool,
}

/// The script's answer to decision `d` (option indexes).
fn choose(d: &Value, seen: &mut Seen) -> Vec<i64> {
    let opts = arr(d, "options");
    let find = |f: &dyn Fn(&Value) -> bool| opts.iter().position(f).map(|i| i as i64);
    match st(d, "kind") {
        "attackers" => return Vec::new(),
        "trigger_order" => return (0..opts.len() as i64).collect(),
        _ => {}
    }
    if st(d, "topic") == "commander" {
        seen.offers += 1;
        return vec![find(&|o| st(o, "kind") == "yes").unwrap_or(0)];
    }
    let cmdr = |o: &Value| st(o, "kind") == "cast" && st(o, "zone") == "command";
    if let Some(i) = find(&cmdr) {
        let label = opts
            .get(i as usize)
            .map_or("", |o| st(o, "label"))
            .to_owned();
        seen.casts.push(label);
        return vec![i];
    }
    if let Some(i) = find(&|o| st(o, "kind") == "play_land") {
        return vec![i];
    }
    vec![0]
}

/// Plays seat 0 by the script to the game's end; returns what it saw.
fn play(addr: SocketAddr) -> Seen {
    let mut seen = Seen::default();
    for _ in 0..20_000 {
        let (code, d) = get(addr, &format!("/api/tables/g1/matches/1/pending?{Q}"));
        if code == 409 {
            break;
        }
        assert_eq!(code, 200, "pending: {d}");
        let d = parse(&d);
        let choices = choose(&d, &mut seen);
        let body = format!(
            r#"{{"seq":{},"player":0,"choices":[{}]}}"#,
            int(&d, "seq"),
            choices
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(",")
        );
        let (code, r) = post(addr, "/api/tables/g1/matches/1/intent", true, &body);
        assert_eq!(code, 200, "intent {body}: {r}");
        if seen.casts.len() >= 2 && !seen.casts_two {
            let v = view(addr);
            let me = arr(&v, "players").first().cloned().unwrap_or(Value::Null);
            let casts: Vec<i64> = arr(&me, "commander_casts")
                .iter()
                .filter_map(Value::int)
                .collect();
            // CR 601.2b, 601.2f: a commander with {X} in its cost announces X
            // and pays after the cast is chosen, and the count (CR 903.8)
            // reaches 2 when the cast completes; until then it is still 1.
            assert!(
                casts == [1] || casts == [2],
                "commander_casts during the second cast: {casts:?}"
            );
            seen.casts_two = casts == [2];
        }
    }
    seen
}

fn last_frame(sh: &Sh) -> Value {
    let hub = sh.lock();
    // No stream is open, so the table holds no frame: the last one is
    // written again from the final board, as the table wrote it.
    let f = gx_web::frames::match_end(hub.table());
    drop(hub);
    let data = f
        .lines()
        .find_map(|l| l.strip_prefix("data: "))
        .unwrap_or("{}");
    parse(data)
}

#[test]
fn a_commander_game_to_the_end_through_the_reference_client_protocol() {
    let Some((sh, addr, r)) = start() else {
        println!("web_cmdr: SKIP: no card release in .cards/oracle-grammar");
        return;
    };
    // CR 903.6, 903.7: 40 life, each commander in its owner's command zone.
    let v0 = view(addr);
    let players = arr(&v0, "players");
    assert_eq!(players.len(), 4);
    for (s, p) in players.iter().enumerate() {
        assert_eq!(int(p, "life"), 40, "seat {s} life");
        let command = arr(p, "command");
        assert_eq!(command.len(), 1, "seat {s} command zone");
        assert!(command.iter().all(|c| c.get("commander").is_some()));
        assert_eq!(arr(p, "commanders").len(), 1, "seat {s} roster");
        let casts: Vec<i64> = arr(p, "commander_casts")
            .iter()
            .filter_map(Value::int)
            .collect();
        assert_eq!(casts, [0], "seat {s} casts");
    }
    let seen = play(addr);
    println!("web_cmdr: casts {:?}, offers {}", seen.casts, seen.offers);
    // CR 903.8: cast, died, returned (903.9a), cast again with tax {2}.
    assert!(
        seen.casts.len() >= 2,
        "the commander was cast twice: {:?}",
        seen.casts
    );
    assert!(seen.offers >= 1, "a commander offer was answered");
    assert!(seen.casts_two);
    let first = seen.casts.first().map_or("", String::as_str);
    let second = seen.casts.get(1).map_or("", String::as_str);
    assert!(!first.contains("tax"), "first cast pays no tax: {first}");
    assert!(
        second.contains("(tax {2})"),
        "second cast carries the tax: {second}"
    );
    // The listed cost carries the tax in its generic part.
    let card = r.commanders[0];
    let generic = r
        .book
        .spell(card, 0)
        .and_then(|sp| sp.cost.last().copied())
        .map_or(0, i64::from);
    assert!(
        second.contains(&format!("{{{}}}", generic + 2)),
        "cost with tax: {second}"
    );
    // The end: a winner and each losing seat's cause; the seed is shown.
    let end = last_frame(&sh);
    assert_eq!(st(&end, "t"), "match_end", "{end:?}");
    let body = end.get("body").cloned().unwrap_or(Value::Null);
    assert_eq!(st(&body, "result"), "win", "{body:?}");
    assert!(int(&body, "winner") >= 0);
    let losses = arr(&body, "losses");
    assert_eq!(losses.len(), 3, "three seats lost: {body:?}");
    for l in losses {
        assert!(!st(l, "cause").is_empty());
    }
    assert_eq!(int(&body, "seed"), SEED as i64);
    let v = view(addr);
    assert!(matches!(v.get("over"), Some(Value::Bool(true))));

    // Never trust the client: every new route wants the token first.
    for path in ["/api/concede", "/api/table"] {
        let (code, _) = post(addr, path, false, "{}");
        assert_eq!(code, 401, "{path} without the token");
        let (code, _) = post(addr, &format!("{path}?token=wrong"), false, "{}");
        assert_eq!(code, 401, "{path} with a wrong token");
    }
    // The deck request's bounds: 101 names, 4 KiB, an unknown name.
    let names: Vec<String> = (0..101).map(|i| format!("\"n{i}\"")).collect();
    let body = format!(r#"{{"deck":{{"main":[{}]}}}}"#, names.join(","));
    let (code, m) = post(addr, "/api/table", true, &body);
    assert_eq!(code, 400, "101 names: {m}");
    let big = format!(r#"{{"deck":{{"main":["{}"]}}}}"#, "x".repeat(4100));
    let (code, _) = post(addr, "/api/table", true, &big);
    assert_eq!(code, 413, "over 4 KiB");
    let (code, m) = post(
        addr,
        "/api/table",
        true,
        r#"{"deck":{"main":["No Such Card"],"commanders":[]}}"#,
    );
    assert_eq!(code, 400);
    assert!(m.contains("unknown card"), "{m}");

    // A person's own deck: deck 0's lines by name, its commander.
    let name = |c: u16| r.names.get(usize::from(c) - 1).cloned().unwrap_or_default();
    let mut lines: Vec<(String, u16)> = Vec::new();
    for &c in &r.decks[0] {
        match lines.iter_mut().find(|(n, _)| *n == name(c)) {
            Some(l) => l.1 += 1,
            None => lines.push((name(c), 1)),
        }
    }
    let main: Vec<String> = lines
        .iter()
        .map(|(n, k)| format!("[{},{k}]", json_str(n)))
        .collect();
    let body = format!(
        r#"{{"deck":{{"main":[{}],"commanders":[{}]}}}}"#,
        main.join(","),
        json_str(&name(r.commanders[0]))
    );
    assert!(
        body.len() <= serve::TABLE_BODY,
        "deck request {} bytes",
        body.len()
    );
    let (code, m) = post(addr, "/api/table", true, &body);
    assert_eq!(code, 200, "own deck: {m}");
    let v = view(addr);
    assert!(matches!(v.get("over"), Some(Value::Bool(false))));
    assert_eq!(int(&v, "winner"), -1);

    // A concession (CR 104.3a): the bots play on; the last frame says why.
    let (code, m) = post(addr, "/api/concede", true, "");
    assert_eq!(code, 200, "concede: {m}");
    let end = last_frame(&sh);
    let body = end.get("body").cloned().unwrap_or(Value::Null);
    let me = arr(&body, "losses")
        .iter()
        .find(|l| int(l, "seat") == 0)
        .map(|l| st(l, "cause").to_owned());
    assert_eq!(me.as_deref(), Some("conceded"), "{body:?}");
    let (code, _) = post(addr, "/api/concede", true, "");
    assert_eq!(code, 409, "a second concession");
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}
