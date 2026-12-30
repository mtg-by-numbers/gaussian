//! The game record and concession (18, phase 1), in process: a concession
//! at any decision is a recorded leave through the engine's leave procedure
//! (CR 104.3a, 800.4a) and replays to the same event hash; a game resumed
//! from its record file equals the live game; a torn tail is cut off; a
//! record whose hash differs is held (the divergence alarm); a failed append
//! undoes the answer. Skips, saying so, when the card release is absent.

gx_alloc::install!();

use std::path::PathBuf;

use gx_bench::real::RealBook;
use gx_server::bot::Policy;
use gx_server::record::{self, Entry, FileSink, Header, Pins, Row, Sink};
use gx_server::session::{N, Refusal, Session, State};
use gx_server::wire;

/// The floors each part asserts. The whole games asserted at least 3 decision
/// kinds (first test), and at least 30 concessions and 3 kinds (second test)
/// across all parts; the parts' floors add up to those (the kinds are
/// reached together, in the part named by the 3).
const KINDS_1: [usize; PARTS] = [2, 3, 2];
const KINDS_2: [usize; PARTS] = [2, 3, 1];
const LEAVES_2: [usize; PARTS] = [5, 10, 15];

fn game(seed: u64) -> Option<(Session<&'static RealBook>, &'static RealBook, Vec<String>)> {
    let r = gx_server::real::program().unwrap_or_else(|e| panic!("{e}"))?;
    let setup = gx_server::real::setup(r, seed, false);
    let s = Session::new(&r.book, r.names.clone(), setup).unwrap_or_else(|e| panic!("{e}"));
    Some((s, &r.book, r.names.clone()))
}

/// Plays until `max` decisions are answered or the game ends.
fn drive<P: gx_view::ce::part::Program>(s: &mut Session<P>, bots: &mut [Policy; N], max: u64) {
    while s.decisions() < max {
        let mut ask = None;
        for seat in 0..N as u8 {
            for line in s.take_out(seat) {
                let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                // A decision a concession made stale is skipped, as a
                // client's answer to it would be refused.
                let now = s.posed().map(|p| p.decision.answerer) == Some(seat)
                    && wire::int(&v, "tag") == s.tag().map(i64::from);
                if wire::kind(&v) == "decision" && now {
                    ask = Some((seat, wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"))));
                }
            }
        }
        let Some((seat, a)) = ask else { break };
        let answer = bots[usize::from(seat)].choose(&a);
        s.answer(seat, &answer)
            .unwrap_or_else(|e| panic!("{}", e.reason()));
    }
}

fn random4(seed: u64) -> [Policy; N] {
    core::array::from_fn(|i| Policy::random(seed, i as u8))
}

fn dir(name: &str) -> PathBuf {
    let base = option_env!("CARGO_TARGET_TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let d = base.join(format!("gx-record-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap_or_else(|e| panic!("{e}"));
    d
}

fn header<P: gx_view::ce::part::Program>(game: &str, s: &Session<P>, names: &[String]) -> Header {
    Header {
        game: game.into(),
        pins: Pins::current(names),
        seats: vec!["random".into(); N],
        setup: s.setup().clone(),
        source: None,
    }
}

/// CR 104.3a, 800.4a: a seat concedes at a decision of every kind the game
/// reaches (its own or another seat's); the next decision goes to a seat
/// still in the game; the export carries the leave at its place and
/// replays to the same event hash. The first 30 decisions are all sampled:
/// the mulligan bottoms come after every seat has kept (CR 103.5).
fn concessions_at_every_kind(part: usize) {
    let Some(r) = gx_server::real::program().unwrap_or_else(|e| panic!("{e}")) else {
        println!("record: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let book: &'static RealBook = &r.book;
    let names = &r.names;
    let setup = gx_server::real::setup(r, 11, false);
    let mut kinds = std::collections::BTreeSet::new();
    for (k, at) in (0..30u64)
        .chain((0..24u64).map(|i| i * i + i / 3))
        .enumerate()
        .filter(|(k, _)| k % PARTS == part)
    {
        let mut s =
            Session::new(book, names.clone(), setup.clone()).unwrap_or_else(|e| panic!("{e}"));
        let mut bots = random4(11 + k as u64);
        drive(&mut s, &mut bots, at);
        let Some(p) = s.posed() else { continue };
        kinds.insert(gx_server::session::kind_name(p.decision.kind));
        let who = if k % 2 == 0 {
            p.decision.answerer
        } else {
            (p.decision.answerer + 1) % N as u8
        };
        s.concede(who)
            .unwrap_or_else(|e| panic!("at {at}: {}", e.reason()));
        assert_eq!(
            s.concede(who),
            Err(Refusal::Left { seat: who }),
            "a seat leaves once"
        );
        if let State::Posed(p) = s.state() {
            assert_ne!(
                p.decision.answerer, who,
                "at {at}: the left seat is asked nothing"
            );
        }
        drive(&mut s, &mut bots, at + 120);
        let line = s.export();
        assert!(
            line.contains(&format!("{{\"leave\":{who}}}")),
            "{line:.200}"
        );
        let r = Session::replay(book, names.clone(), &line).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((r.chain(), r.entries()), (s.chain(), s.entries()));
        assert_eq!(r.export(), line);
    }
    println!("record: part {part} conceded at decision kinds {kinds:?}");
    assert!(kinds.len() >= KINDS_1[part], "{kinds:?}");
}

/// The concession game is played in `PARTS` interleaved parts (one test
/// function each, so Bazel runs them as separate targets).
const PARTS: usize = 3;

#[test]
fn a_concession_at_any_decision_is_recorded_and_replays_part_0_shard_a() {
    concessions_at_every_kind(0);
}

#[test]
fn a_concession_at_any_decision_is_recorded_and_replays_part_1_shard_b() {
    concessions_at_every_kind(1);
}

#[test]
fn a_concession_at_any_decision_is_recorded_and_replays_part_2_shard_c() {
    concessions_at_every_kind(2);
}

/// 18 "Crash recovery": the record file of a game with a concession, read
/// back and replayed, gives the live game: the same event hash at every
/// entry, the same posed decision and the same view for every seat; the
/// resumed game appends to the same file.
#[test]
fn a_game_resumed_from_its_record_equals_the_live_game() {
    let Some((mut s, book, names)) = game(5) else {
        println!("record: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let d = dir("resume");
    let pins = Pins::current(&names);
    let sink = FileSink::create(&d, &header("g-resume", &s, &names), false)
        .unwrap_or_else(|e| panic!("{e}"));
    s.set_sink(Box::new(sink));
    let mut bots = random4(5);
    drive(&mut s, &mut bots, 60);
    s.concede(2).unwrap_or_else(|e| panic!("{}", e.reason()));
    drive(&mut s, &mut bots, 130);
    let p = record::path(&d, "g-resume");
    let (h, mut r) =
        record::resume(book, names, &pins, &p, false).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(h.game, "g-resume");
    assert_eq!((r.chain(), r.entries()), (s.chain(), s.entries()));
    assert!(r.entries().contains(&Entry::Leave(2)));
    assert_eq!(
        r.tag(),
        s.tag()
    );
    for seat in 0..N as u8 {
        assert_eq!(r.resync(seat), s.resync(seat), "seat {seat}'s view");
    }
    // The resumed game goes on and appends; reading it back gives it again.
    let mut bots = random4(6);
    drive(&mut r, &mut bots, 160);
    let l = record::load(&p).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(l.rows.len(), r.entries().len());
    assert_eq!(l.rows.last().map(|x| x.chain), Some(r.chain()));
    let _ = std::fs::remove_dir_all(&d);
}

/// A torn last line (a crash during a write) is cut off: no seat was told
/// of it. A record whose hash differs from the replay's is held.
#[test]
fn a_torn_tail_is_cut_and_a_diverging_record_is_held() {
    let Some((mut s, book, names)) = game(7) else {
        println!("record: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let d = dir("torn");
    let pins = Pins::current(&names);
    let sink =
        FileSink::create(&d, &header("g-torn", &s, &names), true).unwrap_or_else(|e| panic!("{e}"));
    s.set_sink(Box::new(sink));
    drive(&mut s, &mut random4(7), 40);
    let p = record::path(&d, "g-torn");
    let good = std::fs::read(&p).unwrap_or_else(|e| panic!("{e}"));
    let mut torn = good.clone();
    torn.extend_from_slice(b"{\"a\":3,\"h\":\"00");
    std::fs::write(&p, &torn).unwrap_or_else(|e| panic!("{e}"));
    let (_, r) =
        record::resume(book, names.clone(), &pins, &p, false).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(r.chain(), s.chain());
    assert_eq!(
        std::fs::read(&p).unwrap_or_default(),
        good,
        "the tail is cut"
    );

    let text = String::from_utf8(good).unwrap_or_default();
    let last = text.lines().last().unwrap_or_default().to_string();
    let v = wire::read(&last).unwrap_or_else(|e| panic!("{e}"));
    let h = v.get("h").and_then(wire::Value::str).unwrap_or_default();
    let bad = text.replace(&last, &last.replace(h, "0000000000000001"));
    std::fs::write(&p, bad).unwrap_or_else(|e| panic!("{e}"));
    let e = record::resume(book, names.clone(), &pins, &p, false).err();
    assert!(
        e.as_deref().is_some_and(|e| e.contains("diverged")),
        "{e:?}"
    );
    let mine = pins.engine.clone();
    let other = Pins {
        engine: "0.0.0+aaaaaaaaaaaa".into(),
        ..pins
    };
    std::fs::write(&p, text).unwrap_or_else(|e| panic!("{e}"));
    let e = record::resume(book, names, &other, &p, false).err();
    let said = |e: &str| {
        e.contains("pins differ") && e.contains(&other.engine) && e.contains(&mine)
    };
    assert!(e.as_deref().is_some_and(said), "{e:?}");
    let _ = std::fs::remove_dir_all(&d);
}

/// A record names the build that wrote it, not the workspace version alone, which
/// every build shares; a build given no id says so.
#[test]
fn the_engine_pin_names_the_build() {
    let id = record::build_id();
    assert!(!id.is_empty());
    assert_eq!(id == record::UNPINNED, option_env!("GX_BUILD_ID").is_none_or(str::is_empty));
    let want = format!("{}+{id}", env!("CARGO_PKG_VERSION"));
    assert_eq!(Pins::current(&[]).engine, want);
}

/// Owner order 12-04: a finished record replays with its pins and every
/// entry's hash checked, and ends where the live game ended.
#[test]
fn a_finished_record_replays_to_its_final_hash() {
    let Some((mut s, book, names)) = game(11) else {
        println!("record: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let d = dir("finished");
    let sink = FileSink::create(&d, &header("g-finished", &s, &names), false)
        .unwrap_or_else(|e| panic!("{e}"));
    s.set_sink(Box::new(sink));
    drive(&mut s, &mut random4(11), 20_000);
    let l = record::load(&record::path(&d, "g-finished")).unwrap_or_else(|e| panic!("{e}"));
    let Some(over) = l.over else {
        panic!("the game ended within 20000 decisions")
    };
    println!(
        "record: finished after {} entries, winners {over:#06b}",
        l.rows.len()
    );
    let last = l.rows.last().map_or(0, |r| r.chain);
    let r = record::replay_checked(book, names, &l, usize::MAX).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(r.chain(), last, "the replay ends at the record's last hash");
    assert_eq!(r.chain(), s.chain(), "the same game as the live one");
    assert_eq!(r.winners(), over, "the recorded winners");
    let _ = std::fs::remove_dir_all(&d);
}

/// A recorded hash that differs from the replay's is refused at its entry,
/// naming it (the divergence alarm of `resume`), and the record file is not
/// touched.
#[test]
fn a_changed_hash_is_refused_at_its_entry() {
    let Some((mut s, book, names)) = game(11) else {
        println!("record: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let d = dir("changed");
    let sink = FileSink::create(&d, &header("g-changed", &s, &names), false)
        .unwrap_or_else(|e| panic!("{e}"));
    s.set_sink(Box::new(sink));
    drive(&mut s, &mut random4(11), 6);
    let p = record::path(&d, "g-changed");
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{e}"));
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let row = lines.get_mut(3).unwrap_or_else(|| panic!("line 4"));
    let v = wire::read(row).unwrap_or_else(|e| panic!("{e}"));
    let h = v.get("h").and_then(wire::Value::str).unwrap_or_default();
    let other = if h == "0000000000000001" {
        "0000000000000002"
    } else {
        "0000000000000001"
    };
    *row = row.replace(h, other);
    std::fs::write(&p, lines.join("\n") + "\n").unwrap_or_else(|e| panic!("{e}"));
    let l = record::load(&p).unwrap_or_else(|e| panic!("{e}"));
    assert!(l.rows.len() > 3, "the record has a line 4");
    let e = record::replay_checked(book, names, &l, usize::MAX).err();
    assert!(
        e.as_deref()
            .is_some_and(|e| e.contains("diverged: entry 2")),
        "{e:?}"
    );
    assert_eq!(
        std::fs::read_to_string(&p).unwrap_or_default(),
        lines.join("\n") + "\n",
        "a replay writes nothing"
    );
    let _ = std::fs::remove_dir_all(&d);
}

/// Owner order 12-04: the header's `source` is the member's JSON text,
/// written as it was given and read back the same; absent when `None`, so a
/// record without one keeps its keys.
#[test]
fn the_source_member_round_trips() {
    let Some((s, _, names)) = game(5) else {
        println!("record: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let d = dir("source");
    let mut h = header("g-source", &s, &names);
    h.source = Some(r#"{"kind":"cmdr"}"#.into());
    FileSink::create(&d, &h, false).unwrap_or_else(|e| panic!("{e}"));
    let p = record::path(&d, "g-source");
    let l = record::load(&p).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(l.header.source.as_deref(), Some(r#"{"kind":"cmdr"}"#));
    let first = std::fs::read_to_string(&p)
        .unwrap_or_else(|e| panic!("{e}"))
        .lines()
        .next()
        .unwrap_or_default()
        .to_string();
    let setup = first
        .find("\"setup\":")
        .unwrap_or_else(|| panic!("{first}"));
    let src = first
        .find("\"source\":")
        .unwrap_or_else(|| panic!("{first}"));
    assert!(setup < src, "source follows setup: {first}");
    assert!(
        first.contains(r#""source":{"kind":"cmdr"}"#),
        "the member is the text it was given: {first}"
    );
    let h = header("g-plain", &s, &names);
    FileSink::create(&d, &h, false).unwrap_or_else(|e| panic!("{e}"));
    let p = record::path(&d, "g-plain");
    let first = std::fs::read_to_string(&p)
        .unwrap_or_else(|e| panic!("{e}"))
        .lines()
        .next()
        .unwrap_or_default()
        .to_string();
    assert!(!first.contains("\"source\""), "{first}");
    let l = record::load(&p).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(l.header.source, None);
    // A nested object, and a `}` inside a string: the member's own text.
    let mut h = header("g-nested", &s, &names);
    h.source = Some(r#"{"decks":[["a"],["b","}" ]],"kind":"cmdr"}"#.into());
    FileSink::create(&d, &h, false).unwrap_or_else(|e| panic!("{e}"));
    let l = record::load(&record::path(&d, "g-nested")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        l.header.source.as_deref(),
        Some(r#"{"decks":[["a"],["b","}" ]],"kind":"cmdr"}"#)
    );
    let _ = std::fs::remove_dir_all(&d);
}

/// A prefix replay stops at `upto`: the finished game's first five entries
/// are played and nothing after them.
#[test]
fn a_prefix_replay_stops_at_upto() {
    let Some((mut s, book, names)) = game(11) else {
        println!("record: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let d = dir("prefix");
    let sink = FileSink::create(&d, &header("g-prefix", &s, &names), false)
        .unwrap_or_else(|e| panic!("{e}"));
    s.set_sink(Box::new(sink));
    drive(&mut s, &mut random4(11), 8);
    let p = record::path(&d, "g-prefix");
    let l = record::load(&p).unwrap_or_else(|e| panic!("{e}"));
    assert!(l.rows.len() > 5, "the record has entries past 5");
    let r = record::replay_checked(book, names, &l, 5).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(r.recorded(), 5);
    assert_eq!(r.chain(), l.rows[4].chain);
    let _ = std::fs::remove_dir_all(&d);
}

/// A record replayed under another program (its pin differs: another card
/// release, or another table's deck lists) or under another protocol
/// version is refused before an entry is played.
#[test]
fn a_foreign_program_or_protocol_pin_is_refused() {
    let Some((mut s, book, names)) = game(5) else {
        println!("record: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let d = dir("pins");
    let sink = FileSink::create(&d, &header("g-pins", &s, &names), false)
        .unwrap_or_else(|e| panic!("{e}"));
    s.set_sink(Box::new(sink));
    drive(&mut s, &mut random4(5), 4);
    let p = record::path(&d, "g-pins");
    let l = record::load(&p).unwrap_or_else(|e| panic!("{e}"));
    let mut short = names.clone();
    short.pop();
    let e = record::replay_checked(book, short, &l, usize::MAX).err();
    assert!(
        e.as_deref()
            .is_some_and(|e| e.contains("program pin differs")),
        "{e:?}"
    );
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{e}"));
    let pin = format!("\"protocol\":{}", l.header.pins.protocol);
    let bad = text.replacen(&pin, "\"protocol\":0", 1);
    assert_ne!(bad, text, "the header states the protocol pin");
    std::fs::write(&p, &bad).unwrap_or_else(|e| panic!("{e}"));
    let l = record::load(&p).unwrap_or_else(|e| panic!("{e}"));
    let e = record::replay_checked(book, names, &l, usize::MAX).err();
    assert!(
        e.as_deref()
            .is_some_and(|e| e.contains("protocol pin differs")),
        "{e:?}"
    );
    let _ = std::fs::remove_dir_all(&d);
}

/// A sink that keeps every append's rows in memory.
#[derive(Clone, Default)]
struct Mem(std::sync::Arc<std::sync::Mutex<Vec<Vec<Row>>>>);

impl Mem {
    fn rows(&self) -> Vec<Row> {
        self.0.lock().map(|v| v.concat()).unwrap_or_default()
    }
}

impl Sink for Mem {
    fn append(&mut self, rows: &[Row], _: Option<u8>) -> Result<(), String> {
        self.0
            .lock()
            .map_err(|e| e.to_string())?
            .push(rows.to_vec());
        Ok(())
    }
}

/// Concedes for the first seat from `from` on that is still in the game.
fn concede_one<P: gx_view::ce::part::Program>(s: &mut Session<P>, from: u8) -> Option<u8> {
    (0..N as u8)
        .map(|i| (from + i) % N as u8)
        .find(|&q| s.concede(q).is_ok())
}

/// CR 104.3a, 800.4a; 18 "Crash recovery": concessions at many points of
/// many games (one, two or three seats, at decisions of every kind the
/// games reach, the answering seat's or another's). The engine withdraws
/// every decision of a left seat itself: a concession records exactly one
/// entry and answers nothing (no decision is counted), and no later
/// decision goes to a left seat. A replay of the record reaches the same
/// event hash at every entry, and a resume from the record file equals the
/// live game.
fn concessions_at_many_points(part: u64) {
    let Some(real) = gx_server::real::program().unwrap_or_else(|e| panic!("{e}")) else {
        println!("record: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let book: &'static RealBook = &real.book;
    let names = &real.names;
    let mut kinds = std::collections::BTreeSet::new();
    let mut leaves = 0;
    for k in (0..18u64).filter(|k| k % PARTS as u64 == part) {
        let seed = 13 + k % 4;
        let setup = gx_server::real::setup(real, seed, false);
        let mut s =
            Session::new(book, names.clone(), setup.clone()).unwrap_or_else(|e| panic!("{e}"));
        let mem = Mem::default();
        s.set_sink(Box::new(mem.clone()));
        let mut bots = random4(seed * 31 + k);
        let mut at = k * k + k % 3;
        let mut conceded = 0u8;
        for n in 0..1 + k % 3 {
            drive(&mut s, &mut bots, at);
            let Some(p) = s.posed() else { break };
            kinds.insert(gx_server::session::kind_name(p.decision.kind));
            let from = (p.decision.answerer + (n as u8 + k as u8) % 2) % N as u8;
            let before = (s.decisions(), s.entries().len());
            let Some(who) = concede_one(&mut s, from) else {
                break;
            };
            conceded |= 1u8 << who;
            // CR 104.3a (#433): a concession while another seat's cast or activation is open waits
            // until that mark closes, so it records its leave only when it takes effect.
            let left_now = s.left() & (1u8 << who) != 0;
            assert_eq!(
                (s.decisions(), s.entries().len()),
                (before.0, before.1 + usize::from(left_now)),
                "game {k}: a concession records its leave and nothing else"
            );
            if left_now && let Some(p) = s.posed() {
                assert_ne!(p.decision.answerer, who, "game {k}: a left seat is asked");
            }
            at += 9 + k;
        }
        drive(&mut s, &mut bots, at + 60);
        assert!(
            !matches!(s.state(), State::Posed(_)) || s.left() & conceded == conceded,
            "game {k}: every seat that conceded ({conceded:#06b}) has left ({:#06b}), or the game is over",
            s.left()
        );
        leaves += s
            .entries()
            .iter()
            .filter(|e| matches!(e, Entry::Leave(_)))
            .count();
        let rows = mem.rows();
        assert_eq!(
            rows.iter().map(|r| r.entry).collect::<Vec<_>>(),
            s.entries()
        );
        let r = record::replay(book, names.clone(), setup, &s.entries(), |e, r| {
            let want = rows.get(e).map(|x| x.chain);
            (want == Some(r.chain())).then_some(()).ok_or(format!(
                "game {k}: entry {e}: hash {:x} != {want:x?}",
                r.chain()
            ))
        })
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(r.chain(), s.chain());
        assert_eq!(
            r.tag(),
            s.tag()
        );
    }
    println!("record: part {part}: {leaves} concessions at decision kinds {kinds:?}");
    assert!(
        leaves >= LEAVES_2[part as usize] && kinds.len() >= KINDS_2[part as usize],
        "{leaves} {kinds:?}"
    );
}

#[test]
fn concessions_at_many_points_replay_to_the_same_hash_at_every_entry_part_0_shard_a() {
    concessions_at_many_points(0);
}

#[test]
fn concessions_at_many_points_replay_to_the_same_hash_at_every_entry_part_1_shard_b() {
    concessions_at_many_points(1);
}

#[test]
fn concessions_at_many_points_replay_to_the_same_hash_at_every_entry_part_2_shard_c() {
    concessions_at_many_points(2);
}

struct Failing;

impl Sink for Failing {
    fn append(&mut self, _: &[Row], _: Option<u8>) -> Result<(), String> {
        Err("disk full".into())
    }
}

/// 18 "Write order": an answer whose append fails is undone and no seat
/// is sent anything for it.
#[test]
fn a_failed_append_undoes_the_answer() {
    let Some((mut s, _, _)) = game(3) else {
        println!("record: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    drive(&mut s, &mut random4(3), 5);
    for q in 0..N as u8 {
        s.take_out(q);
    }
    s.set_sink(Box::new(Failing));
    let before = (s.chain(), s.entries(), s.tag());
    let p = s.posed().cloned().unwrap_or_else(|| panic!("posed"));
    let id = p.codes.first().copied().unwrap_or(0);
    let a = gx_server::session::Answer {
        tag: s.tag().unwrap_or(0),
        ids: vec![id],
    };
    let e = s.answer(p.decision.answerer, &a);
    assert_eq!(e, Err(Refusal::Record("disk full".into())));
    assert_eq!(s.concede(1), Err(Refusal::Record("disk full".into())));
    assert_eq!(
        (s.chain(), s.entries(), s.tag()),
        before
    );
    assert!((0..N as u8).all(|q| s.waiting(q) == 0), "nothing was sent");
}
