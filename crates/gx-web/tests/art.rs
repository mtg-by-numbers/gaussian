//! The art routes over a real socket (21-web-client.md, "Web client"): the
//! name lookup the client asks, the image it names, and every refusal. The
//! art directory is the test's own, with an index naming invented cards.
//! Skips, saying so, when the card release is absent.

gx_alloc::install!();

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;

use gx_front::json::{self, Value};
use gx_web::book::Book;
use gx_web::http::Limits;
use gx_web::lobby::Lobby;
use gx_web::pool::Pool;
use gx_web::serve::{self, Shared};
use gx_web::table::{self, Config, Table};

const STEM_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const STEM_B: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const STEM_C: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const BYTES: &[u8] = b"\xff\xd8\xff\xe0 not really a picture";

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
    let d = base.join(format!("gx-web-art-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap_or_else(|e| panic!("{e}"));
    d
}

/// A server whose art directory is `art`.
fn start(art: Option<PathBuf>) -> Option<SocketAddr> {
    let Some(r) = gx_server::real::commander().unwrap_or_else(|e| panic!("{e}")) else {
        println!("art: SKIP: {}", gx_front::ogram::ABSENT);
        return None;
    };
    let pool = Pool::get().unwrap_or_else(|e| panic!("{e}"))?;
    let s = table::commander_session(r, table::Seeds::named(5), true, None).unwrap_or_else(|e| panic!("{e}"));
    let t = Table::new(s, cfg("premade")).unwrap_or_else(|e| panic!("{e}"));
    let make = table::lobby_creator(pool, cfg("unused"), || Ok(1), || Ok("0".repeat(32)));
    let lobby = Lobby::open(None, None, art);
    let shared: std::sync::Arc<Shared<Book>> =
        Shared::with_lobby(t, None, Limits::default(), None, Some((lobby, make, 1)));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
    std::thread::spawn(move || serve::serve(listener, shared));
    Some(addr)
}

/// A GET: the status, the head and the body bytes.
fn get(a: SocketAddr, path: &str) -> (u16, String, Vec<u8>) {
    let mut s = TcpStream::connect(a).unwrap_or_else(|e| panic!("{e}"));
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:7342\r\nConnection: close\r\n\r\n");
    s.write_all(req.as_bytes())
        .unwrap_or_else(|e| panic!("{e}"));
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    let at = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(0);
    let head = String::from_utf8_lossy(&out[..at]).into_owned();
    let status = head.get(9..12).and_then(|x| x.parse().ok()).unwrap_or(0);
    (status, head, out[(at + 4).min(out.len())..].to_vec())
}

fn art_dir(name: &str) -> PathBuf {
    let d = dir(name);
    let w = |f: &str, b: &[u8]| std::fs::write(d.join(f), b).unwrap_or_else(|e| panic!("{e}"));
    w(
        "index.tsv",
        format!(
            "Quillfeather Sage\t{STEM_A}\nDrifa's Lantern\t{STEM_B}\nQuillfeather Sage\t{STEM_C}\nNo Stem Here\tnot-hex\n"
        )
        .as_bytes(),
    );
    w(&format!("{STEM_A}.jpg"), BYTES);
    w(&format!("{STEM_C}.jpg"), b"the later duplicate");
    d
}

fn name_of(body: &[u8]) -> (String, String) {
    let v = json::parse(body).unwrap_or(Value::Null);
    let n = v.get("name").and_then(Value::str).unwrap_or("").to_owned();
    let u = v
        .get("image_uris")
        .and_then(|i| i.get("normal"))
        .and_then(Value::str)
        .unwrap_or("")
        .to_owned();
    (n, u)
}

#[test]
fn a_named_card_answers_with_its_blob_and_the_blob_serves_the_bytes() {
    let Some(a) = start(Some(art_dir("named"))) else {
        return;
    };
    let (st, head, body) = get(a, "/art/named?exact=Quillfeather%20Sage");
    assert_eq!(st, 200);
    assert!(head.contains("application/json"), "{head}");
    let (n, u) = name_of(&body);
    assert_eq!(n, "Quillfeather Sage");
    assert_eq!(u, format!("/art/blob/{STEM_A}.jpg"), "the first line wins");
    let (st, head, body) = get(a, &u);
    assert_eq!(st, 200);
    assert!(head.contains("image/jpeg"), "{head}");
    assert!(head.contains("max-age=31536000"), "{head}");
    assert_eq!(body, BYTES);
}

#[test]
fn a_name_without_an_image_or_an_index_line_is_404() {
    let Some(a) = start(Some(art_dir("miss"))) else {
        return;
    };
    assert_eq!(get(a, "/art/named?exact=Drifa%27s%20Lantern").0, 404);
    assert_eq!(get(a, "/art/named?exact=Unlisted%20Card").0, 404);
    assert_eq!(get(a, "/art/named?exact=No%20Stem%20Here").0, 404);
    assert_eq!(get(a, "/art/named").0, 404);
}

#[test]
fn a_name_with_a_space_and_an_apostrophe_round_trips() {
    let d = art_dir("quote");
    std::fs::write(d.join(format!("{STEM_B}.jpg")), BYTES).unwrap_or_else(|e| panic!("{e}"));
    let Some(a) = start(Some(d)) else {
        return;
    };
    for q in [
        "Drifa%27s%20Lantern",
        "Drifa's+Lantern",
        "Drifa%27s+Lantern",
    ] {
        let (st, _, body) = get(a, &format!("/art/named?exact={q}"));
        assert_eq!(st, 200, "{q}");
        let (n, u) = name_of(&body);
        assert_eq!(n, "Drifa's Lantern");
        assert_eq!(u, format!("/art/blob/{STEM_B}.jpg"));
    }
}

#[test]
fn a_blob_request_must_be_a_lowercase_hex_stem() {
    let Some(a) = start(Some(art_dir("blob"))) else {
        return;
    };
    let upper = STEM_A.to_uppercase();
    let short = &STEM_A[..63];
    let outside = format!("/art/blob/../{STEM_A}.jpg");
    let encoded = format!("/art/blob/..%2f{STEM_A}.jpg");
    for p in [
        format!("/art/blob/{upper}.jpg"),
        format!("/art/blob/{short}.jpg"),
        format!("/art/blob/{STEM_A}.png"),
        format!("/art/blob/{STEM_B}.jpg"),
        "/art/blob/index.tsv".to_owned(),
        outside,
        encoded,
    ] {
        assert_eq!(get(a, &p).0, 404, "{p}");
    }
}

#[test]
fn without_art_every_route_is_404() {
    let Some(a) = start(None) else {
        return;
    };
    assert_eq!(get(a, "/art/named?exact=Quillfeather%20Sage").0, 404);
    assert_eq!(get(a, &format!("/art/blob/{STEM_A}.jpg")).0, 404);
}

#[test]
fn tokens_are_404_and_set_and_number_still_serves() {
    let d = art_dir("token");
    std::fs::create_dir_all(d.join("xyz")).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(d.join("xyz/7.jpg"), BYTES).unwrap_or_else(|e| panic!("{e}"));
    let Some(a) = start(Some(d)) else {
        return;
    };
    let t = "/art/token?exact=Pebble%20Sprite&types=Token&pt=1%2F1&ppt=1%2F1";
    assert_eq!(get(a, t).0, 404);
    let (st, head, body) = get(a, "/art/xyz/7");
    assert_eq!(st, 200);
    assert!(head.contains("image/jpeg"), "{head}");
    assert_eq!(body, BYTES);
    assert_eq!(get(a, "/art/xyz/8").0, 404);
}
