//! A bot seat never stalls a table on a mana ability that pays its own
//! cost. An invented artifact has a mana ability that costs `{1}` and does
//! not tap; in a mana window the fixed policy once took the first mana
//! option, that same ability, to pay its own `{1}`. Nesting it again is
//! legal (CR 605.3a) but never ends, and the cast's undo mark filled (a
//! counted capacity stall, 03). Four seats of bots play invented decks
//! holding it to the end over several seeds, with no stall and a winner.
//! Every card here is invented in the IR; no card data is read.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_front::ir::ability::{Ability, Limits};
use gx_front::ir::card::Card;
use gx_front::ir::cost::{Cost, CostPart, ManaCost};
use gx_front::ir::effect::{Body, Effect, Mana};
use gx_front::ir::filter::CardType;
use gx_front::lower::Lowered;
use gx_server::bot::Policy;
use gx_server::session::{N, Session, Setup, State};
use gx_server::wire;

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

/// Plays seed `seed` to the end with `bots`; the session at its end and
/// how many mana windows were answered.
fn play(cost: u8, seed: u64, mut bots: [Policy; N]) -> (Session<RealBook>, u32) {
    let setup = Setup {
        decks: vec![deck(); N],
        commanders: vec![Vec::new(); N],
        life: 20,
        format: 0,
        seed,
        autopay: false,
        ..Default::default()
    };
    let names = vec![String::new(); 3];
    let mut s = Session::new(book(cost), names, setup).unwrap_or_else(|e| panic!("{e}"));
    let mut mana = 0;
    for _ in 0..20_000 {
        let mut ask = None;
        for seat in 0..N as u8 {
            for line in s.take_out(seat) {
                let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                if wire::kind(&v) == "decision" {
                    ask = Some((seat, wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"))));
                }
            }
        }
        let Some((seat, a)) = ask else { break };
        if a.options.iter().any(|o| o.act == "mana") {
            mana += 1;
        }
        let answer = bots[usize::from(seat)].choose(&a);
        if let Err(e) = s.answer(seat, &answer) {
            panic!("seed {seed}: seat {seat} refused: {}", e.reason());
        }
    }
    (s, mana)
}

fn check(name: &str, cost: u8, seed: u64, bots: [Policy; N]) {
    let (s, mana) = play(cost, seed, bots);
    match s.state() {
        State::Over => {}
        State::Halt(e) => panic!("{name} seed {seed}: halted: {e}"),
        State::Posed(_) => panic!(
            "{name} cost {cost} seed {seed}: still playing after {} decisions",
            s.decisions()
        ),
    }
    println!(
        "bot_mana: {name} cost={cost} seed={seed} winners={} decisions={} mana_windows={mana}",
        s.winners(),
        s.decisions()
    );
    assert_ne!(s.winners(), 0, "{name} seed {seed}: a winner");
    assert!(mana > 0, "{name} seed {seed}: a mana window was posed");
}

/// The fixed policy ends every seed's game: it never pays the costed mana
/// ability's cost with that same ability (CR 605.3a). Cost 1 adds as much
/// as it costs; cost 2 loses a mana each use and several artifacts are
/// listed in one window: the window offers `abandon`, and the policy takes
/// it and casts nothing more that turn (CR 601.2h). Without that, cast,
/// rollback and recast repeat for ever (seed 1 never ends).
#[test]
fn fixed_bots_never_loop_a_mana_ability_on_its_own_cost() {
    for cost in [1, 2] {
        for seed in 1..=6 {
            check(
                "fixed",
                cost,
                seed,
                core::array::from_fn(|_| Policy::fixed()),
            );
        }
    }
}

/// The random policy ends the same seeds' games.
#[test]
fn random_bots_end_the_same_games() {
    for cost in [1, 2] {
        for seed in 1..=6 {
            check(
                "random",
                cost,
                seed,
                core::array::from_fn(|i| Policy::random(seed, i as u8)),
            );
        }
    }
}
