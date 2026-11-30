//! The service's doors (audit 612 to 615, 526): a table whose streams are
//! only kept open does not hold a slot; a deck is deleted only with the
//! owner token its import answered with, and the store makes room by
//! evicting the deck least recently used to create a table; a stream's
//! session needs its table's token; a token is compared in constant time.
//! Skips, saying so, without the card release.

gx_alloc::install!();

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gx_front::json::{self, Value};
use gx_web::book::Book;
use gx_web::carddb::CardDb;
use gx_web::decks::SAVED_MAX;
use gx_web::http::Limits;
use gx_web::lobby::Lobby;
use gx_web::pool::Pool;
use gx_web::serve::{self, Shared};
use gx_web::table::{self, Config, Table};

type Sh = Arc<Shared<Book>>;

fn dir(name: &str) -> PathBuf {
    let base = option_env!("CARGO_TARGET_TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let d = base.join(format!("gx-web-doors-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap_or_else(|e| panic!("{e}"));
    d
}

/// A lobby server of `cap` tables over card data `db`.
fn start(cap: usize, db: Option<CardDb>, data: Option<PathBuf>) -> Option<(Sh, SocketAddr)> {
    let Some(r) = gx_server::real::commander().unwrap_or_else(|e| panic!("{e}")) else {
        println!("web_doors: SKIP: {}", gx_front::ogram::ABSENT);
        return None;
    };
    let pool = Pool::get().unwrap_or_else(|e| panic!("{e}"))?;
    let cfg = |token: &str| Config {
        id: "g1".into(),
        human: 0,
        token: token.into(),
        policy: "fixed".into(),
        seed: 5,
        bot_seed: 6,
        autopay: true,
    };
    let s = table::commander_session(r, 5, true, None).unwrap_or_else(|e| panic!("{e}"));
    let t = Table::new(s, cfg("premade")).unwrap_or_else(|e| panic!("{e}"));
    let (mut n, mut h) = (100u64, 0u64);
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

const OWN: &str = "Host: 127.0.0.1:7342\r\nContent-Type: application/json";

fn http(addr: SocketAddr, head: &str, body: &str) -> (u16, Value) {
    let mut s = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
    let req = format!(
        "{head}\r\n{OWN}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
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

fn new_table(a: SocketAddr) -> (String, String) {
    let (st, t) = post(a, "/api/tables", r#"{"deck":"c1","bots":3}"#);
    assert_eq!(st, 200, "{t:?}");
    (s(&t, "id").to_owned(), s(&t, "token").to_owned())
}

fn view(a: SocketAddr, t: &(String, String)) -> u16 {
    get(
        a,
        &format!("/api/tables/{}/matches/1/view?seat=0&token={}", t.0, t.1),
    )
    .0
}

/// One answer through the table's token: its pending decision's first choice.
fn answer(a: SocketAddr, t: &(String, String)) {
    let (id, tok) = (&t.0, &t.1);
    let (_, v) = get(
        a,
        &format!("/api/tables/{id}/matches/1/view?seat=0&token={tok}"),
    );
    let seq = v
        .get("decision")
        .and_then(|d| d.get("seq"))
        .and_then(Value::int)
        .unwrap_or(0);
    let head =
        format!("POST /api/tables/{id}/matches/1/intent HTTP/1.1\r\nAuthorization: Bearer {tok}");
    let (st, r) = http(
        a,
        &head,
        &format!(r#"{{"seq":{seq},"player":0,"choices":[0]}}"#),
    );
    assert_eq!(st, 200, "{r:?}");
}

/// An open stream for `token`: the socket and its session id.
fn open_stream(a: SocketAddr, token: &str) -> (TcpStream, String) {
    let mut c = TcpStream::connect(a).unwrap_or_else(|e| panic!("{e}"));
    let _ = c.set_read_timeout(Some(Duration::from_secs(10)));
    let req = format!("GET /api/stream?token={token} HTTP/1.1\r\nHost: t\r\n\r\n");
    c.write_all(req.as_bytes())
        .unwrap_or_else(|e| panic!("{e}"));
    let seen = read_until(&mut c, "event: hello", "\n\n");
    let sid = seen
        .split("\"session\":\"")
        .nth(1)
        .and_then(|x| x.split('"').next())
        .unwrap_or_else(|| panic!("{seen}"));
    (c, sid.to_owned())
}

/// Reads until `want` and then `end` have been seen; everything read.
fn read_until(c: &mut TcpStream, want: &str, end: &str) -> String {
    let mut out = String::new();
    let mut buf = [0u8; 4096];
    loop {
        if let Some(i) = out.find(want)
            && out.get(i..).is_some_and(|t| t.contains(end))
        {
            return out;
        }
        let n = c.read(&mut buf).unwrap_or_else(|e| panic!("{e}: {out}"));
        assert!(n > 0, "closed before {want}: {out}");
        out.push_str(&String::from_utf8_lossy(buf.get(..n).unwrap_or_default()));
    }
}

fn subscribe(a: SocketAddr, sid: &str, table: &str) -> (u16, Value) {
    let body = format!(r#"{{"session":"{sid}","table":"{table}","mode":"focus"}}"#);
    post(a, "/api/subscribe", &body)
}

/// 612: streams kept open without an answer do not hold the slots. The
/// limit's tables each hold a stream, subscribed once and pinged again;
/// past `IDLE_REQUESTS` other requests the next create is served, the
/// stalest table's stream ends with the inactivity frame, and a table
/// whose person answered meanwhile stays.
#[test]
fn open_streams_do_not_hold_a_table_slot() {
    let Some((sh, a)) = start(2, None, None) else {
        return;
    };
    let (t1, t2) = (new_table(a), new_table(a));
    let (mut s1, sid1) = open_stream(a, &t1.1);
    let (mut s2, sid2) = open_stream(a, &t2.1);
    assert_eq!(subscribe(a, &sid1, &t1.0).0, 200);
    assert_eq!(subscribe(a, &sid2, &t2.0).0, 200);
    let (st, v) = post(a, "/api/tables", r#"{"deck":"c1","bots":3}"#);
    assert_eq!((st, s(&v, "code")), (429, "table_limit"), "both are fresh");
    // Re-subscribing and idling are not use: only the answer below is.
    for _ in 0..serve::IDLE_REQUESTS / 2 {
        assert_eq!(subscribe(a, &sid2, &t2.0).0, 200);
    }
    answer(a, &t1);
    for _ in 0..serve::IDLE_REQUESTS / 2 {
        let _ = get(a, "/api/lobby");
    }
    let t3 = new_table(a);
    assert_eq!(sh.lock().started(), 2, "the limit still holds");
    let last = read_until(&mut s2, "event: match_end", "\n\n");
    assert!(last.contains("\"reason\":\"inactivity\""), "{last}");
    let mut rest = Vec::new();
    assert_eq!(s2.read_to_end(&mut rest).unwrap_or(0), 0, "then it ends");
    assert_eq!(view(a, &t2), 404, "the table that was only watched is gone");
    assert_eq!(view(a, &t1), 200, "the table that was answered stays");
    assert_eq!(view(a, &t3), 200);
    // The answered table's stream is still open: no frame came for it.
    let _ = s1.set_read_timeout(Some(Duration::from_millis(100)));
    let mut b = [0u8; 64];
    let r = s1.read(&mut b);
    assert!(
        matches!(&r, Err(e) if e.kind() != std::io::ErrorKind::ConnectionReset)
            || r.is_ok_and(|n| n > 0),
        "its stream stays open"
    );
}

/// 614: a stream's session is 128 random bits and is the credential: a
/// guessed id, or the right id for another table, is 404 `no_session`; the
/// real one needs no token.
#[test]
fn a_guessed_session_id_is_refused() {
    let Some((_, a)) = start(3, None, None) else {
        return;
    };
    let (ta, tb) = (new_table(a), new_table(a));
    let (_sa, sid) = open_stream(a, &ta.1);
    assert_eq!(sid.len(), 32, "{sid}");
    assert!(sid.bytes().all(|c| c.is_ascii_hexdigit()), "{sid}");
    let call = |path: &str, sid: &str, t: &str| {
        let body = format!(r#"{{"session":"{sid}","table":"{t}","mode":"focus"}}"#);
        post(a, path, &body)
    };
    let (st, first) = call("/api/unsubscribe", "s1", &ta.0);
    assert_eq!((st, s(&first, "code")), (404, "no_session"), "a counter id");
    for (id, t) in [
        ("0".repeat(32), &ta.0),
        (sid.chars().rev().collect::<String>(), &ta.0),
        (sid.clone(), &tb.0),
    ] {
        let (st, v) = call("/api/unsubscribe", &id, t);
        assert_eq!((st, s(&v, "code")), (404, "no_session"), "{id} {t}");
        assert_eq!(s(&v, "message"), s(&first, "message"), "no part is named");
    }
    assert_eq!(
        call("/api/subscribe", &sid, &ta.0).0,
        200,
        "no token needed"
    );
    assert_eq!(call("/api/subscribe", &sid, "*").0, 200, "the overview");
    assert_eq!(call("/api/unsubscribe", &sid, &ta.0).0, 200);
}

/// Card data for an import: a fixture holding deck `c3`'s cards.
fn fixture(a: SocketAddr, root: &std::path::Path) -> String {
    let (_, d) = get(a, "/api/decks/c3");
    let cards = d.get("cards").and_then(Value::arr).unwrap_or_default();
    let mut rows = String::from(
        "#carddb cards v1\noracle_id\tname\tlayout\tmana_cost\tmana_value\ttype_line\tcolors\tcolor_identity\tkeywords\toracle_sha\tfirst_released\tfirst_set\tpaper\n",
    );
    let mut legal = String::from("#carddb legality v1\noracle_id\tformat\tstatus\n");
    let (mut cmd, mut list) = (String::new(), Vec::new());
    for c in cards {
        let (id, name) = (s(c, "oracle_id"), s(c, "name"));
        rows.push_str(&format!(
            "{id}\t{name}\tnormal\t-\t0\tCard\t-\t-\t-\t-\t-\t-\ttrue\n"
        ));
        legal.push_str(&format!("{id}\tcommander\tlegal\n"));
        if matches!(c.get("commander"), Some(Value::Bool(true))) {
            name.clone_into(&mut cmd);
        } else {
            let n = c.get("count").and_then(Value::int).unwrap_or(1);
            list.push(format!("{n} {name}"));
        }
    }
    let cd = root.join("public/cards");
    std::fs::create_dir_all(&cd).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(cd.join("00.tsv"), rows).unwrap_or_else(|e| panic!("{e}"));
    // The bot decks need the rest of the pool listed legal too.
    if let Ok(Some(pool)) = gx_web::pool::Pool::get() {
        for l in &pool.cards {
            if !legal.contains(&l.oracle_id) {
                legal.push_str(&format!("{}\tcommander\tlegal\n", l.oracle_id));
            }
        }
    }
    let ld = root.join("public/legality");
    std::fs::create_dir_all(&ld).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(ld.join("00.tsv"), legal).unwrap_or_else(|e| panic!("{e}"));
    let esc = |x: &str| {
        let mut o = String::new();
        gx_server::json::string(&mut o, x);
        o
    };
    format!(
        r#"{{"name":"mine","commander":{},"list":{}}}"#,
        esc(&cmd),
        esc(&list.join("\n"))
    )
}

/// A server with imports possible: its address and the import body.
fn with_decks(name: &str, data: Option<PathBuf>) -> Option<(SocketAddr, String, PathBuf)> {
    let (_, a0) = start(2, None, None)?;
    let root = dir(name);
    let body = fixture(a0, &root);
    let (_, a) = start(2, CardDb::open(&root), data)?;
    Some((a, body, root))
}

fn import(a: SocketAddr, body: &str) -> (String, String) {
    let (st, v) = post(a, "/api/decks", body);
    assert_eq!(st, 200, "{v:?}");
    assert!(matches!(v.get("saved"), Some(Value::Bool(true))), "{v:?}");
    (s(&v, "id").to_owned(), s(&v, "owner").to_owned())
}

fn delete(a: SocketAddr, id: &str, token: Option<&str>) -> (u16, Value) {
    let q = token.map(|t| format!("?token={t}")).unwrap_or_default();
    http(a, &format!("DELETE /api/decks/{id}{q} HTTP/1.1"), "")
}

/// 613: delete takes the owner token the import answered with.
#[test]
fn a_deck_is_deleted_only_with_its_owners_token() {
    let Some((a, body, _)) = with_decks("owners", None) else {
        return;
    };
    let (d1, o1) = import(a, &body);
    let (d2, o2) = import(a, &body);
    assert_eq!(o1.len(), 32);
    assert_ne!(o1, o2);
    for tok in [None, Some("nope"), Some(o2.as_str())] {
        let (st, v) = delete(a, &d1, tok);
        assert_eq!((st, s(&v, "code")), (401, "unauthorized"), "{tok:?}");
    }
    assert_eq!(get(a, &format!("/api/decks/{d1}")).0, 200, "still there");
    assert_eq!(delete(a, &d1, Some(&o1)).0, 200);
    assert_eq!(get(a, &format!("/api/decks/{d1}")).0, 404);
    let head = format!("DELETE /api/decks/{d2} HTTP/1.1\r\nAuthorization: Bearer {o2}");
    assert_eq!(http(a, &head, "").0, 200, "the bearer path too");
    assert_eq!(delete(a, "c1", Some(&o1)).0, 403, "a built-in deck stays");
}

/// 613: at the limit an import evicts the deck least recently used to
/// create a table, and keeps one just used.
#[test]
fn an_import_at_the_limit_evicts_the_least_recently_used_deck() {
    let Some((a, body, _)) = with_decks("lru", None) else {
        return;
    };
    let ids: Vec<String> = (0..SAVED_MAX).map(|_| import(a, &body).0).collect();
    let (st, t) = post(
        a,
        "/api/tables",
        &format!(r#"{{"deck":"{}","bots":3}}"#, ids[0]),
    );
    assert_eq!(st, 200, "{t:?}");
    let (newest, _) = import(a, &body);
    assert_eq!(
        get(a, &format!("/api/decks/{}", ids[1])).0,
        404,
        "the oldest unused"
    );
    assert_eq!(
        get(a, &format!("/api/decks/{}", ids[0])).0,
        200,
        "just used"
    );
    assert_eq!(get(a, &format!("/api/decks/{newest}")).0, 200);
    let saved = get(a, "/api/decks").1.arr().map_or(0, |d| {
        d.iter().filter(|x| s(x, "source") == "saved").count()
    });
    assert_eq!(saved, SAVED_MAX);
}

/// 613: owners are saved with the deck; a file from before owners has none
/// and nobody deletes it.
#[test]
fn owners_survive_a_reload_and_an_old_file_has_none() {
    let data = dir("owners-data");
    let Some((a, body, root)) = with_decks("reload", Some(data.clone())) else {
        return;
    };
    let (id, owner) = import(a, &body);
    let file = data.join(format!("decks/{id}.deck"));
    let text = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{e}"));
    assert!(text.contains(&format!("owner\t{owner}\n")), "{text}");
    let old: String = text
        .lines()
        .filter(|l| !l.starts_with("owner"))
        .map(|l| format!("{l}\n"))
        .collect();
    std::fs::write(data.join("decks/legacy.deck"), old).unwrap_or_else(|e| panic!("{e}"));
    let Some((_, b)) = start(2, CardDb::open(&root), Some(data)) else {
        return;
    };
    assert_eq!(delete(b, "legacy", Some(&owner)).0, 401, "no owner: nobody");
    assert_eq!(delete(b, &id, None).0, 401);
    assert_eq!(delete(b, &id, Some(&owner)).0, 200, "the reloaded owner");
}
