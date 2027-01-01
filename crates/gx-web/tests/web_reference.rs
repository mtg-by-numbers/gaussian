//! The reference web client's lobby routes over a real socket
//! (21-web-client.md, "Reference client routes"): the deck list in its
//! `DeckInfo` shape, the bot policy, the empty deck tally, a card's facts
//! by name, a pasted list checked, and a game started from a deck id, from
//! no deck, and from a pasted list, then played through its seat token.
//! Every refusal: a format, seat count, bot deck, bot policy, paired bot
//! or mulligan allowance this server does not offer, an unknown or
//! unplayable deck, a refused paste (with its report), substitution, a
//! foreign host or origin, a body not declared JSON, the table limit, and
//! feedback. Pasted lists are written from the engine's own decks (names in
//! memory only). Skips, saying so, when the card release is absent.

gx_alloc::install!();

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;

use gx_front::json::{self, Value};
use gx_web::book::Book;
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

/// A server with a lobby of `cap` tables and no card data set.
fn start(cap: usize) -> Option<(Arc<Shared<Book>>, SocketAddr, &'static Pool)> {
    let Some(r) = gx_server::real::commander().unwrap_or_else(|e| panic!("{e}")) else {
        println!("web_reference: SKIP: {}", gx_front::ogram::ABSENT);
        return None;
    };
    let pool = Pool::get().unwrap_or_else(|e| panic!("{e}"))?;
    let s = table::commander_session(r, table::Seeds::named(5), true, None).unwrap_or_else(|e| panic!("{e}"));
    let t = Table::new(s, cfg("premade")).unwrap_or_else(|e| panic!("{e}"));
    let mut n = 200u64;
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
            Ok(format!("{:032x}", u128::from(h) << 80))
        },
    );
    let lobby = Lobby::open(None, None, None);
    let shared = Shared::with_lobby(t, None, Limits::default(), None, Some((lobby, make, cap)));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
    let sh = Arc::clone(&shared);
    std::thread::spawn(move || serve::serve(listener, sh));
    Some((shared, addr, pool))
}

const JSON: &str = "Host: 127.0.0.1\r\nContent-Type: application/json";

fn http(addr: SocketAddr, head: &str, headers: &str, body: &str) -> (u16, Value) {
    let mut s = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
    let req = format!(
        "{head}\r\n{headers}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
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
    http(a, &format!("GET {p} HTTP/1.1"), "Host: 127.0.0.1", "")
}

fn post(a: SocketAddr, p: &str, b: &str) -> (u16, Value) {
    http(a, &format!("POST {p} HTTP/1.1"), JSON, b)
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::str).unwrap_or("")
}

fn code(v: &Value) -> &str {
    s(v, "code")
}

fn arr(v: &Value, k: &str) -> Vec<Value> {
    v.get(k)
        .and_then(Value::arr)
        .map(<[Value]>::to_vec)
        .unwrap_or_default()
}

/// A Commander list of deck `id` as pasted text, from the pool's names.
fn text_of(a: SocketAddr, pool: &Pool, id: &str) -> String {
    let (st, d) = get(a, "/api/decks");
    assert_eq!(st, 200);
    let ok = d.arr().unwrap_or_default().iter().any(|x| s(x, "id") == id);
    assert!(ok, "no deck {id}");
    let st = gx_web::decks::Store::open(pool, None, &|_| gx_web::decks::Standing::Legal);
    let deck = st.get(id).unwrap_or_else(|| panic!("no deck {id}"));
    let name = |o: &str| pool.card(o).map(|c| c.name.clone()).unwrap_or_default();
    let mut t = String::from("Commander\n");
    for c in &deck.list.commanders {
        t.push_str(&format!("1 {}\n", name(c)));
    }
    t.push_str("\nDeck\n");
    for (c, n) in &deck.list.main {
        t.push_str(&format!("{n} {}\n", name(c)));
    }
    t
}

fn game(text: &str) -> String {
    let mut w =
        String::from(r#"{"format":"commander","seats":4,"humans":1,"decks":[{"seat":0,"text":"#);
    gx_server::json::string(&mut w, text);
    w.push_str("}]}");
    w
}

#[test]
fn the_lobby_reads_in_the_reference_shapes() {
    let Some((_sh, a, pool)) = start(4) else {
        return;
    };
    let (st, decks) = get(a, "/api/decks");
    assert_eq!(st, 200);
    let decks = decks.arr().unwrap_or_default().to_vec();
    assert!(decks.len() >= 4, "{decks:?}");
    for d in &decks {
        let format = if s(d, "commander").is_empty() {
            "constructed"
        } else {
            "commander"
        };
        assert_eq!(s(d, "format"), format, "{d:?}");
        let playable = matches!(d.get("playable"), Some(Value::Bool(true)));
        assert_eq!(d.get("refused").is_none(), playable, "{d:?}");
    }
    let (st, c) = get(a, "/api/capabilities");
    assert_eq!((st, s(&c, "engine")), (200, "gaussian"));
    let offer = c.get("offer").cloned().unwrap_or(Value::Null);
    assert_eq!(arr(&offer, "seats").first().and_then(Value::int), Some(4));
    assert_eq!(
        arr(&offer, "formats").first().and_then(Value::str),
        Some("commander")
    );
    let (st, p) = get(a, "/api/bot-policies");
    assert_eq!((st, s(&p, "default")), (200, "fixed"));
    assert_eq!(arr(&p, "policies").len(), 1);
    let (st, t) = get(a, "/api/stats/decks");
    assert_eq!((st, arr(&t, "decks").len()), (200, 0));
    let name = pool
        .cards
        .first()
        .map(|c| c.name.clone())
        .unwrap_or_default();
    let q = name.replace(' ', "%20");
    let (st, c) = get(a, &format!("/api/cards/named?exact={q}"));
    assert_eq!((st, s(&c, "name")), (200, name.as_str()), "{c:?}");
    let (st, c) = get(a, "/api/cards/named?exact=No%20Such%20Card%20At%20All");
    assert_eq!((st, code(&c)), (404, "unknown_card"));
    let (st, f) = post(a, "/api/feedback", "{}");
    assert_eq!((st, code(&f)), (404, "not_found"));
}

#[test]
fn a_game_starts_from_a_deck_or_none_and_plays_by_its_token() {
    let Some((sh, a, _)) = start(4) else {
        return;
    };
    let body = r#"{"format":"commander","seats":4,"humans":1,"human_deck":"c2","bot_policy":"fixed","paired_bot":"off","mulligans":1}"#;
    let (st, g) = post(a, "/api/games", body);
    assert_eq!(st, 200, "{g:?}");
    let (t, tok) = (s(&g, "table").to_owned(), s(&g, "token").to_owned());
    assert_eq!(s(&g, "join"), format!("/t/{t}?seat=0&token={tok}"));
    assert!(g.get("seed").is_none(), "the seed is kept back: {g:?}");
    let (st, v) = get(
        a,
        &format!("/api/tables/{t}/matches/1/view?seat=0&token={tok}"),
    );
    assert_eq!(st, 200, "{v:?}");
    let (st, _) = get(
        a,
        &format!("/api/tables/{t}/matches/1/view?seat=0&token=nope"),
    );
    assert_eq!(st, 401);
    let (st, g2) = post(a, "/api/games", r#"{"format":"commander","seats":4}"#);
    assert_eq!(st, 200, "{g2:?}");
    assert_eq!(sh.lock().tables().count(), 3);
}

#[test]
fn what_the_server_does_not_offer_is_refused_by_name() {
    let Some((_sh, a, _)) = start(4) else {
        return;
    };
    let base = r#""format":"commander","seats":4"#;
    for (b, st, c) in [
        (
            r#"{"format":"constructed","seats":2}"#.to_owned(),
            400,
            "bad_request",
        ),
        (r#"{"format":"commander"}"#.to_owned(), 400, "bad_request"),
        (
            r#"{"format":"commander","seats":3}"#.to_owned(),
            400,
            "bad_request",
        ),
        (format!(r#"{{{base},"humans":2}}"#), 400, "bad_request"),
        (format!(r#"{{{base},"bot_deck":"c1"}}"#), 400, "bad_request"),
        (
            format!(r#"{{{base},"bot_policy":"other"}}"#),
            400,
            "bad_request",
        ),
        (
            format!(r#"{{{base},"paired_bot":"x"}}"#),
            400,
            "bad_request",
        ),
        (format!(r#"{{{base},"mulligans":6}}"#), 400, "bad_request"),
        (
            format!(r#"{{{base},"human_deck":"zz"}}"#),
            400,
            "unknown_deck",
        ),
        ("not json".to_owned(), 400, "bad_request"),
    ] {
        let (got, v) = post(a, "/api/games", &b);
        assert_eq!((got, code(&v)), (st, c), "{b}: {v:?}");
    }
    // A deck id the client made long is echoed cut to 80 characters.
    let long = "q".repeat(5000);
    let b = format!(r#"{{{base},"human_deck":"{long}"}}"#);
    let (st, v) = post(a, "/api/games", &b);
    assert_eq!((st, code(&v)), (400, "unknown_deck"));
    assert!(s(&v, "message").len() < 120, "{}", s(&v, "message").len());
    let (_, decks) = get(a, "/api/decks");
    let bad = decks
        .arr()
        .unwrap_or_default()
        .iter()
        .find(|d| d.get("refused").is_some())
        .cloned();
    if let Some(d) = bad {
        let b = format!(r#"{{{base},"human_deck":"{}"}}"#, s(&d, "id"));
        let (st, v) = post(a, "/api/games", &b);
        assert_eq!((st, code(&v)), (400, "unplayable"), "{v:?}");
    }
    let body = format!("{{{base}}}");
    for (headers, c) in [
        (
            "Host: example.com\r\nContent-Type: application/json",
            "bad_host",
        ),
        (
            "Host: 127.0.0.1\r\nOrigin: http://example.com\r\nContent-Type: application/json",
            "bad_origin",
        ),
        (
            "Host: 127.0.0.1\r\nContent-Type: text/plain",
            "bad_content_type",
        ),
    ] {
        for p in ["/api/games", "/api/decks/check"] {
            let (st, v) = http(a, &format!("POST {p} HTTP/1.1"), headers, &body);
            assert_eq!((st, code(&v)), (403, c), "{p} {headers}");
        }
    }
}

#[test]
fn a_pasted_list_is_checked_and_played_or_refused_with_its_report() {
    let Some((_sh, a, pool)) = start(4) else {
        return;
    };
    let text = text_of(a, pool, "c3");
    let check = |t: &str, extra: &str| {
        let mut q = String::new();
        gx_server::json::string(&mut q, t);
        post(
            a,
            "/api/decks/check",
            &format!(r#"{{"format":"commander","text":{q}{extra}}}"#),
        )
    };
    let (st, r) = check(&text, "");
    assert_eq!(st, 200, "{r:?}");
    assert!(
        matches!(r.get("playable"), Some(Value::Bool(true))),
        "{r:?}"
    );
    assert!(matches!(r.get("legal"), Some(Value::Bool(true))), "{r:?}");
    assert_eq!(r.get("cards").and_then(Value::int), Some(100));
    assert_eq!(arr(&r, "commanders").len(), 1);
    let odd = format!(
        "{text}1 No Such Card At All\n\nSideboard\n1 {}\n",
        "Another Missing Card"
    );
    let (st, r) = check(&odd, "");
    assert_eq!(st, 200);
    assert!(
        matches!(r.get("playable"), Some(Value::Bool(false))),
        "{r:?}"
    );
    let unknown = arr(&r, "unknown");
    assert_eq!(
        unknown.first().and_then(Value::str),
        Some("No Such Card At All")
    );
    assert!(
        arr(&r, "problems")
            .iter()
            .any(|p| p.str().is_some_and(|p| p.contains("sideboard")))
    );
    let (st, v) = check(&text, r#","substitute":true"#);
    assert_eq!((st, code(&v)), (400, "bad_request"));
    let (st, v) = check(&"1 x\n".repeat(300), "");
    assert_eq!((st, code(&v)), (400, "bad_request"));
    let (st, g) = post(a, "/api/games", &game(&text));
    assert_eq!(st, 200, "{g:?}");
    let (st, v) = post(a, "/api/games", &game(&odd));
    assert_eq!((st, code(&v)), (400, "deck_refused"), "{v:?}");
    assert!(
        v.get("deck").is_some_and(|d| !arr(d, "unknown").is_empty()),
        "{v:?}"
    );
}

#[test]
fn a_full_lobby_refuses_a_new_game() {
    let Some((_sh, a, _)) = start(1) else {
        return;
    };
    let b = r#"{"format":"commander","seats":4,"human_deck":"c1"}"#;
    assert_eq!(post(a, "/api/games", b).0, 200);
    let (st, v) = post(a, "/api/games", b);
    assert_eq!((st, code(&v)), (429, "table_limit"), "{v:?}");
}

#[test]
fn the_concede_option_ends_the_game_for_the_seat_token_only() {
    let Some((_sh, a, _)) = start(4) else {
        return;
    };
    let (st, g) = post(
        a,
        "/api/games",
        r#"{"format":"commander","seats":4,"human_deck":"c1"}"#,
    );
    assert_eq!(st, 200, "{g:?}");
    let (t, tok) = (s(&g, "table").to_owned(), s(&g, "token").to_owned());
    let (st, d) = get(
        a,
        &format!("/api/tables/{t}/matches/1/pending?seat=0&token={tok}"),
    );
    assert_eq!(st, 200, "{d:?}");
    let concede = arr(&d, "options")
        .into_iter()
        .find(|o| s(o, "kind") == "concede")
        .unwrap_or_else(|| panic!("no concede option: {d:?}"));
    let seq = d.get("seq").and_then(Value::int).unwrap_or(0);
    let idx = concede.get("index").and_then(Value::int).unwrap_or(-1);
    let body = format!(r#"{{"seq":{seq},"player":0,"choices":[{idx}]}}"#);
    let p = format!("POST /api/tables/{t}/matches/1/intent HTTP/1.1");
    let (st, _) = http(
        a,
        &p,
        "Host: 127.0.0.1\r\nAuthorization: Bearer nope",
        &body,
    );
    assert_eq!(st, 401);
    let auth = format!("Host: 127.0.0.1\r\nAuthorization: Bearer {tok}");
    let (st, v) = http(a, &p, &auth, &body);
    assert_eq!(st, 200, "{v:?}");
    let (_, m) = get(a, &format!("/api/tables/{t}/matches"));
    let m = m
        .arr()
        .and_then(<[Value]>::first)
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(s(&m, "state"), "finished", "{m:?}");
}
