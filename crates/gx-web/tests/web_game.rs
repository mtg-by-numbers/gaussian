//! A whole four-seat game played over HTTP the way the reference web client
//! plays it: the event stream (`hello`, then `match_start`, `snapshot`,
//! `event`, `decision`, `match_end` after a subscribe), the seat's `view`,
//! `events` and `pending` reads, and `intent` answers, against three fixed
//! bot seats, to the game's end (17, "Adapter to the reference web client").
//!
//! Checked on the way: every frame and record carries the members the
//! reference client's protocol types require; no card the human seat may
//! not know is named in any view it is sent (CR 400.2, 708.2); the request
//! limits refuse oversized and unauthorised requests. Skips, saying so,
//! when the card release is absent.

gx_alloc::install!();

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use gx_front::json::{self, Value};
use gx_server::session::Session;
use gx_view::ce::part::Program;
use gx_web::http::Limits;
use gx_web::serve::{self, Shared};
use gx_web::table::{Config, Table};

const TOKEN: &str = "test-token-0";

type Sh = Arc<Shared<&'static gx_bench::real::RealBook>>;

fn start() -> Option<(Sh, SocketAddr)> {
    start_with(gx_server::real::SEED, true)
}

fn start_with(seed: u64, autopay: bool) -> Option<(Sh, SocketAddr)> {
    let r = gx_server::real::program().unwrap_or_else(|e| panic!("{e}"))?;
    let setup = gx_server::real::setup(r, seed, autopay);
    let session = Session::new(&r.book, r.names.clone(), setup).unwrap_or_else(|e| panic!("{e}"));
    Some(seat(session, seed, autopay))
}

fn seat<P: Program + Send + 'static>(
    session: Session<P>,
    seed: u64,
    autopay: bool,
) -> (Arc<Shared<P>>, SocketAddr) {
    let cfg = Config {
        id: "g1".into(),
        human: 0,
        token: TOKEN.into(),
        policy: "fixed".into(),
        seed,
        bot_seed: seed,
        autopay,
    };
    let table = Table::new(session, cfg).unwrap_or_else(|e| panic!("{e}"));
    let shared = Shared::new(table, None, Limits::default());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
    let s = Arc::clone(&shared);
    std::thread::spawn(move || serve::serve(listener, s));
    (shared, addr)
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

fn has(v: &Value, what: &str, keys: &[&str]) {
    for k in keys {
        assert!(v.get(k).is_some(), "{what} lacks `{k}`");
    }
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

const CARD: &[&str] = &[
    "id",
    "name",
    "types",
    "printing",
    "token",
    "tapped",
    "power",
    "toughness",
    "damage",
    "attacking",
    "controller",
    "owner",
    "summon_sick",
];
const PLAYER: &[&str] = &[
    "seat",
    "name",
    "life",
    "lost",
    "spells_cast_this_turn",
    "life_gained_this_turn",
    "life_lost_this_turn",
    "tokens_created_this_turn",
    "library_size",
    "hand_size",
    "graveyard_size",
    "hand",
    "battlefield",
    "graveyard",
    "exile",
    "pool",
    "command",
    "commanders",
    "completed_dungeons",
    "commander_casts",
];
const VIEW: &[&str] = &[
    "viewer",
    "visibility",
    "turn",
    "round",
    "step",
    "phase",
    "active",
    "priority",
    "over",
    "draw",
    "winner",
    "players",
    "stack",
    "pending",
];

/// Checks a `View` against the reference types and the hidden slots.
fn check_view(v: &Value, hidden: &[u16]) {
    has(v, "View", VIEW);
    let players = arr(v, "players");
    assert_eq!(players.len(), 4);
    for p in players {
        has(p, "PlayerView", PLAYER);
        if int(p, "seat") != 0 {
            assert!(arr(p, "hand").is_empty(), "another seat's hand was sent");
        }
        for zone in ["hand", "battlefield", "graveyard", "exile", "command"] {
            for c in arr(p, zone) {
                has(c, "CardView", CARD);
                let slot = u16::try_from((int(c, "id") & 0xffff) - 1).unwrap_or(u16::MAX);
                let named = c.get("face_down").is_none();
                assert!(
                    !(named && hidden.contains(&slot)),
                    "hidden slot {slot} was named"
                );
            }
        }
    }
    if let Some(d) = v.get("decision").filter(|d| !d.is_null()) {
        check_decision(d);
    }
}

fn check_decision(d: &Value) {
    has(
        d,
        "Decision",
        &["seq", "player", "kind", "prompt", "min", "max", "options"],
    );
    for o in arr(d, "options") {
        has(o, "Option", &["index", "kind", "label", "player"]);
    }
}

/// Checks one stream frame's members by its type.
fn check_frame(f: &Value) {
    has(f, "Frame", &["v", "t", "seq", "body"]);
    assert_eq!(int(f, "v"), 1);
    let b = f.get("body").unwrap_or(&Value::Null);
    let need: &[&str] = match st(f, "t") {
        "hello" => &["session", "tables"],
        "match_start" => &["seats", "seed", "spectator", "bot_policy"],
        "snapshot" => &["view", "turn_starts", "head", "seats"],
        "event" => &["event", "line"],
        "decision" => &["player", "kind", "prompt"],
        "match_end" => &["result", "winner", "head"],
        t => panic!("unexpected frame type {t}"),
    };
    has(b, st(f, "t"), need);
    if st(f, "t") == "event" {
        has(
            b.get("event").unwrap_or(&Value::Null),
            "Event",
            &["seq", "kind", "player"],
        );
    }
}

/// The stream: frames, parsed, through a channel.
fn stream(addr: SocketAddr) -> mpsc::Receiver<Value> {
    let (tx, rx) = mpsc::channel();
    let mut s = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
    let req = format!("GET /api/stream?token={TOKEN} HTTP/1.1\r\nHost: test\r\n\r\n");
    s.write_all(req.as_bytes())
        .unwrap_or_else(|e| panic!("{e}"));
    std::thread::spawn(move || {
        for line in BufReader::new(s).lines() {
            let Ok(line) = line else { return };
            if let Some(d) = line.strip_prefix("data: ")
                && tx.send(parse(d)).is_err()
            {
                return;
            }
        }
    });
    rx
}

/// The human seat's choices: the bench driver's fixed policy, read from
/// the reference `Decision` (keep; a land in its first main phase; a spell
/// in its second; attack with everything; block nothing; pay and target).
fn choose(d: &Value, view: &Value, land_turn: &mut i64) -> Vec<i64> {
    let opts = arr(d, "options");
    let find = |k: &str| {
        opts.iter()
            .find(|o| st(o, "kind") == k)
            .map(|o| int(o, "index"))
    };
    let mine = int(view, "active") == 0 && arr(view, "stack").is_empty();
    let turn = int(view, "turn");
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

#[test]
fn a_whole_game_through_the_reference_client_protocol() {
    let Some((shared, addr)) = start() else {
        println!("web_game: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let rx = stream(addr);
    let hello = rx
        .recv_timeout(Duration::from_secs(30))
        .unwrap_or_else(|e| panic!("{e}"));
    check_frame(&hello);
    let session = st(hello.get("body").unwrap_or(&Value::Null), "session").to_owned();
    let sub = format!(r#"{{"session":"{session}","table":"g1","mode":"focus"}}"#);
    assert_eq!(http(addr, "POST /api/subscribe HTTP/1.1", &sub).0, 200);
    let q = format!("seat=0&token={TOKEN}");
    let mut land_turn = -1;
    let mut answers = 0;
    for _ in 0..20_000 {
        let (code, v) = get(addr, &format!("/api/tables/g1/matches/1/view?{q}"));
        assert_eq!(code, 200, "{v}");
        let view = parse(&v);
        let hidden = shared.lock().table_mut().hidden_from_human();
        check_view(&view, &hidden);
        if view
            .get("over")
            .is_some_and(|o| matches!(o, Value::Bool(true)))
        {
            break;
        }
        let (code, d) = get(addr, &format!("/api/tables/g1/matches/1/pending?{q}"));
        assert_eq!(code, 200, "{d}");
        let d = parse(&d);
        let choices = choose(&d, &view, &mut land_turn);
        let list: Vec<String> = choices.iter().map(i64::to_string).collect();
        let body = format!(
            r#"{{"seq":{},"player":0,"choices":[{}]}}"#,
            int(&d, "seq"),
            list.join(",")
        );
        let head = format!(
            "POST /api/tables/g1/matches/1/intent HTTP/1.1\r\nAuthorization: Bearer {TOKEN}"
        );
        let (code, r) = http(addr, &head, &body);
        assert_eq!(code, 200, "intent {body} refused: {r}");
        answers += 1;
    }
    let (over, halted) = {
        let h = shared.lock();
        (h.table().over(), h.table().halted().map(str::to_owned))
    };
    assert!(over, "the game did not end");
    assert_eq!(halted, None);
    let mut kinds = Vec::new();
    let mut end = None;
    while end.is_none() {
        let f = rx
            .recv_timeout(Duration::from_secs(30))
            .unwrap_or_else(|e| panic!("no match_end: {e}"));
        check_frame(&f);
        let t = st(&f, "t").to_owned();
        if t == "snapshot" {
            check_view(
                f.get("body")
                    .and_then(|b| b.get("view"))
                    .unwrap_or(&Value::Null),
                &[],
            );
        }
        if t == "match_end" {
            end = Some(f);
        }
        if !kinds.contains(&t) {
            kinds.push(t);
        }
    }
    for t in ["match_start", "snapshot", "event", "decision", "match_end"] {
        assert!(kinds.iter().any(|k| k == t), "no {t} frame");
    }
    let (code, ev) = get(
        addr,
        &format!("/api/tables/g1/matches/1/events?since=0&{q}"),
    );
    assert_eq!(code, 200);
    let ev = parse(&ev);
    assert!(ev.arr().is_some_and(|a| a.len() > 100));
    for e in ev.arr().unwrap_or_default() {
        has(e, "EventBody", &["event", "line"]);
    }
    println!(
        "web_game: {answers} human answers, winners {:#06b}",
        shared.lock().table().winners()
    );
}

#[test]
fn requests_over_the_limits_or_without_the_token_are_refused() {
    let Some((shared, addr)) = start() else {
        println!("web_game: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let long = "x".repeat(10 * 1024);
    let (code, _) = http(
        addr,
        &format!("GET /api/tables HTTP/1.1\r\nX-Long: {long}"),
        "",
    );
    assert_eq!(code, 431);
    let big = "y".repeat(65 * 1024);
    assert_eq!(http(addr, "POST /api/subscribe HTTP/1.1", &big).0, 413);
    let (code, _) = get(addr, "/api/tables/g1/matches/1/view?seat=0&token=wrong");
    assert_eq!(code, 401);
    let (code, _) = get(addr, "/api/tables/g1/matches/1/view");
    assert_eq!(code, 401, "a spectator must not get the seat's view");
    let head = "POST /api/tables/g1/matches/1/intent HTTP/1.1\r\nAuthorization: Bearer wrong";
    assert_eq!(
        http(addr, head, r#"{"seq":1,"player":0,"choices":[0]}"#).0,
        401
    );
    let head =
        format!("POST /api/tables/g1/matches/1/intent HTTP/1.1\r\nAuthorization: Bearer {TOKEN}");
    let (code, _) = http(addr, &head, r#"{"seq":999999,"player":0,"choices":[0]}"#);
    assert_eq!(code, 409, "a stale intent must be refused");
    let (code, _) = http(addr, &head, r#"{"seq":0,"player":0,"choices":[99]}"#);
    assert!(code == 409 || code == 400);
    let (code, _) = get(addr, "/../etc/passwd");
    assert_eq!(code, 404);
    assert!(shared.lock().table().head() > 0);
}

/// What a game showed the human seat, counted over every view and decision.
#[derive(Default, Debug)]
struct Seen {
    /// Battlefield creatures whose power or toughness differs from the
    /// printed values (the engine's layer 7 numbers, CR 613.4).
    pumped: usize,
    /// Objects with counters (CR 122).
    countered: usize,
    /// Objects attached to another (CR 701.3).
    attached: usize,
    /// Objects with keywords.
    keyworded: usize,
    /// Stack objects with targets (CR 601.2c).
    targeted: usize,
    /// Mana windows (CR 601.2g), and mana abilities activated in them.
    windows: usize,
    /// Mana abilities activated from a window.
    tapped: usize,
    /// X announcements (CR 107.3a).
    xs: usize,
    /// Trigger orders answered as one permutation (CR 603.3b).
    orders: usize,
}

/// Counts board facts and checks they never name a hidden card: a
/// face-down or unknown card carries no keywords and no counters' names
/// beyond what the session sends of any object (CR 400.2, 708.2).
fn board_facts(v: &Value, seen: &mut Seen) {
    for p in arr(v, "players") {
        for c in arr(p, "battlefield") {
            let printed = st(c, "printed_pt");
            let now = format!("{}/{}", int(c, "power"), int(c, "toughness"));
            seen.pumped += usize::from(!printed.is_empty() && printed != now);
            seen.countered += usize::from(c.get("counters").is_some());
            seen.attached += usize::from(c.get("attached_to").is_some());
            seen.keyworded += usize::from(!arr(c, "keywords").is_empty());
            if c.get("face_down").is_some() {
                assert!(c.get("keywords").is_none(), "a hidden card's keywords");
            }
            if let Some(h) = c.get("attached_to").and_then(Value::int) {
                let all = arr(v, "players")
                    .iter()
                    .flat_map(|q| arr(q, "battlefield"))
                    .any(|x| int(x, "id") == h);
                assert!(all, "attached to {h}, which is not on the battlefield");
            }
        }
    }
    for so in arr(v, "stack") {
        let t = arr(so, "targets");
        seen.targeted += usize::from(!t.is_empty());
        for x in t {
            has(x, "TargetView", &["player", "is_player"]);
        }
    }
}

/// The manual-payment driver: as [`choose`], and in a mana window it
/// activates the first listed mana ability until `Pay` is listed; an X is
/// announced as the largest listed; a trigger order is the reverse of the
/// listed order (one permutation).
fn choose_manual(d: &Value, view: &Value, land_turn: &mut i64, seen: &mut Seen) -> Vec<i64> {
    let opts = arr(d, "options");
    let find = |k: &str| {
        opts.iter()
            .find(|o| st(o, "kind") == k)
            .map(|o| int(o, "index"))
    };
    if let Some(mp) = d.get("mana_payment").filter(|m| !m.is_null()) {
        has(mp, "ManaPaymentWindow", &["card", "cost", "owed", "pool"]);
        for k in ["cost", "owed"] {
            let c = mp.get(k).unwrap_or(&Value::Null);
            has(c, "PaymentCost", &["generic", "mana"]);
            assert_eq!(arr(c, "mana").len(), 6);
        }
        assert_eq!(arr(mp, "pool").len(), 6);
        assert_eq!(st(d, "kind"), "choose");
        let owed = mp.get("owed").unwrap_or(&Value::Null);
        let none =
            int(owed, "generic") == 0 && arr(owed, "mana").iter().all(|n| n.int() == Some(0));
        seen.windows += 1;
        if let Some(pay) = find("done") {
            assert!(none, "Pay is listed while mana is still owed: {mp:?}");
            return vec![pay];
        }
        seen.tapped += 1;
        return vec![find("mana").unwrap_or_else(|| panic!("a window with nothing to do"))];
    }
    if st(d, "kind") == "trigger_order" {
        seen.orders += 1;
        assert_eq!(int(d, "min"), opts.len() as i64);
        return (0..opts.len() as i64).rev().collect();
    }
    if opts.iter().any(|o| st(o, "kind") == "x") {
        seen.xs += 1;
        let xs = opts.iter().filter(|o| st(o, "kind") == "x");
        return vec![xs.map(|o| int(o, "index")).max().unwrap_or(0)];
    }
    choose(d, view, land_turn)
}

/// The human seat's choices in a game: the driver, given the decision,
/// the view, the turn of its last land and what it has seen.
type Driver = fn(&Value, &Value, &mut i64, &mut Seen) -> Vec<i64>;

/// Plays a whole game over HTTP with the human seat driven by
/// [`choose_manual`]; returns what it saw.
fn play(addr: SocketAddr, shared: &Sh) -> Seen {
    let seen = play_with(addr, shared, choose_manual, |_| false);
    let h = shared.lock();
    assert!(h.table().over(), "the game did not end");
    assert_eq!(h.table().halted(), None);
    seen
}

/// Plays over HTTP with `driver` until the game ends or `enough` holds.
fn play_with<P: Program + Send + 'static>(
    addr: SocketAddr,
    shared: &Arc<Shared<P>>,
    driver: Driver,
    enough: fn(&Seen) -> bool,
) -> Seen {
    let q = format!("seat=0&token={TOKEN}");
    let mut land_turn = -1;
    let mut seen = Seen::default();
    for _ in 0..40_000 {
        let (code, v) = get(addr, &format!("/api/tables/g1/matches/1/view?{q}"));
        assert_eq!(code, 200, "{v}");
        let view = parse(&v);
        let hidden = shared.lock().table_mut().hidden_from_human();
        check_view(&view, &hidden);
        board_facts(&view, &mut seen);
        if enough(&seen)
            || view
                .get("over")
                .is_some_and(|o| matches!(o, Value::Bool(true)))
        {
            break;
        }
        let (code, d) = get(addr, &format!("/api/tables/g1/matches/1/pending?{q}"));
        assert_eq!(code, 200, "{d}");
        let d = parse(&d);
        let choices = driver(&d, &view, &mut land_turn, &mut seen);
        let list: Vec<String> = choices.iter().map(i64::to_string).collect();
        let body = format!(
            r#"{{"seq":{},"player":0,"choices":[{}]}}"#,
            int(&d, "seq"),
            list.join(",")
        );
        let head = format!(
            "POST /api/tables/g1/matches/1/intent HTTP/1.1\r\nAuthorization: Bearer {TOKEN}"
        );
        let (code, r) = http(addr, &head, &body);
        assert_eq!(code, 200, "intent {body} refused: {r}");
    }
    assert_eq!(shared.lock().table().halted(), None);
    seen
}

/// `--no-autopay`: the human seat pays every spell through the mana
/// window (CR 601.2g), whose readout is the engine's locked total and what
/// the pool leaves owed; `Pay` is listed only when nothing is owed. The
/// board carries the engine's power and toughness, counters, attachments,
/// keywords and stack targets.
#[test]
fn manual_payment_and_board_facts() {
    let Some((shared, addr)) = start_with(gx_server::real::SEED, false) else {
        println!("web_game: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let seen = play(addr, &shared);
    println!("web_game: manual: {seen:?}");
    assert!(
        seen.windows > 0 && seen.tapped > 0,
        "no mana window: {seen:?}"
    );
    assert!(seen.keyworded > 0, "no keywords shown: {seen:?}");
}

/// The demo table's driver: as [`choose_manual`], and in its own main
/// phases with an empty stack a land first, then the spell its preference
/// names (turn by turn: the X token spell, the trigger spell, the Aura, the
/// counter instant), aiming at its own creatures.
fn choose_demo(d: &Value, view: &Value, land_turn: &mut i64, seen: &mut Seen) -> Vec<i64> {
    let opts = arr(d, "options");
    let label = |o: &Value| st(o, "label").to_owned();
    let mine = int(view, "active") == 0 && arr(view, "stack").is_empty();
    let main = matches!(st(view, "step"), "main1" | "main2");
    if st(d, "kind") == "priority" && mine && main {
        let turn = int(view, "turn");
        if *land_turn != turn
            && let Some(o) = opts.iter().find(|o| st(o, "kind") == "play_land")
        {
            *land_turn = turn;
            return vec![int(o, "index")];
        }
        const PREFER: [&str; 4] = ["Hound Call", "Heron Call", "Thorn Ward", "Pebble Toss"];
        let k = usize::try_from(turn).unwrap_or(0);
        for i in 0..PREFER.len() {
            let want = format!("Cast {}", PREFER[(k + i) % PREFER.len()]);
            if let Some(o) = opts.iter().find(|o| label(o) == want) {
                return vec![int(o, "index")];
            }
        }
    }
    demo_numbers(view);
    if st(d, "kind") == "target" {
        let own = opts
            .iter()
            .find(|o| st(o, "kind") == "obj" && int(o, "player") == 0);
        if let Some(o) = own {
            return vec![int(o, "index")];
        }
    }
    choose_manual(d, view, land_turn, seen)
}

/// The demo's creatures have no effect but their +1/+1 counters, so the
/// engine's layer 7 numbers are the printed ones plus the counters (CR
/// 613.4c); the adapter only copies them.
fn demo_numbers(view: &Value) {
    for p in arr(view, "players") {
        for c in arr(p, "battlefield") {
            let Some((pp, pt)) = st(c, "printed_pt").split_once('/') else {
                continue;
            };
            let n = c
                .get("counters")
                .and_then(|m| m.get("P1P1"))
                .and_then(Value::int)
                .unwrap_or(0);
            let (pp, pt): (i64, i64) = (pp.parse().unwrap_or(-99), pt.parse().unwrap_or(-99));
            assert_eq!(
                (int(c, "power"), int(c, "toughness")),
                (pp + n, pt + n),
                "{c:?}"
            );
        }
    }
}

/// The invented-card table (`gx_web::demo`) with manual payment: the board
/// shows the engine's power and toughness raised by +1/+1 counters (CR
/// 613.4c), counters (122.1a), an Aura attached to its creature (303.4),
/// keywords, a targeted spell on the stack (601.2c), an X announced
/// (107.3a), and two upkeep triggers ordered as one permutation (603.3b).
#[test]
fn the_demo_table_shows_counters_attachments_targets_x_and_trigger_order() {
    let (prog, names, setup) =
        gx_web::demo::game(gx_server::real::SEED, false).unwrap_or_else(|e| panic!("{e}"));
    let session = Session::new(prog, names, setup).unwrap_or_else(|e| panic!("{e}"));
    let (shared, addr) = seat(session, gx_server::real::SEED, false);
    let all = |s: &Seen| {
        s.pumped > 0
            && s.countered > 0
            && s.attached > 0
            && s.targeted > 0
            && s.xs > 0
            && s.orders > 0
            && s.windows > 0
    };
    let seen = play_with(addr, &shared, choose_demo, all);
    println!("web_game: demo: {seen:?}");
    assert!(all(&seen), "not every board fact was shown: {seen:?}");
    assert!(seen.keyworded > 0, "no keywords shown: {seen:?}");
}

/// A trigger order is one permutation of the shown triggers (CR 603.3b):
/// a repeat, a missing index or an index not shown is refused before the
/// session sees anything; a permutation becomes the session ids in order.
#[test]
fn a_trigger_order_must_be_a_permutation() {
    use gx_web::ask::{Bad, Pending};
    let p = Pending {
        seq: 7,
        kind: "trigger_order",
        ids: vec![0x0800_0003, 0x0800_0005, 0x0800_0009],
        ..Pending::default()
    };
    for bad in [&[0, 1][..], &[0, 0, 1], &[0, 1, 3], &[2, 1, -1]] {
        assert!(matches!(p.answer(7, bad), Err(Bad::Choice(_))), "{bad:?}");
    }
    assert_eq!(p.answer(6, &[0, 1, 2]), Err(Bad::Stale));
    let (ids, done) = p.answer(7, &[2, 0, 1]).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(ids, vec![0x0800_0009, 0x0800_0003, 0x0800_0005]);
    assert_eq!(done, None);
}

/// A kick ask carries `"ask":"kick"` and formats options `"Do not pay"` first
/// then `"Pay kicker {cost}"`; multikicker sets `"amount"` on each option.
#[test]
fn a_kick_ask_has_ask_kick_and_first_no_options() {
    use gx_web::ask::{self, Cx};
    use gx_web::board::Names;
    let defs = std::collections::BTreeMap::new();
    let seats = vec!["You".into(), "Seat 1".into()];
    let cx = Cx {
        names: Names {
            defs: &defs,
            moves: &[],
        },
        seats: &seats,
        attackers: &[],
        pool: &[],
    };
    let single = parse(
        r#"{"kind":"choose","topic":"announce","ask":"kick","cost":[0,0,0,1,0,0,0,1],"answerer":0,"tag":1,"options":[{"id":1,"act":"choose","n":0},{"id":2,"act":"choose","n":1}]}"#,
    );
    let p = ask::pending(&single, &cx, 1, 1);
    let v = parse(&p.json);
    let opts = arr(&v, "options");
    assert_eq!(st(&opts[0], "label"), "Do not pay");
    assert_eq!(st(&opts[1], "label"), "Pay kicker {1}{R}");
    let multi = parse(
        r#"{"kind":"choose","topic":"announce","ask":"kick","cost":[0,0,0,0,0,0,0,1],"multi":true,"answerer":0,"tag":2,"options":[{"id":1,"act":"choose","n":0},{"id":2,"act":"choose","n":1},{"id":3,"act":"choose","n":2}]}"#,
    );
    let pm = ask::pending(&multi, &cx, 2, 1);
    let vm = parse(&pm.json);
    let mopts = arr(&vm, "options");
    assert_eq!(st(&mopts[0], "label"), "Do not pay");
    assert_eq!(int(&mopts[0], "amount"), 0);
    assert_eq!(st(&mopts[2], "label"), "Pay kicker {1} x 2");
    assert_eq!(int(&mopts[2], "amount"), 2);
}
