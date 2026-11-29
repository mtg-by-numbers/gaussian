//! The lobby's routes over a real socket (21-web-client.md, "Lobby API"):
//! the deck list and a deck's cards, a table started from a deck and
//! played through its seat token, and every refusal: an unknown deck, an
//! illegal deck, a seat count other than four, a wrong token, the table
//! limit (a finished table makes room), card data absent, and an import
//! with an unknown name. Card data for the import is a small fixture in the
//! test's own directory, written from the engine's own deck (names in
//! memory only). Skips, saying so, when the card release is absent.

gx_alloc::install!();

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;

use gx_front::json::{self, Value};
use gx_web::book::Book;
use gx_web::carddb::CardDb;
use gx_web::http::Limits;
use gx_web::lobby::Lobby;
use gx_web::pool::Pool;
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

fn dir(name: &str) -> PathBuf {
    let base = option_env!("CARGO_TARGET_TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let d = base.join(format!("gx-web-lobby-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap_or_else(|e| panic!("{e}"));
    d
}

/// A server with a lobby of `cap` tables over card data `db`.
fn start(
    cap: usize,
    db: Option<CardDb>,
    data: Option<PathBuf>,
) -> Option<(Arc<Shared<Book>>, SocketAddr)> {
    let Some(r) = gx_server::real::commander().unwrap_or_else(|e| panic!("{e}")) else {
        println!("web_lobby: SKIP: {}", gx_front::ogram::ABSENT);
        return None;
    };
    let pool = Pool::get().unwrap_or_else(|e| panic!("{e}"))?;
    let s = table::commander_session(r, 5, true, None).unwrap_or_else(|e| panic!("{e}"));
    let t = Table::new(s, cfg("premade")).unwrap_or_else(|e| panic!("{e}"));
    let mut n = 100u64;
    let mut h = 0u64;
    let make = table::lobby_creator(
        pool,
        cfg("unused"),
        move || {
            n += 1;
            Ok(n)
        },
        move || {
            h += 1;
            Ok(format!("{:032x}", u128::from(h) << 88))
        },
    );
    let lobby = Lobby::open(db, data, None);
    let shared = Shared::with_lobby(t, None, Limits::default(), None, Some((lobby, make, cap)));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
    let sh = Arc::clone(&shared);
    std::thread::spawn(move || serve::serve(listener, sh));
    Some((shared, addr))
}

fn http(addr: SocketAddr, head: &str, body: &str) -> (u16, Value) {
    let mut s = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
    let req = format!(
        "{head}\r\nHost: t\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes())
        .unwrap_or_else(|e| panic!("{e}"));
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    let status = out.get(9..12).and_then(|x| x.parse().ok()).unwrap_or(0);
    let b = out.split_once("\r\n\r\n").map_or("", |(_, b)| b);
    (status, json::parse(b.as_bytes()).unwrap_or(Value::Null))
}

fn get(a: SocketAddr, p: &str) -> (u16, Value) {
    http(a, &format!("GET {p} HTTP/1.1"), "")
}

fn post(a: SocketAddr, p: &str, b: &str) -> (u16, Value) {
    http(a, &format!("POST {p} HTTP/1.1"), b)
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::str).unwrap_or("")
}

fn b(v: &Value, k: &str) -> Option<bool> {
    match v.get(k) {
        Some(Value::Bool(x)) => Some(*x),
        _ => None,
    }
}

fn code(v: &Value) -> &str {
    s(v, "code")
}

#[test]
fn a_table_starts_from_a_deck_and_plays_by_its_token() {
    let Some((sh, a)) = start(4, None, None) else {
        return;
    };
    let (st, lobby) = get(a, "/api/lobby");
    assert_eq!(st, 200);
    assert_eq!(b(&lobby, "carddb"), Some(false), "card data absent");
    assert_eq!(b(&lobby, "persisted"), Some(false));
    let (st, decks) = get(a, "/api/decks");
    assert_eq!(st, 200);
    let decks = decks.arr().unwrap_or_default();
    assert_eq!(decks.len(), 8, "four Commander decks and four bench decks");
    let playable = |d: &&Value| b(d, "playable") == Some(true);
    assert_eq!(decks.iter().filter(playable).count(), 4);

    let (st, d) = get(a, "/api/decks/c2");
    assert_eq!(st, 200);
    let cards = d.get("cards").and_then(Value::arr).unwrap_or_default();
    let total: i64 = cards
        .iter()
        .filter_map(|c| c.get("count").and_then(Value::int))
        .sum();
    assert_eq!(total, 100);
    assert!(
        cards.iter().all(|c| c.get("type_line").is_none()),
        "no card data: engine facts only"
    );

    let (st, t) = post(a, "/api/tables", r#"{"deck":"c2","bots":3}"#);
    assert_eq!(st, 200, "{t:?}");
    let (id, tok) = (s(&t, "id").to_owned(), s(&t, "token").to_owned());
    assert_eq!(s(&t, "join"), format!("/t/{id}?seat=0&token={tok}"));
    let (st, v) = get(
        a,
        &format!("/api/tables/{id}/matches/1/view?seat=0&token={tok}"),
    );
    assert_eq!(st, 200);
    let players = v.get("players").and_then(Value::arr).unwrap_or_default();
    assert_eq!(players.len(), 4);
    assert!(
        players
            .iter()
            .all(|p| p.get("life").and_then(Value::int) == Some(40)),
        "CR 903.7"
    );
    let d = v.get("decision").cloned().unwrap_or(Value::Null);
    let seq = d.get("seq").and_then(Value::int).unwrap_or(0);
    let (st, _) = http(
        a,
        &format!("POST /api/tables/{id}/matches/1/intent HTTP/1.1\r\nAuthorization: Bearer {tok}"),
        &format!(r#"{{"seq":{seq},"player":0,"choices":[0]}}"#),
    );
    assert_eq!(st, 200, "an answer through the new table's token");
    // The pre-made table is untouched and still answers its own token.
    let (st, _) = get(a, "/api/tables/g1/matches/1/view?seat=0&token=premade");
    assert_eq!(st, 200);
    assert_eq!(sh.lock().started(), 1);
}

#[test]
fn refusals_name_their_reason() {
    let Some((_sh, a)) = start(1, None, None) else {
        return;
    };
    let (st, v) = post(a, "/api/tables", r#"{"deck":"nope","bots":3}"#);
    assert_eq!((st, code(&v)), (400, "unknown_deck"));
    let (st, v) = post(a, "/api/tables", r#"{"deck":"b1","bots":3}"#);
    assert_eq!((st, code(&v)), (400, "unplayable"));
    assert!(s(&v, "message").contains("not a Commander deck"), "{v:?}");
    for b in [0, 1, 2, 4] {
        let (st, v) = post(a, "/api/tables", &format!(r#"{{"deck":"c1","bots":{b}}}"#));
        assert_eq!(
            (st, code(&v)),
            (400, "seats"),
            "Commander is four seats, never a duel"
        );
    }
    let (st, v) = post(a, "/api/tables", "not json");
    assert_eq!((st, code(&v)), (400, "bad_request"));
    let (st, v) = get(a, "/api/decks/zz");
    assert_eq!((st, code(&v)), (404, "unknown_deck"));
    let (st, v) = post(
        a,
        "/api/decks",
        r#"{"name":"x","commander":"y","list":"1 z"}"#,
    );
    assert_eq!(
        (st, code(&v)),
        (409, "no_carddb"),
        "no card data: no import"
    );

    let (st, t) = post(a, "/api/tables", r#"{"deck":"c1","bots":3}"#);
    assert_eq!(st, 200);
    let (id, tok) = (s(&t, "id").to_owned(), s(&t, "token").to_owned());
    let (st, _) = get(
        a,
        &format!("/api/tables/{id}/matches/1/view?seat=0&token=premade"),
    );
    assert_eq!(st, 401, "another table's token");
    let (st, v) = get(a, "/api/tables/t404/matches/1/view?seat=0&token=x");
    assert_eq!((st, code(&v)), (404, "gone"));
    let (st, v) = post(a, "/api/tables", r#"{"deck":"c1","bots":3}"#);
    assert_eq!(
        (st, code(&v)),
        (429, "table_limit"),
        "one lobby table at most"
    );
    // A finished table makes room.
    let (st, _) = post(a, &format!("/api/concede?token={tok}"), "");
    assert_eq!(st, 200);
    let (st, v) = post(a, "/api/tables", r#"{"deck":"c1","bots":3}"#);
    assert_eq!(st, 200, "{v:?}");
    let (st, _) = get(
        a,
        &format!("/api/tables/{id}/matches/1/view?seat=0&token={tok}"),
    );
    assert_eq!(st, 404, "the finished table was dropped");
}

/// Writes a card data fixture holding the cards of deck `c3`.
fn fixture(a: SocketAddr, root: &std::path::Path) -> (String, Vec<(i64, String)>) {
    let (_, d) = get(a, "/api/decks/c3");
    let cards = d.get("cards").and_then(Value::arr).unwrap_or_default();
    let mut rows = String::from(
        "#carddb cards v1\noracle_id\tname\tlayout\tmana_cost\tmana_value\ttype_line\tcolors\tcolor_identity\tkeywords\toracle_sha\tfirst_released\tfirst_set\tpaper\n",
    );
    let mut cmd = String::new();
    let mut main = Vec::new();
    for c in cards {
        let (id, name) = (s(c, "oracle_id"), s(c, "name"));
        rows.push_str(&format!(
            "{id}\t{name}\tnormal\t-\t0\tCard\t-\t-\t-\t-\t-\t-\ttrue\n"
        ));
        if b(c, "commander") == Some(true) {
            name.clone_into(&mut cmd);
        } else {
            main.push((
                c.get("count").and_then(Value::int).unwrap_or(1),
                name.to_owned(),
            ));
        }
    }
    let cd = root.join("public/cards");
    std::fs::create_dir_all(&cd).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(cd.join("00.tsv"), rows).unwrap_or_else(|e| panic!("{e}"));
    (cmd, main)
}

fn esc(x: &str) -> String {
    let mut o = String::new();
    gx_server::json::string(&mut o, x);
    o
}

#[test]
fn an_imported_deck_is_resolved_checked_kept_and_played() {
    let Some((_, a0)) = start(2, None, None) else {
        return;
    };
    let root = dir("carddb");
    let (cmd, main) = fixture(a0, &root);
    let data = dir("data");
    let Some((_, a)) = start(2, CardDb::open(&root), Some(data.clone())) else {
        return;
    };
    let (_, lobby) = get(a, "/api/lobby");
    assert_eq!(b(&lobby, "carddb"), Some(true));
    assert_eq!(b(&lobby, "persisted"), Some(true));
    let list: Vec<String> = main.iter().map(|(n, x)| format!("{n} {x}")).collect();
    let bad = format!(
        r#"{{"name":"mine","commander":{},"list":{}}}"#,
        esc(&cmd),
        esc(&format!("{}\n1 No Such Card Here", list.join("\n")))
    );
    let (st, v) = post(a, "/api/decks", &bad);
    assert_eq!((st, code(&v)), (400, "bad_deck"));
    assert!(s(&v, "message").contains("No Such Card Here"), "{v:?}");

    let short = format!(
        r#"{{"name":"short","commander":{},"list":{}}}"#,
        esc(&cmd),
        esc(&list[..3].join("\n"))
    );
    let (st, v) = post(a, "/api/decks", &short);
    assert_eq!(st, 200);
    assert_eq!(b(&v, "playable"), Some(false));
    assert!(s(&v, "problem").contains("exactly 100"), "{v:?}");
    let (st, v) = post(
        a,
        "/api/tables",
        &format!(r#"{{"deck":"{}","bots":3}}"#, s(&v, "id")),
    );
    assert_eq!((st, code(&v)), (400, "unplayable"));

    let good = format!(
        r#"{{"name":"mine","commander":{},"list":{}}}"#,
        esc(&cmd),
        esc(&list.join("\n"))
    );
    let (st, v) = post(a, "/api/decks", &good);
    assert_eq!(st, 200, "{v:?}");
    assert_eq!(b(&v, "playable"), Some(true), "{v:?}");
    let id = s(&v, "id").to_owned();
    assert!(
        data.join(format!("decks/{id}.deck")).is_file(),
        "kept in the data directory"
    );
    let (st, t) = post(a, "/api/tables", &format!(r#"{{"deck":"{id}","bots":3}}"#));
    assert_eq!(st, 200, "{t:?}");
    let (st, d) = get(a, &format!("/api/decks/{id}"));
    assert_eq!(st, 200);
    let first = d
        .get("cards")
        .and_then(Value::arr)
        .and_then(|c| c.first().cloned());
    assert_eq!(
        first.as_ref().map(|c| s(c, "type_line")),
        Some("Card"),
        "card data joined by Oracle id"
    );

    // A new server over the same data directory offers the saved deck again.
    let Some((_, b)) = start(2, CardDb::open(&root), Some(data)) else {
        return;
    };
    let (st, _) = get(b, &format!("/api/decks/{id}"));
    assert_eq!(st, 200);
}
