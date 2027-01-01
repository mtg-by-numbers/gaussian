//! The lobby's deck check reads each card's Commander status from the card
//! release (the status the bench's own linking reads), and refuses a card
//! the card data lists as banned or not legal with its own reason; a legal
//! list is kept, a card with no row is not refused (the release's legality
//! decides), and a saved deck whose card later reads as not legal is reported.
//! Card data for the import is a small fixture in the test's own directory
//! (names in memory only). Skips, saying so, when the card release is absent.

gx_alloc::install!();

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gx_front::json::{self, Value};
use gx_prog::format::{LegalityField, Status};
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
    let d = base.join(format!("gx-web-legal-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap_or_else(|e| panic!("{e}"));
    d
}

/// A server with a lobby over card data `db`.
fn start(db: Option<CardDb>, data: Option<PathBuf>) -> Option<(Arc<Shared<Book>>, SocketAddr)> {
    let Some(r) = gx_server::real::commander().unwrap_or_else(|e| panic!("{e}")) else {
        println!("web_legal: SKIP: {}", gx_front::ogram::ABSENT);
        return None;
    };
    let pool = Pool::get().unwrap_or_else(|e| panic!("{e}"))?;
    let s = table::commander_session(r, table::Seeds::named(5), true, None).unwrap_or_else(|e| panic!("{e}"));
    let t = Table::new(s, cfg("premade")).unwrap_or_else(|e| panic!("{e}"));
    let mut n = 100u64;
    let make = table::lobby_creator(
        pool,
        cfg("unused"),
        move || {
            n += 1;
            Ok(n)
        },
        || Ok(format!("{:032x}", 1u128 << 88)),
    );
    let lobby = Lobby::open(db, data, None);
    let shared = Shared::with_lobby(t, None, Limits::default(), None, Some((lobby, make, 2)));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
    let sh = Arc::clone(&shared);
    std::thread::spawn(move || serve::serve(listener, sh));
    Some((shared, addr))
}

fn http(addr: SocketAddr, head: &str, body: &str) -> (u16, Value) {
    let mut s = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
    let req = format!(
        "{head}\r\nHost: 127.0.0.1:7342\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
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

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::str).unwrap_or("")
}

fn flag(v: &Value, k: &str) -> Option<bool> {
    match v.get(k) {
        Some(Value::Bool(x)) => Some(*x),
        _ => None,
    }
}

fn esc(x: &str) -> String {
    let mut o = String::new();
    gx_server::json::string(&mut o, x);
    o
}

/// One card of the fixture: Oracle id and name.
type Card = (String, String);

/// A deck as card data: its cards, commander name, and main lines.
type Fixture = (Vec<Card>, String, Vec<(i64, String)>);

fn write_cards(root: &Path, cards: &[Card]) {
    let mut rows = String::from(
        "#carddb cards v1\noracle_id\tname\tlayout\tmana_cost\tmana_value\ttype_line\tcolors\tcolor_identity\tkeywords\toracle_sha\tfirst_released\tfirst_set\tpaper\n",
    );
    for (id, name) in cards {
        rows.push_str(&format!(
            "{id}\t{name}\tnormal\t-\t0\tCard\t-\t-\t-\t-\t-\t-\ttrue\n"
        ));
    }
    let cd = root.join("public/cards");
    std::fs::create_dir_all(&cd).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(cd.join("00.tsv"), rows).unwrap_or_else(|e| panic!("{e}"));
}

/// The Commander statuses the card data lists: `legal` for all of `ids`,
/// `banned` for `ban`, `not legal` for `bad`, and no row for `none`.
fn write_legality(root: &Path, ids: &[String], ban: &str, bad: &str, none: &str) {
    let mut rows = String::from("#carddb legality v1\noracle_id\tformat\tstatus\n");
    for id in ids.iter().filter(|i| *i != none) {
        let st = match id {
            i if i == ban => "banned",
            i if i == bad => "not legal",
            _ => "legal",
        };
        rows.push_str(&format!("{id}\tcommander\t{st}\n"));
    }
    let ld = root.join("public/legality");
    std::fs::create_dir_all(&ld).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(ld.join("00.tsv"), rows).unwrap_or_else(|e| panic!("{e}"));
}

fn body(cmd: &str, lines: &[String]) -> String {
    format!(
        r#"{{"name":"mine","commander":{},"list":{}}}"#,
        esc(cmd),
        esc(&lines.join("\n"))
    )
}

/// The release's Commander word: pool cards carry their Commander status from
/// the release (both legal and Commander-banned tracked-format cards), and a
/// card it does not list is not legal (the bench's mapping).
#[test]
fn the_pool_reads_the_releases_commander_status() {
    let Ok(Some(pool)) = Pool::get() else {
        println!("web_legal: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    assert!(
        pool.cards
            .iter()
            .any(|c| pool.legality(&c.oracle_id).get(LegalityField::Commander) == Status::Legal),
        "pool has a Commander-legal card"
    );
    assert!(
        pool.cards
            .iter()
            .any(|c| pool.legality(&c.oracle_id).get(LegalityField::Commander) == Status::Banned),
        "pool has a Commander-banned tracked-format card"
    );
    assert_eq!(
        pool.legality("no-such-oracle-id")
            .get(LegalityField::Commander),
        Status::NotLegal
    );
}

/// The premade deck `c3` as card data: cards, commander name, main lines.
fn fixture() -> Option<Fixture> {
    let (_, a0) = start(None, None)?;
    let (_, d) = http(a0, "GET /api/decks/c3 HTTP/1.1", "");
    let mut cards: Vec<Card> = Vec::new();
    let mut cmd = String::new();
    let mut main: Vec<(i64, String)> = Vec::new();
    for c in d.get("cards").and_then(Value::arr).unwrap_or_default() {
        let (id, name) = (s(c, "oracle_id").to_owned(), s(c, "name").to_owned());
        if flag(c, "commander") == Some(true) {
            cmd.clone_from(&name);
        } else {
            main.push((
                c.get("count").and_then(Value::int).unwrap_or(1),
                name.clone(),
            ));
        }
        cards.push((id, name));
    }
    Some((cards, cmd, main))
}

/// The oracle id and name of the first single-copy main line.
fn single(cards: &[Card], main: &[(i64, String)]) -> (String, String) {
    let one = main
        .iter()
        .position(|(n, _)| *n == 1)
        .unwrap_or_else(|| panic!("the deck has a single-copy line"));
    let target = main.get(one).map(|(_, n)| n.clone()).unwrap_or_default();
    let id = cards
        .iter()
        .find(|(_, n)| *n == target)
        .map(|(i, _)| i.clone())
        .unwrap_or_default();
    (id, target)
}

fn lines(main: &[(i64, String)]) -> Vec<String> {
    main.iter().map(|(n, x)| format!("{n} {x}")).collect()
}

#[test]
fn a_banned_card_is_refused_and_a_legal_list_kept() {
    let Some((cards, cmd, main)) = fixture() else {
        return;
    };
    // A card the card data lists as banned.
    let root = dir("banned");
    write_cards(&root, &cards);
    let ids: Vec<String> = cards.iter().map(|(i, _)| i.clone()).collect();
    let (ban, target) = single(&cards, &main);
    write_legality(&root, &ids, &ban, "", "");
    let Some((_, a)) = start(CardDb::open(&root), Some(dir("data-b"))) else {
        return;
    };
    let same = lines(&main);
    let (st, v) = http(a, "POST /api/decks HTTP/1.1", &body(&cmd, &same));
    assert_eq!(st, 200, "{v:?}");
    assert_eq!(flag(&v, "saved"), Some(false), "{v:?}");
    let want = format!("{target} is banned in Commander");
    assert!(s(&v, "problem").contains(&want), "{v:?}");

    // The same list with nothing banned is kept.
    write_legality(&root, &ids, "", "", "");
    let Some((_, a)) = start(CardDb::open(&root), Some(dir("data-c"))) else {
        return;
    };
    let (st, v) = http(a, "POST /api/decks HTTP/1.1", &body(&cmd, &same));
    assert_eq!(st, 200, "{v:?}");
    assert_eq!(flag(&v, "playable"), Some(true), "{v:?}");
    assert_eq!(flag(&v, "saved"), Some(true), "{v:?}");
}

#[test]
fn a_not_legal_card_is_refused_and_a_saved_deck_is_reported() {
    let Some((cards, cmd, main)) = fixture() else {
        return;
    };
    let ids: Vec<String> = cards.iter().map(|(i, _)| i.clone()).collect();
    let (gone, target) = single(&cards, &main);
    let same = lines(&main);
    let root = dir("notlegal");
    write_cards(&root, &cards);
    let want = format!("{target} is not legal in Commander");

    // The card data lists one card as not legal: refused, nothing saved.
    write_legality(&root, &ids, "", &gone, "");
    let data = dir("data-n");
    let Some((_, a)) = start(CardDb::open(&root), Some(data.clone())) else {
        return;
    };
    let (st, v) = http(a, "POST /api/decks HTTP/1.1", &body(&cmd, &same));
    assert_eq!(st, 200, "{v:?}");
    assert_eq!(flag(&v, "saved"), Some(false), "{v:?}");
    assert!(s(&v, "problem").contains(&want), "{v:?}");
    let kept = std::fs::read_dir(data.join("decks")).map_or(0, Iterator::count);
    assert_eq!(kept, 0, "nothing saved");

    // A clean list is kept; reopened over card data that now lists one of its
    // cards as not legal, the saved deck is reported, not dropped.
    write_legality(&root, &ids, "", "", "");
    let data = dir("data-s");
    let Some((_, a)) = start(CardDb::open(&root), Some(data.clone())) else {
        return;
    };
    let (_, v) = http(a, "POST /api/decks HTTP/1.1", &body(&cmd, &same));
    assert_eq!(flag(&v, "saved"), Some(true), "{v:?}");
    let id = s(&v, "id").to_owned();
    assert!(!id.is_empty(), "{v:?}");
    write_legality(&root, &ids, "", &gone, "");
    let Some((_, a)) = start(CardDb::open(&root), Some(data)) else {
        return;
    };
    let (st, v) = http(a, &format!("GET /api/decks/{id} HTTP/1.1"), "");
    assert_eq!(st, 200, "{v:?}");
    let deck = v.get("deck").unwrap_or(&Value::Null);
    assert_eq!(flag(deck, "playable"), Some(false), "{v:?}");
    assert!(s(deck, "problem").contains(&want), "{v:?}");
}

#[test]
fn a_card_with_no_commander_row_is_not_refused() {
    let Some((cards, cmd, main)) = fixture() else {
        return;
    };
    let ids: Vec<String> = cards.iter().map(|(i, _)| i.clone()).collect();
    let (none, _) = single(&cards, &main);
    let root = dir("norow");
    write_cards(&root, &cards);
    write_legality(&root, &ids, "", "", &none);
    let Some((_, a)) = start(CardDb::open(&root), Some(dir("data-u"))) else {
        return;
    };
    let (st, v) = http(a, "POST /api/decks HTTP/1.1", &body(&cmd, &lines(&main)));
    assert_eq!(st, 200, "{v:?}");
    assert_eq!(flag(&v, "playable"), Some(true), "{v:?}");
    assert_eq!(flag(&v, "saved"), Some(true), "{v:?}");
    // The card's panel shows the word as it is.
    let (_, d) = http(a, "GET /api/decks/c3 HTTP/1.1", "");
    let row = d.get("cards").and_then(Value::arr).unwrap_or_default();
    let c = row.iter().find(|c| s(c, "oracle_id") == none);
    assert_eq!(c.map(|c| s(c, "commander_legality")), Some("unknown"));
}

/// With the real card data, every built-in Commander deck is playable.
#[test]
#[ignore = "needs the card data (GX_CARDDB or ~/.local/share/carddb); run with --ignored"]
fn every_built_in_commander_deck_is_playable_over_the_real_card_data() {
    let home = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share/carddb"));
    let db = CardDb::from_env()
        .or_else(|| home.and_then(|h| CardDb::open(&h)))
        .unwrap_or_else(|| panic!("no card data: set GX_CARDDB"));
    let Some((_, a)) = start(Some(db), None) else {
        return;
    };
    for id in ["c1", "c2", "c3", "c4"] {
        let (st, v) = http(a, &format!("GET /api/decks/{id} HTTP/1.1"), "");
        assert_eq!(st, 200, "{id}: {v:?}");
        let deck = v.get("deck").unwrap_or(&Value::Null);
        assert_eq!(flag(deck, "playable"), Some(true), "{id}: {v:?}");
        assert_eq!(s(deck, "problem"), "", "{id}: {v:?}");
    }
}
