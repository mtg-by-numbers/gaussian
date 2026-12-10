//! A real flashback card (CR 702.34a, 601.2a, 608.2n), chosen from the pool by
//! its shape, never by name: an instant with no target, no mode and no X
//! whose face has a flashback permission at its own mana cost. It lowers to
//! `Ability::Casting`, compiles to one casting record and, in a four-seat
//! game of real cards with a copy in each seat's graveyard and its cost in
//! each seat's pool, is offered from the graveyard, cast and exiled as it
//! leaves the stack. Armed: zero allocations. Prints counts only. Skips,
//! saying so, when the release is absent.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_core::control::cast;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of, code};
use gx_front::ir::ability::Ability;
use gx_front::ir::casting::{Casting, FlashCost};
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_prog::casting::flag;
use gx_prog::spell::{GENERIC, Timing};
use gx_state::event::{EmitStore, Event, EventKind as K, mana};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::Program;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// The cast-as mode of a flashback cast.
const FLASHBACK: u8 = 8;

/// A card with a flashback permission, at a cost written on it.
fn flashback(l: &Lowered) -> bool {
    l.card
        .abilities
        .iter()
        .any(|a| matches!(a, Ability::Casting(c) if matches!(**c, Casting::Flashback(_))))
}

/// A plain instant of the pool: it compiles, with no target, no mode and
/// no X, so a cast of it needs no decision but the cast.
fn plain_instant(l: &Lowered) -> bool {
    l.card.is(gx_front::ir::filter::CardType::Instant)
        && l.card
            .abilities
            .iter()
            .all(|a| matches!(a, Ability::Spell(_)))
        && gx_compile::layout::compile(&l.card, &Default::default()).is_ok_and(|r| {
            r.timing == Timing::Instant
                && r.targets.is_empty()
                && r.x == 0
                && r.cost.iter().any(|&n| n > 0)
        })
}

/// `cost`'s pips as pool mana: a coloured lane its colour, the rest colourless.
fn pool_of(cost: &[u8; 8]) -> Vec<(u8, u8)> {
    let mut out = Vec::new();
    for (lane, &n) in cost.iter().enumerate() {
        match lane {
            0..=4 if n > 0 => out.push((lane as u8, n)),
            5 | GENERIC if n > 0 => out.push((5, n)),
            _ => {}
        }
    }
    out
}

/// The pool's flashback cards lower; the compile takes a permission at the
/// card's own cost and refuses one at a written cost by name until
/// `cast/total.rs` locks it (`gx_compile::casting::TOTAL_HOOK`).
#[test]
fn a_real_flashback_card_lowers_and_is_counted_at_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("real_casting: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let pool = lower::cached(&rel).expect("the faces decode");
    let all: Vec<&Lowered> = pool.iter().filter(|l| flashback(l)).collect();
    let refused = all
        .iter()
        .filter(|l| {
            gx_compile::layout::compile(&l.card, &Default::default())
                .err()
                .as_deref()
                == Some("engine:flashback cost")
        })
        .count();
    let compiling = all
        .iter()
        .filter(|l| gx_compile::layout::compile(&l.card, &Default::default()).is_ok())
        .count();
    println!(
        "real_casting: lowered flashback cards {}, refused engine:flashback cost {refused}, compiling {compiling}",
        all.len()
    );
    assert!(!all.is_empty(), "the pool has flashback cards that lower");
    assert!(refused + compiling > 0, "each is taken or refused by name");
    if !gx_compile::casting::TOTAL_HOOK {
        assert_eq!(compiling, 0, "no cost is mispriced");
    }
}

/// A real instant of the pool given a flashback permission at its own cost
/// (the one form the compile takes today) is cast from each seat's
/// graveyard, with its cost in the pool, and exiled as it leaves the stack.
#[test]
fn a_real_instant_with_flashback_is_cast_from_a_graveyard_and_exiled() {
    let Some(dir) = ogram::default_dir() else {
        println!("real_casting: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let pool = lower::cached(&rel).expect("the faces decode");
    const INSTANT: &str = "045ece1e-23aa-4122-8726-86b2af4345ba";
    let base = pool
        .iter()
        .find(|l| l.oracle_id == INSTANT)
        .expect("pinned instant lowers");
    assert!(plain_instant(base), "pinned instant compiles");
    let mut card = Lowered {
        oracle_id: base.oracle_id.clone(),
        name: base.name.clone(),
        kinds: base.kinds.clone(),
        card: base.card.clone(),
        ..Default::default()
    };
    card.card
        .abilities
        .push(Ability::Casting(Box::new(Casting::Flashback(
            FlashCost::Printed,
        ))));
    let row = gx_compile::layout::compile(&card.card, &Default::default()).unwrap();
    assert_eq!(
        row.casting.records[0].flags,
        flag::FLASHBACK | flag::PRINTED
    );
    let card = &card;
    let book = RealBook::of(&[card]).expect("the program");
    assert!(book.has_casting());
    assert!(book.casting(1, 0)[0].flashback());
    assert!(book.casting(2, 0).is_empty());

    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    g.set_rng(&Xoshiro256::from_seed(5));
    let deck = [1u16; 40];
    let decks: [&[u16]; 4] = [&deck; 4];
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &book, &mut *x);
    let mut log = ();
    let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let setup = Setup {
        decks: &decks,
        life: 40,
        format: 0,
    };
    game::start_with(&mut cx, &setup, game::Options::DEFAULT).unwrap();
    for s in 0..4u32 {
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::graveyard(s as usize), Pos::Bottom);
        let ev = Event::zone_move(b, 300 + s, to, Cause::Create).with_b(1 | s << 24);
        let o = cx.emit_with(&ev, &[]).unwrap();
        cx.g.slots[usize::from(o.slot)].set_controller(s as u8);
    }

    let funds = pool_of(&row.cost);
    let armed = gx_alloc::check::arm();
    let mut o = step::<J, (), St, StoreRng>(cx.g, cx.d, &mut (), cx.env).unwrap();
    let mut cast_from = None;
    let mut funded = false;
    for _ in 0..400 {
        let Outcome::Decision(dec) = o else { break };
        let mut pick = 0;
        // Every seat holds priority in this step, and its pool lasts until
        // it ends: fund each with the cost once (CR 106.4), then pass, so
        // the next seat's decision lists with the pool.
        if !funded && dec.kind == DecisionKind::Priority {
            funded = true;
            for s in 0..4u8 {
                for &(colour, n) in &funds {
                    let b = cx.batch().unwrap();
                    let key = mana::key(0, colour, mana::GENERIC);
                    let ev = Event::new(K::AddMana, b)
                        .with_seat(s)
                        .with_c(mana::word(key, n));
                    cx.emit_with(&ev, &[]).unwrap();
                }
            }
            o = apply::<J, (), St, StoreRng>(cx.g, cx.d, &mut (), cx.env, dec.tag, 0).unwrap();
            continue;
        }
        if cast_from.is_none() && dec.kind == DecisionKind::Priority {
            let want = code(
                class::CAST,
                cast::operand(300 + u16::from(dec.seat), 0, FLASHBACK),
            );
            if let Some(i) = index_of(&mut cx, &dec, want) {
                pick = i;
                cast_from = Some(300 + u16::from(dec.seat));
            }
        } else if cast_from.is_some() && dec.kind == DecisionKind::Priority {
            // Pass until the stack is empty again.
            let r = cx.g.regions();
            if zone::segment(r.order, r.zones, r.index, zone::stack(4)).is_empty() {
                break;
            }
            pick = pass_index(&mut cx, &dec);
        }
        o = apply::<J, (), St, StoreRng>(cx.g, cx.d, &mut (), cx.env, dec.tag, pick).unwrap();
    }
    assert_eq!(armed.disarm(), 0);
    let slot = cast_from.expect("the card was offered from a graveyard");
    assert_eq!(
        cx.g.slots[usize::from(slot)].zone,
        zone::exile(4),
        "exiled as it left the stack"
    );
}

fn index_of(cx: &mut Ctx<'_, '_, J, (), St, StoreRng>, d: &Decision, want: u32) -> Option<u16> {
    (0..64).find(|&i| nth(cx, d, i) == Some(want))
}

fn nth(cx: &mut Ctx<'_, '_, J, (), St, StoreRng>, d: &Decision, i: u16) -> Option<u32> {
    let f = cx.frame(d.frame).unwrap();
    gx_core::legal::nth(cx, f, d.kind, u32::from(i))
}

fn pass_index(cx: &mut Ctx<'_, '_, J, (), St, StoreRng>, d: &Decision) -> u16 {
    (0..64)
        .find(|&i| nth(cx, d, i).is_some_and(|c| class_of(c) == class::PASS))
        .expect("pass is offered")
}
