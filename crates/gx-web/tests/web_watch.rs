//! Watching tables: a table whose viewpoint is a viewer that is no seat
//! (`gx_server::view::PUBLIC`, `ALL`) and is played by bots to the end, and
//! a fed table that replays a game's recorded entries (`Table::fed`).
//!
//! Checked on the way: a public view names no hand card (CR 400.2), an
//! all-seeing view lists every hand, an all-seeing view of a game with a
//! person seated is refused, and `entries_through` never goes backwards.
//! Skips, saying so, when the card release is absent.

gx_alloc::install!();

use gx_front::json::{self, Value};
use gx_server::record::Entry;
use gx_server::session::Session;
use gx_server::view::{ALL, PUBLIC};
use gx_web::table::{Config, Table};

/// Bot answers per `drain_some` call (the hub's slice).
const SLICE: usize = 64;

type Prog = &'static gx_bench::real::RealBook;

fn release() -> Option<&'static gx_bench::real::Real> {
    match gx_server::real::program() {
        Ok(r) => r,
        Err(e) => panic!("{e}"),
    }
}

/// A session of the bench game at `seed`: the same setup every time, so a
/// table and its replay play the same game.
fn session(r: &'static gx_bench::real::Real, seed: u64) -> Session<Prog> {
    let setup = gx_server::real::setup(r, seed, true);
    Session::new(&r.book, r.names.clone(), setup).unwrap_or_else(|e| panic!("{e}"))
}

fn cfg(human: u8) -> Config {
    Config {
        id: "w1".into(),
        human,
        token: "watch-token-0".into(),
        policy: "fixed".into(),
        seed: gx_server::real::SEED,
        bot_seed: 7,
        autopay: true,
    }
}

fn parse(s: &str) -> Value {
    json::parse(s.as_bytes()).unwrap_or_else(|e| panic!("{e:?}: {s}"))
}

fn arr<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k).and_then(Value::arr).unwrap_or_default()
}

fn st<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::str).unwrap_or("")
}

/// Plays a watching table's bots to the game's end.
fn to_the_end(t: &mut Table<Prog>) {
    for _ in 0..100_000 {
        if t.drain_some(SLICE) {
            assert!(t.over(), "the drain ended with the game live");
            assert_eq!(t.halted(), None, "the table halted: {:?}", t.halted());
            return;
        }
    }
    panic!("the game did not end");
}

#[test]
fn a_public_table_plays_bots_to_the_end_and_names_no_hand_card() {
    let Some(r) = release() else {
        println!("web_watch: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let mut t = Table::new(session(r, gx_server::real::SEED), cfg(PUBLIC))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        !t.authorised(None, Some("watch-token-0")),
        "a watching table has no person"
    );
    to_the_end(&mut t);
    let v = parse(&t.view());
    let frames = t.frame_count();
    assert!(t.drain_some(SLICE), "a finished table says so again");
    assert_eq!(
        t.frame_count(),
        frames,
        "a finished watching table wrote another frame"
    );
    assert_eq!(st(&v, "visibility"), "public");
    assert!(
        v.get("viewer").is_some_and(|x| matches!(x, Value::Null)),
        "a public view named a seat: {v:?}"
    );
    for p in arr(&v, "players") {
        assert!(
            p.get("hand").is_some_and(|h| matches!(h, Value::Null)),
            "a public view listed a hand: {p:?}"
        );
    }
    let info = parse(&gx_web::frames::table_info(&t));
    assert_eq!(st(&info, "spectator"), "public");
    assert!(
        gx_web::frames::primer(&t).contains(r#""spectator":"public""#),
        "the primer named no public spectator"
    );
    let seats = parse(&gx_web::frames::seat_infos(&t));
    for s in seats.arr().unwrap_or_default() {
        assert!(
            s.get("human")
                .is_some_and(|h| matches!(h, Value::Bool(false))),
            "a watching table seated a person: {s:?}"
        );
    }
    let (code, _, msg) = t
        .concede()
        .err()
        .unwrap_or_else(|| panic!("a watching table conceded"));
    assert_eq!((code, msg.as_str()), (403, "this table has no person seat"));
}

#[test]
fn an_all_table_lists_every_hand() {
    let Some(r) = release() else {
        println!("web_watch: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let t =
        Table::new(session(r, gx_server::real::SEED), cfg(ALL)).unwrap_or_else(|e| panic!("{e}"));
    let v = parse(&t.view());
    assert_eq!(st(&v, "visibility"), "omniscient");
    let info = parse(&gx_web::frames::table_info(&t));
    assert_eq!(st(&info, "spectator"), "omniscient");
    let players = arr(&v, "players");
    assert_eq!(players.len(), 4);
    for p in players {
        let hand = p
            .get("hand")
            .and_then(Value::arr)
            .unwrap_or_else(|| panic!("an all-seeing view listed no hand: {p:?}"));
        assert!(!hand.is_empty(), "an all-seeing view hid a hand: {p:?}");
    }
}

#[test]
fn a_fed_table_replays_a_bot_table() {
    let Some(r) = release() else {
        println!("web_watch: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let mut live =
        Table::new(session(r, gx_server::real::SEED), cfg(ALL)).unwrap_or_else(|e| panic!("{e}"));
    to_the_end(&mut live);
    let entries = live.entries();
    assert!(!entries.is_empty(), "the record holds no entry");
    let mut fed = Table::fed(session(r, gx_server::real::SEED), cfg(PUBLIC), 0)
        .unwrap_or_else(|e| panic!("{e}"));
    fed.feed(&entries);
    to_the_end(&mut fed);
    assert_eq!(
        fed.winners(),
        live.winners(),
        "the replay chose other winners"
    );
    assert_eq!(fed.head(), live.head(), "the replay read other events");
    assert_eq!(fed.recorded(), live.recorded());
    assert!(
        fed.entries() == entries,
        "the replay recorded other entries"
    );
    assert_eq!(
        fed.setup().seed,
        live.setup().seed,
        "the replay is another setup"
    );
}

#[test]
fn an_all_view_of_a_person_game_is_refused() {
    let Some(r) = release() else {
        println!("web_watch: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let e = match Table::fed(session(r, gx_server::real::SEED), cfg(ALL), 1) {
        Ok(_) => panic!("an all-seeing view of a person's game was offered"),
        Err(e) => e,
    };
    assert!(
        e.contains("an all-seeing view of a game with a person seated"),
        "{e}"
    );
}

#[test]
fn entries_through_is_monotone() {
    let Some(r) = release() else {
        println!("web_watch: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let mut live =
        Table::new(session(r, gx_server::real::SEED), cfg(ALL)).unwrap_or_else(|e| panic!("{e}"));
    to_the_end(&mut live);
    let entries: Vec<Entry> = live.entries();
    let mut fed = Table::fed(session(r, gx_server::real::SEED), cfg(PUBLIC), 0)
        .unwrap_or_else(|e| panic!("{e}"));
    fed.feed(&entries);
    to_the_end(&mut fed);
    let head = fed.head();
    assert!(head > 1, "the replay read {head} events");
    let mut last = 0;
    for k in 1..=head {
        let n = fed
            .entries_through(k)
            .unwrap_or_else(|| panic!("no entry count for event {k}"));
        assert!(
            n >= last,
            "entries_through({k}) = {n} went back from {last}"
        );
        last = n;
    }
    assert!(fed.entries_through(head + 1).is_none(), "past the head");
    assert_eq!(Some(fed.recorded()), fed.entries_through(head));
}
