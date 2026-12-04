//! A native bot seat (`native-<name>`, a `gx_policy` baseline answering from
//! its seat view) plays the game the wire bot plays: four wire `fixed`
//! seats and four `native-fixed` seats give the same event chain, the same
//! decision count and the same winners on every seed, over the invented
//! mana tables of `bot_mana.rs` and the four real Commander decks (the
//! release of real cards must be present: a missing one fails the test).
//! `native-random` ends every seed's game on the same tables. A clairvoyant
//! seat stays refused at a table, native or not. Every invented card here is
//! built in the IR.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_front::ir::ability::{Ability, Limits};
use gx_front::ir::card::Card;
use gx_front::ir::cost::{Cost, CostPart, ManaCost};
use gx_front::ir::effect::{Body, Effect, Mana};
use gx_front::ir::filter::CardType;
use gx_front::lower::Lowered;
use gx_policy::registry::{self, Baseline};
use gx_server::bot::Policy;
use gx_server::host::{Caps, Host, Native};
use gx_server::session::{N, Session, Setup, State};
use gx_server::{table, wire};

fn generic(n: u8) -> ManaCost {
    ManaCost {
        generic: n,
        ..ManaCost::default()
    }
}

fn add_black(cost: Vec<CostPart>) -> Ability {
    Ability::Activated {
        cost: Cost { parts: cost },
        limits: Limits::default(),
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::AddMana(vec![(Mana::B, 1)])],
        },
    }
}

fn invented(id: &str, card: Card) -> Lowered {
    Lowered {
        oracle_id: id.to_owned(),
        name: String::new(),
        kinds: Default::default(),
        card,
        ..Default::default()
    }
}

/// Card ids: 1 a land (`{T}`: add one), 2 a vanilla 2/2 for `cost + 1`
/// generic, 3 an artifact for `{1}` with a non-tapping `{cost}`: add one.
fn book(cost: u8) -> RealBook {
    let land = invented(
        "invented-land",
        Card {
            types: vec![CardType::Land],
            abilities: vec![add_black(vec![CostPart::Tap])],
            ..Card::default()
        },
    );
    let bear = invented(
        "invented-creature",
        Card {
            types: vec![CardType::Creature],
            cost: Some(generic(cost + 1)),
            pt: Some((2, 2)),
            ..Card::default()
        },
    );
    let loop_ = invented(
        "invented-filter",
        Card {
            types: vec![CardType::Artifact],
            cost: Some(generic(1)),
            abilities: vec![add_black(vec![CostPart::Mana(generic(cost))])],
            ..Card::default()
        },
    );
    RealBook::of(&[&land, &bear, &loop_]).unwrap_or_else(|e| panic!("{e}"))
}

/// Forty cards: lands and spells alternating, an artifact every fourth.
fn deck() -> Vec<u16> {
    (0..40u16)
        .map(|i| match i % 4 {
            0 | 2 => 1,
            1 => 3,
            _ => 2,
        })
        .collect()
}

/// What a finished game left for the comparison.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    chain: u64,
    decisions: u64,
    winners: u8,
}

fn finish<P: gx_view::ce::part::Program>(what: &str, s: &Session<P>) -> Outcome {
    match s.state() {
        State::Over => {}
        State::Halt(e) => panic!("{what}: halted: {e}"),
        State::Posed(_) => panic!("{what}: still playing after {} decisions", s.decisions()),
    }
    Outcome {
        chain: s.chain(),
        decisions: s.decisions(),
        winners: s.winners(),
    }
}

const LIMIT: u32 = 600_000;

/// Plays `s` to the end with the wire bots: each decision line is read,
/// answered by the seat's `bot::Policy`.
fn wire_game<P: gx_view::ce::part::Program>(what: &str, s: &mut Session<P>, mut bots: [Policy; N]) {
    for _ in 0..LIMIT {
        let mut ask = None;
        for seat in 0..N as u8 {
            for line in s.take_out(seat) {
                let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                if wire::kind(&v) == "decision" {
                    ask = Some((seat, wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"))));
                }
            }
        }
        let Some((seat, a)) = ask else { return };
        let answer = bots[usize::from(seat)].choose(&a);
        if let Err(e) = s.answer(seat, &answer) {
            panic!("{what}: seat {seat} refused: {}", e.reason());
        }
    }
    panic!("{what}: no end in {LIMIT} decisions");
}

/// Plays `s` to the end with native seats: no wire line is read.
fn native_game<P: gx_view::ce::part::Program>(what: &str, s: &mut Session<P>, name: &str) {
    let seed = s.setup().seed;
    let mut pols: [Baseline; N] = core::array::from_fn(|i| {
        let mut b = registry::baseline(name).expect("registered");
        gx_policy::Policy::reset(&mut b, seed, i as u8);
        b
    });
    for _ in 0..LIMIT {
        let Some(seat) = s.posed().map(|p| p.decision.answerer) else {
            return;
        };
        let a = s
            .native_choose(seat, &mut pols[usize::from(seat)])
            .unwrap_or_else(|| panic!("{what}: no native answer for seat {seat}"));
        if let Err(e) = s.answer(seat, &a) {
            panic!("{what}: seat {seat} refused: {}", e.reason());
        }
    }
    panic!("{what}: no end in {LIMIT} decisions");
}

fn invented_setup(seed: u64, autopay: bool) -> Setup {
    Setup {
        decks: vec![deck(); N],
        commanders: vec![Vec::new(); N],
        life: 20,
        format: 0,
        seed,
        autopay,
        ..Default::default()
    }
}

fn table_of(cost: u8, seed: u64, autopay: bool) -> Session<RealBook> {
    let names = vec![String::new(); 3];
    Session::new(book(cost), names, invented_setup(seed, autopay)).unwrap_or_else(|e| panic!("{e}"))
}

/// Row of the equivalence table.
fn row(table: &str, seed: u64, wire: &Outcome, native: &Outcome) {
    println!(
        "policy_native: {table} seed={seed} chain_equal={} decisions={}/{} winners={:#06b}/{:#06b}",
        wire.chain == native.chain,
        wire.decisions,
        native.decisions,
        wire.winners,
        native.winners
    );
    assert_eq!(
        wire, native,
        "{table} seed {seed}: wire fixed vs native-fixed"
    );
    assert_ne!(wire.winners, 0, "{table} seed {seed}: a winner");
}

fn equal_invented(cost: u8, seeds: std::ops::RangeInclusive<u64>) {
    for seed in seeds {
        let mut w = table_of(cost, seed, false);
        wire_game(
            "wire fixed",
            &mut w,
            core::array::from_fn(|_| Policy::fixed()),
        );
        let mut n = table_of(cost, seed, false);
        native_game("native-fixed", &mut n, "fixed");
        let t = format!("invented cost {cost}");
        row(&t, seed, &finish(&t, &w), &finish(&t, &n));
    }
}

#[test]
fn native_fixed_equals_wire_fixed_cost_1_seeds_1_to_3() {
    equal_invented(1, 1..=3);
}

#[test]
fn native_fixed_equals_wire_fixed_cost_1_seeds_4_to_6() {
    equal_invented(1, 4..=6);
}

#[test]
fn native_fixed_equals_wire_fixed_cost_2_seeds_1_to_3() {
    equal_invented(2, 1..=3);
}

#[test]
fn native_fixed_equals_wire_fixed_cost_2_seeds_4_to_6() {
    equal_invented(2, 4..=6);
}

fn commander(seed: u64) -> Session<&'static RealBook> {
    let r = match gx_server::real::commander() {
        Ok(Some(r)) => r,
        Ok(None) => panic!(
            "the real Commander decks are absent, so no game was played: {}",
            gx_front::ogram::ABSENT
        ),
        Err(e) => panic!("{e}"),
    };
    let setup = gx_server::real::commander_setup(r, seed);
    Session::new(&r.book, r.names.clone(), setup).unwrap_or_else(|e| panic!("{e}"))
}

fn equal_commander(seeds: std::ops::RangeInclusive<u64>) {
    for seed in seeds {
        let mut w = commander(seed);
        let mut n = commander(seed);
        wire_game(
            "wire fixed",
            &mut w,
            core::array::from_fn(|_| Policy::fixed()),
        );
        native_game("native-fixed", &mut n, "fixed");
        row(
            "commander",
            seed,
            &finish("wire", &w),
            &finish("native", &n),
        );
    }
}

#[test]
fn native_fixed_equals_wire_fixed_commander_seeds_1_to_3() {
    equal_commander(1..=3);
}

#[test]
fn native_fixed_equals_wire_fixed_commander_seeds_4_to_6() {
    equal_commander(4..=6);
}

/// `native-random` ends every seed's game: invented tables with automatic
/// payment (the policy pays for no spell itself, `Info::needs_autopay`).
fn random_invented(cost: u8, seeds: std::ops::RangeInclusive<u64>) {
    for seed in seeds {
        let mut s = table_of(cost, seed, true);
        native_game("native-random", &mut s, "random");
        let r = finish("native-random", &s);
        println!(
            "policy_native: native-random cost={cost} seed={seed} winners={} decisions={}",
            r.winners, r.decisions
        );
        assert_ne!(r.winners, 0, "cost {cost} seed {seed}: a winner");
    }
}

#[test]
fn native_random_ends_invented_cost_1() {
    random_invented(1, 1..=6);
}

#[test]
fn native_random_ends_invented_cost_2() {
    random_invented(2, 1..=6);
}

#[test]
fn native_random_ends_commander_seeds() {
    for seed in 1..=6 {
        let mut s = commander(seed);
        native_game("native-random", &mut s, "random");
        let r = finish("native-random", &s);
        println!(
            "policy_native: native-random commander seed={seed} winners={:#06b} decisions={}",
            r.winners, r.decisions
        );
        assert_ne!(r.winners, 0, "seed {seed}: a winner");
    }
}

#[test]
fn every_registered_name_is_a_native_kind() {
    for name in registry::names() {
        let kind = format!("native-{name}");
        assert!(table::kind_ok(&kind), "{kind}");
        assert!(matches!(
            Policy::named(&kind, 1, 0),
            Some(Policy::Native(_))
        ));
    }
    assert!(Policy::named("native-nope", 1, 0).is_none());
    assert!(!table::kind_ok("native-nope"));
    assert!(matches!(
        Policy::named("fixed", 1, 0),
        Some(Policy::Fixed(_))
    ));
    assert!(matches!(
        Policy::named("random", 1, 0),
        Some(Policy::Random(_))
    ));
}

/// The host runs a native seat through `Host::native_step`: four
/// `native-fixed` seats end the game the session-level run ends.
#[test]
fn the_host_steps_native_seats_to_the_end() {
    let mut want = table_of(1, 3, false);
    native_game("session", &mut want, "fixed");
    let want = finish("session", &want);
    let mut host: Host<RealBook> = Host::default();
    let tokens: [String; N] = core::array::from_fn(|i| format!("t{i}"));
    let k = host.add("gnative", table_of(1, 3, false), tokens);
    let mut pols: [Baseline; N] = core::array::from_fn(|i| {
        let mut b = registry::baseline("fixed").expect("registered");
        gx_policy::Policy::reset(&mut b, 3, i as u8);
        b
    });
    let mut done = [false; N];
    for _ in 0..LIMIT {
        for seat in 0..N {
            if !done[seat] {
                done[seat] = host.native_step(k, seat as u8, &mut pols[seat]) == Native::Done;
            }
        }
        if done.iter().all(|&d| d) {
            break;
        }
    }
    let s = host.games[&k].session.as_ref().expect("session");
    assert_eq!(finish("host", s), want);
    assert_eq!(host.caps.answers, Caps::DEFAULT.answers);
}

fn create(kinds: [&str; 4]) -> Result<table::Create, String> {
    let seats: Vec<String> = kinds.iter().map(|k| format!("\"{k}\"")).collect();
    let line = format!(
        "{{\"t\":\"create\",\"v\":1,\"format\":0,\"seats\":[{}]}}",
        seats.join(",")
    );
    table::read_create(&wire::read(&line)?)
}

/// A clairvoyant seat is refused at table build, plain or named behind
/// `native-`; no policy of that name exists to seat; the masked native kinds
/// are accepted.
#[test]
fn a_native_clairvoyant_seat_is_refused_at_table_build() {
    for kind in [
        "native-clairvoyant",
        "native-clairvoyant-fixed",
        "clairvoyant",
    ] {
        let e = create(["human", "native-fixed", kind, "random"]).expect_err(kind);
        assert!(e.contains("clairvoyant seat is refused"), "{kind}: {e}");
        assert!(Policy::named(kind, 1, 2).is_none(), "{kind}");
    }
    let ok = create(["human", "native-fixed", "native-random", "fixed"]).expect("accepted");
    assert_eq!(ok.seats[1], "native-fixed");
}

/// A finished four-seat game hosted as `id`, its seats of `kinds`.
fn finished_game(
    host: &mut Host<RealBook>,
    id: &str,
    kinds: [&str; N],
    seed: u64,
) -> gx_server::host::Key {
    let mut s = table_of(1, seed, false);
    native_game("finished", &mut s, "fixed");
    finish("finished", &s);
    let tokens: [String; N] = core::array::from_fn(|i| format!("t{i}"));
    let k = host.add(id, s, tokens);
    host.games.get_mut(&k).expect("held").kinds = core::array::from_fn(|i| kinds[i].to_string());
    k
}

/// A finished game whose only joined seats are bots is freed: a `native-*`
/// seat is not a person, whatever `join_bot` marked.
#[test]
fn reap_frees_a_finished_game_whose_bot_seats_joined() {
    let mut host: Host<RealBook> = Host::default();
    let kinds = ["human", "native-fixed", "native-fixed", "native-fixed"];
    let k = finished_game(&mut host, "gbots", kinds, 3);
    for seat in 1..N as u8 {
        host.join_bot(k, seat);
    }
    // [expect] origin/main: 0, the game still held (the joined native seats
    // read as people), so it holds a `Caps::games` slot forever.
    assert_eq!(host.reap(), 1, "a finished all-bot game is reaped");
    assert!(!host.has(k), "the finished all-bot game is freed");
}

/// A finished game with a joined human seat is kept: reaping did not start
/// freeing live games.
#[test]
fn reap_keeps_a_finished_game_while_a_person_is_seated() {
    let mut host: Host<RealBook> = Host::default();
    let kinds = ["human", "native-fixed", "native-fixed", "native-fixed"];
    let k = finished_game(&mut host, "ghumans", kinds, 3);
    for seat in 0..N as u8 {
        host.join_bot(k, seat);
    }
    assert_eq!(
        host.reap(),
        0,
        "a person's finished game waits for its seat"
    );
    assert!(host.has(k), "the finished game with a person is kept");
}

/// A refused native answer (the `Caps::answers` limit) frees the game, so
/// every other native seat's loop ends instead of waiting on a posed game
/// nobody can answer.
#[test]
fn a_cap_refusal_frees_the_game_and_every_native_seat_ends() {
    let seed = 3;
    let mut host: Host<RealBook> = Host::default();
    host.caps = Caps {
        answers: 1,
        ..Caps::DEFAULT
    };
    let tokens: [String; N] = core::array::from_fn(|i| format!("t{i}"));
    let k = host.add("gcap", table_of(1, seed, false), tokens);
    host.games.get_mut(&k).expect("held").kinds =
        core::array::from_fn(|_| "native-fixed".to_string());
    for seat in 0..N as u8 {
        host.join_bot(k, seat);
    }
    let host = std::sync::Mutex::new(host);
    // One loop per seat, as `native_loop` runs it. Bounded: a seat left in
    // `Wait` (a leak) fails the test rather than hanging it; a `Wait` yields
    // so the seat whose decision it is gets to answer.
    let done = std::thread::scope(|scope| {
        let handles: [std::thread::ScopedJoinHandle<'_, bool>; N] = core::array::from_fn(|seat| {
            let host = &host;
            scope.spawn(move || {
                let mut b = registry::baseline("fixed").expect("registered");
                gx_policy::Policy::reset(&mut b, seed, seat as u8);
                for _ in 0..100_000 {
                    let step = host
                        .lock()
                        .expect("host")
                        .native_step(k, seat as u8, &mut b);
                    match step {
                        Native::Done => return true,
                        Native::Wait => std::thread::yield_now(),
                        Native::Answered => {}
                    }
                }
                false
            })
        });
        handles.map(|h| h.join().expect("seat loop"))
    });
    let host = host.into_inner().expect("host");
    // [expect] origin/main: seats that did not answer stay in `Wait` with
    // the game still posed, so not all end and the game stays held.
    assert!(
        done.iter().all(|&d| d),
        "every native seat's loop ends: {done:?}"
    );
    assert!(!host.has(k), "the refused game is freed");
}
