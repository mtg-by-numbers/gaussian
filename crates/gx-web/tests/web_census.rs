//! The decision-kind census (#2918, HUM-2): a whole four-seat game on the
//! real-card decks played over HTTP the way the reference web client plays
//! it, the human seat answered by a script that takes a legal option at
//! every prompt, with every decision the client was shown tallied by what the
//! client can see of it: the reference `kind`, the prompt's ask (its text
//! without the turn and the chosen-so-far suffix) and the kind of its first
//! option. The table is printed; the checks are that no decision is
//! unanswerable (an empty option list where the answer needs one, or an
//! intent the adapter refuses) and that the game ends.
//!
//! Design: [21-web-client.md](../../../docs/hld/21-web-client.md) and
//! [27-decision-api.md](../../../docs/hld/27-decision-api.md). Skips, saying
//! so, when the card release is absent.

gx_alloc::install!();

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;

use gx_front::json::{self, Value};
use gx_server::session::Session;
use gx_web::http::Limits;
use gx_web::serve::{self, Shared};
use gx_web::table::{Config, Table};

const TOKEN: &str = "test-token-0";

type Sh = Arc<Shared<&'static gx_bench::real::RealBook>>;

fn start(seed: u64) -> Option<(Sh, SocketAddr)> {
    let r = gx_server::real::program().unwrap_or_else(|e| panic!("{e}"))?;
    let setup = gx_server::real::setup(r, seed, false);
    let session = Session::new(&r.book, r.names.clone(), setup).unwrap_or_else(|e| panic!("{e}"));
    let cfg = Config {
        id: "g1".into(),
        human: 0,
        token: TOKEN.into(),
        policy: "fixed".into(),
        seed,
        bot_seed: seed,
        autopay: false,
    };
    let table = Table::new(session, cfg).unwrap_or_else(|e| panic!("{e}"));
    let shared = Shared::new(table, None, Limits::default());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
    let s = Arc::clone(&shared);
    std::thread::spawn(move || serve::serve(listener, s));
    Some((shared, addr))
}

/// One HTTP exchange: (status, body).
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

/// What a decision is, as far as the client can tell: the reference kind,
/// the prompt's ask and the kind of its first option.
type Key = (String, String, String);

/// The key of decision `d`: the prompt without its `turn N \u{2014} ` prefix
/// and its ` (chosen so far: ...)` suffix.
fn key_of(d: &Value) -> Key {
    let prompt = st(d, "prompt");
    let ask = prompt.split_once(" \u{2014} ").map_or(prompt, |(_, a)| a);
    let ask = ask.split(" (chosen so far").next().unwrap_or(ask);
    let first = arr(d, "options").first().map_or("", |o| st(o, "kind"));
    (st(d, "kind").to_owned(), ask.to_owned(), first.to_owned())
}

/// The scripted answerer: a legal answer to any decision. Keep; a land in
/// its first main phase; a spell in its second; attack with everything;
/// block nothing; pay by tapping the first listed mana ability until `Pay`
/// is listed; announce the largest X; order triggers reversed; otherwise
/// `done`, a mana ability, an opposing player, or the first option.
fn answer(d: &Value, view: &Value, land_turn: &mut i64) -> Vec<i64> {
    let opts = arr(d, "options");
    let find = |k: &str| {
        opts.iter()
            .find(|o| st(o, "kind") == k)
            .map(|o| int(o, "index"))
    };
    let mine = int(view, "active") == 0 && arr(view, "stack").is_empty();
    let turn = int(view, "turn");
    if d.get("mana_payment").is_some_and(|m| !m.is_null()) {
        return vec![find("done").or(find("mana")).unwrap_or(0)];
    }
    match st(d, "kind") {
        "mulligan" => vec![find("keep").unwrap_or(0)],
        "priority" if mine && st(view, "step") == "main1" && *land_turn != turn => {
            *land_turn = turn;
            vec![find("play_land").unwrap_or(0)]
        }
        "priority" if mine && st(view, "step") == "main2" => vec![find("cast").unwrap_or(0)],
        "attackers" => {
            let mut seen = Vec::new();
            let mut out = Vec::new();
            for o in opts {
                if !seen.contains(&int(o, "obj")) {
                    seen.push(int(o, "obj"));
                    out.push(int(o, "index"));
                }
            }
            out
        }
        "blockers" => Vec::new(),
        "trigger_order" => (0..opts.len() as i64).rev().collect(),
        _ if opts.iter().any(|o| st(o, "kind") == "x") => {
            let xs = opts.iter().filter(|o| st(o, "kind") == "x");
            vec![xs.map(|o| int(o, "index")).max().unwrap_or(0)]
        }
        "target" | "choose" => {
            let opp = opts
                .iter()
                .find(|o| st(o, "kind") == "player" && int(o, "player") != 0);
            let pick = find("done")
                .or(find("mana"))
                .or(opp.map(|o| int(o, "index")));
            vec![pick.unwrap_or(0)]
        }
        _ => vec![0],
    }
}

/// A decision whose answer needs an option must list one.
fn answerable(d: &Value) -> bool {
    int(d, "min") <= 0 || !arr(d, "options").is_empty()
}

/// Plays one whole game at `seed`, adding its decisions to `tally` and what
/// it cannot answer to `bad`; false when no card release is linked.
fn play(seed: u64, tally: &mut BTreeMap<Key, usize>, bad: &mut Vec<String>) -> bool {
    let Some((shared, addr)) = start(seed) else {
        return false;
    };
    let q = format!("seat=0&token={TOKEN}");
    let head =
        format!("POST /api/tables/g1/matches/1/intent HTTP/1.1\r\nAuthorization: Bearer {TOKEN}");
    let mut land_turn = -1;
    let mut over = false;
    for _ in 0..40_000 {
        let (code, v) = get(addr, &format!("/api/tables/g1/matches/1/view?{q}"));
        assert_eq!(code, 200, "{v}");
        let view = parse(&v);
        if matches!(view.get("over"), Some(Value::Bool(true))) {
            over = true;
            break;
        }
        let (code, d) = get(addr, &format!("/api/tables/g1/matches/1/pending?{q}"));
        assert_eq!(code, 200, "{d}");
        let d = parse(&d);
        *tally.entry(key_of(&d)).or_default() += 1;
        if !answerable(&d) {
            bad.push(format!("{d:?}"));
        }
        let choices = answer(&d, &view, &mut land_turn);
        let list: Vec<String> = choices.iter().map(i64::to_string).collect();
        let body = format!(
            r#"{{"seq":{},"player":0,"choices":[{}]}}"#,
            int(&d, "seq"),
            list.join(",")
        );
        let (code, r) = http(addr, &head, &body);
        if code != 200 {
            bad.push(format!("intent {body} refused ({code}): {r}"));
            break;
        }
    }
    assert!(over || !bad.is_empty(), "seed {seed}: the game did not end");
    assert_eq!(shared.lock().table().halted(), None);
    true
}

/// Seeds played: the bench driver's, then three more deals.
const SEEDS: [u64; 4] = [gx_server::real::SEED, 4, 5, 6];

#[test]
fn every_decision_kind_a_real_deck_game_poses_is_answerable_in_the_client() {
    let mut tally = BTreeMap::new();
    let mut unanswerable = Vec::new();
    for seed in SEEDS {
        if !play(seed, &mut tally, &mut unanswerable) {
            println!("web_census: SKIP: {}", gx_front::ogram::ABSENT);
            return;
        }
    }
    println!("web_census: kind | ask | first option | decisions");
    for ((kind, ask, first), n) in &tally {
        println!("web_census: {kind} | {ask} | {first} | {n}");
    }
    let total: usize = tally.values().sum();
    println!(
        "web_census: {} games, {total} decisions, {} kinds, {} unanswerable",
        SEEDS.len(),
        tally.len(),
        unanswerable.len()
    );
    assert!(unanswerable.is_empty(), "unanswerable: {unanswerable:?}");
    for kind in ["priority", "mulligan", "attackers", "blockers"] {
        assert!(
            tally.keys().any(|k| k.0 == kind),
            "the games posed no {kind} decision: {tally:?}"
        );
    }
}
