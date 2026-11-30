//! The toss winner chooses who starts (CR 103.1) and a table with a fixed
//! deal (W11, issues 688 and 689), over the Commander lobby of the real
//! card release. Skips, saying so, without the release.

gx_alloc::install!();

use std::path::PathBuf;

use gx_bench::real::RealBook;
use gx_server::bot::Policy;
use gx_server::host::{Caps, Host};
use gx_server::session::{Answer, N, Session};
use gx_server::wire::{self, Value};

type H = Host<&'static RealBook>;

struct Rig {
    names: Vec<String>,
    decks: Vec<Vec<u16>>,
}

fn rig(seed: u64, records: Option<PathBuf>) -> Option<(H, Rig)> {
    let Some(r) = gx_server::real::commander().unwrap_or_else(|e| panic!("{e}")) else {
        println!("w11_deal: SKIP: {}", gx_front::ogram::ABSENT);
        return None;
    };
    let mut lobby = gx_server::real::commander_lobby(r, records, false);
    lobby.seed = Box::new(move || Ok(seed));
    let rig = Rig {
        names: lobby.names.clone(),
        decks: lobby.bot_decks.clone(),
    };
    Some((Host::with_lobby(lobby, Caps::DEFAULT), rig))
}

fn dir(name: &str) -> PathBuf {
    let base = option_env!("CARGO_TARGET_TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let d = base.join(format!("gx-w11-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap_or_else(|e| panic!("{e}"));
    d
}

const SEATS: &str = r#""seats":["fixed","fixed","fixed","fixed"]"#;

fn create_line(extra: &str) -> String {
    format!(r#"{{"t":"create","v":1,"format":0,{extra}{SEATS}}}"#)
}

fn deal_json(r: &Rig, toss: u8, reorder: impl Fn(&[u16]) -> Vec<u16>) -> String {
    let libs: Vec<String> = r
        .decks
        .iter()
        .map(|d| {
            let names: Vec<String> = reorder(d)
                .iter()
                .map(|&c| format!("{:?}", r.names[usize::from(c) - 1]))
                .collect();
            format!("[{}]", names.join(","))
        })
        .collect();
    format!(
        r#""deal":{{"seed":7,"toss":{toss},"libraries":[{}]}},"#,
        libs.join(",")
    )
}

fn reversed(d: &[u16]) -> Vec<u16> {
    d.iter().rev().copied().collect()
}

fn session(h: &mut H) -> &mut Session<&'static RealBook> {
    h.games
        .values_mut()
        .next()
        .and_then(|g| g.session.as_mut())
        .unwrap_or_else(|| panic!("a started session"))
}

fn ask_of(s: &mut Session<&'static RealBook>) -> wire::Ask {
    let seat = s.posed().map(|p| p.decision.answerer).expect("a decision");
    let line = s
        .resync(seat)
        .into_iter()
        .find(|l| l.contains(r#""t":"decision""#))
        .expect("the decision line");
    wire::read_ask(&wire::read(&line).unwrap_or_else(|e| panic!("{e}")))
        .unwrap_or_else(|e| panic!("{e}"))
}

/// Answers the posed decision with the fixed policy.
fn play_one(s: &mut Session<&'static RealBook>) {
    let a = ask_of(s);
    let ans = Policy::fixed().choose(&a);
    s.answer(a.seat, &ans)
        .unwrap_or_else(|e| panic!("{}", e.reason()));
}

/// Each seat's opening hand, by card id, from its own view.
fn hands(s: &mut Session<&'static RealBook>) -> Vec<Vec<u16>> {
    (0..N as u8)
        .map(|seat| {
            let line = s
                .resync(seat)
                .into_iter()
                .find(|l| l.contains(r#""t":"view""#))
                .expect("a view");
            let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
            let zones = v
                .get("view")
                .and_then(|x| x.get("zones"))
                .and_then(Value::arr);
            let hand = zones
                .and_then(|z| {
                    z.iter()
                        .find(|z| z.get("z").and_then(Value::str) == Some("hand"))
                })
                .and_then(|z| z.get("objs"))
                .and_then(Value::arr)
                .unwrap_or_default();
            hand.iter()
                .map(|o| wire::int(o, "card").unwrap_or(0) as u16)
                .collect()
        })
        .collect()
}

fn hand_sizes(s: &mut Session<&'static RealBook>) -> Vec<usize> {
    hands(s).iter().map(Vec::len).collect()
}

/// CR 103.1: by default the toss winner is posed one `Choose` over the four
/// seats before any hand is dealt (CR 103.5); answering seat 2 makes seat 2
/// the active seat on turn 1.
#[test]
fn the_toss_winner_chooses_who_starts() {
    let Some((mut h, _)) = rig(42, None) else {
        return;
    };
    h.create(&create_line("")).unwrap_or_else(|e| panic!("{e}"));
    let s = session(&mut h);
    assert_eq!(
        hand_sizes(s),
        vec![0; 4],
        "nothing is dealt before the choice"
    );
    let a = ask_of(s);
    assert_eq!(a.kind, "choose");
    let toss = a.seat;
    let seats: Vec<i64> = a.options.iter().filter_map(|o| o.n).collect();
    assert_eq!(seats, vec![0, 1, 2, 3], "every seat is listed");
    let pick = a
        .options
        .iter()
        .find(|o| o.n == Some(2))
        .expect("seat 2")
        .id;
    s.answer(
        toss,
        &Answer {
            tag: a.tag,
            ids: vec![pick],
        },
    )
    .unwrap_or_else(|e| panic!("{}", e.reason()));
    for _ in 0..16 {
        if ask_of(s).kind == "priority" {
            break;
        }
        play_one(s);
    }
    let a = ask_of(s);
    assert_eq!((a.kind.as_str(), a.active, a.turn), ("priority", 2, 1));
}

/// `start_choice: false` keeps today's draw: the stream is the one of a
/// session started straight from the same setup.
#[test]
fn without_start_choice_the_stream_is_todays() {
    let Some((mut h, _)) = rig(42, None) else {
        return;
    };
    h.create(&create_line(r#""start_choice":false,"autopay":true,"#))
        .unwrap_or_else(|e| panic!("{e}"));
    let r = gx_server::real::commander().unwrap().unwrap();
    let mut direct = Session::new(
        &r.book,
        r.names.clone(),
        gx_server::real::commander_setup(r, 42),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let s = session(&mut h);
    assert!(s.setup().deal.is_none() && !s.setup().start_choice);
    assert_eq!(s.chain(), direct.chain());
    assert_eq!(ask_of(s).kind, "mulligan", "the hands are dealt");
    for _ in 0..40 {
        play_one(s);
        play_one(&mut direct);
        assert_eq!(s.chain(), direct.chain());
    }
}

/// CR 103.5, 103.1: a dealt table: each opening hand is the first seven
/// names of its library, the toss winner is `toss`, and the record replays
/// and verifies; the same deal makes the same stream whatever the table's
/// own seed.
#[test]
fn a_dealt_table_draws_what_it_was_given_and_replays() {
    let records = dir("dealt");
    let Some((mut h, r)) = rig(42, Some(records.clone())) else {
        return;
    };
    let line = create_line(&format!(
        r#""start_choice":false,{}"#,
        deal_json(&r, 3, reversed)
    ));
    let out = h.create(&line).unwrap_or_else(|e| panic!("{e}"));
    let id = wire::read(&out)
        .ok()
        .and_then(|v| v.get("game").and_then(Value::str).map(String::from))
        .expect("a game id");
    let s = session(&mut h);
    for (seat, hand) in hands(s).iter().enumerate() {
        let want: Vec<u16> = reversed(&r.decks[seat]).into_iter().take(7).collect();
        assert_eq!(hand, &want, "seat {seat}'s opening hand");
    }
    // Without a choice the toss winner starts: seat 3 is asked first.
    assert_eq!(ask_of(s).seat, 3, "the toss winner decides first");
    for _ in 0..60 {
        play_one(s);
    }
    let live = s.chain();
    let export = s.export();
    // The record resumes by replay, every entry's hash verified.
    let (mut h2, _) = rig(42, Some(records)).expect("release");
    let k = h2.resume(&id).unwrap_or_else(|e| panic!("{e}"));
    let resumed = h2
        .games
        .get_mut(&k)
        .and_then(|g| g.session.as_mut())
        .expect("session");
    assert_eq!(resumed.chain(), live);
    // The export line replays to the same chain.
    let rp = gx_server::real::commander().unwrap().unwrap();
    let again =
        Session::replay(&rp.book, rp.names.clone(), &export).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(again.chain(), live);
    // Another table with the same deal and another seed: the same stream.
    let (mut h3, _) = rig(99, None).expect("release");
    h3.create(&line).unwrap_or_else(|e| panic!("{e}"));
    let s3 = session(&mut h3);
    for _ in 0..60 {
        play_one(s3);
    }
    assert_eq!(s3.chain(), live, "the deal fixes the stream");
}

/// A dealt table with the choice: the toss winner `toss` chooses (CR 103.1).
#[test]
fn a_dealt_table_poses_the_toss_winner_the_choice() {
    let Some((mut h, r)) = rig(42, None) else {
        return;
    };
    h.create(&create_line(&deal_json(&r, 1, reversed)))
        .unwrap_or_else(|e| panic!("{e}"));
    let a = ask_of(session(&mut h));
    assert_eq!((a.kind.as_str(), a.seat), ("choose", 1));
}

/// A library that is not the seat's deck less its commanders is refused
/// with the seat and the first card that does not match; nothing is held.
#[test]
fn a_library_that_is_not_the_deck_is_refused() {
    let Some((mut h, r)) = rig(42, None) else {
        return;
    };
    let foreign = *r.decks[0]
        .iter()
        .find(|c| !r.decks[1].contains(c))
        .expect("a card seat 1 lacks");
    let line = create_line(&deal_json(&r, 0, |d| {
        let mut v = d.to_vec();
        if d == r.decks[1].as_slice() {
            v[0] = foreign;
        }
        v
    }));
    let e = h.create(&line).expect_err("refused");
    assert!(e.contains("seat 1"), "{e}");
    assert!(e.contains(&r.names[usize::from(foreign) - 1]), "{e}");
    assert!(h.games.is_empty(), "no table is held");
    // An unknown name is refused with its seat.
    let bad = create_line(r#""deal":{"seed":1,"toss":0,"libraries":[[],["no such card"],[],[]]},"#);
    let e = h.create(&bad).expect_err("refused");
    assert!(e.contains("seat 1") && e.contains("no such card"), "{e}");
}

/// Issue 719: a deal seed from 2^63 to 2^64 - 1 creates a table, the record
/// keeps it, and the record resumes with every hash verified; -1 and 1.5
/// are refused naming the seed.
#[test]
fn a_deal_seed_above_i64_is_kept_and_replays() {
    for seed in [u64::MAX, 1 << 63] {
        let records = dir(&format!("seed-{seed}"));
        let Some((mut h, r)) = rig(42, Some(records.clone())) else {
            return;
        };
        let deal = deal_json(&r, 1, reversed).replace(r#""seed":7"#, &format!(r#""seed":{seed}"#));
        let line = create_line(&format!(r#""start_choice":false,{deal}"#));
        let out = h.create(&line).unwrap_or_else(|e| panic!("{seed}: {e}"));
        let id = wire::read(&out)
            .ok()
            .and_then(|v| v.get("game").and_then(Value::str).map(String::from))
            .expect("a game id");
        let s = session(&mut h);
        assert_eq!(s.setup().deal.as_ref().map(|d| d.seed), Some(seed));
        for _ in 0..20 {
            play_one(s);
        }
        let live = s.chain();
        let export = s.export();
        assert!(export.contains(&format!(r#""seed":{seed},"#)), "{export}");
        let rp = gx_server::real::commander().unwrap().unwrap();
        let again =
            Session::replay(&rp.book, rp.names.clone(), &export).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(again.chain(), live);
        let (mut h2, _) = rig(42, Some(records)).expect("release");
        let k = h2.resume(&id).unwrap_or_else(|e| panic!("{e}"));
        let resumed = h2.games.get_mut(&k).and_then(|g| g.session.as_mut());
        assert_eq!(resumed.expect("session").chain(), live);
    }
    let Some((mut h, r)) = rig(42, None) else {
        return;
    };
    for bad in ["-1", "1.5"] {
        let deal = deal_json(&r, 1, reversed).replace(r#""seed":7"#, &format!(r#""seed":{bad}"#));
        let e = h.create(&create_line(&deal)).expect_err(bad);
        assert!(e.contains("seed"), "{bad}: {e}");
    }
    assert!(h.games.is_empty());
}
