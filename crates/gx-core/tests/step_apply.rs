//! `step()` and `apply()` over the `Game` frame: deal, mulligan decisions,
//! the hand-off to the first turn, refusal of stale and out-of-range
//! answers, and rollback of a caller's `Undo` mark to a byte-equal store
//! (docs/hld/04-control-stack.md "Algorithms", "Invariants"; D2, D6, D7;
//! CR 103.1, 103.3, 103.5, 103.8, 734.1).

gx_alloc::install!();

use gx_core::control::{Env, StoreRng};
use gx_view::derive::NoProgram;

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, DecisionKind, FrameKind, Outcome, StepError, apply, control_generation, step,
};
use gx_core::legal::{self, class, class_of};
use gx_state::event::{open_mark, rollback};
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone;

type St = n4::Store;
type Dv = n4::Derived;

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

const DECK: [u16; 20] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20,
];

/// A four-seat game started with 20-card decks, before the first `step`.
fn started<J: Journal>(seed: u64) -> (Box<St>, Box<Dv>, Box<Scratch>) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(seed));
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
    let armed = gx_alloc::check::arm();
    {
        let mut log = ();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *x);
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 40,
                format: 0,
            },
        )
        .unwrap();
    }
    assert_eq!(armed.disarm(), 0);
    (g, d, x)
}

fn decision(o: Outcome) -> gx_core::control::Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected a decision, got {other:?}"),
    }
}

/// Deal and four keeps: each seat holds seven, life is 40, the starting
/// seat decides first, and `step` hands off to the first turn: untap gives
/// no priority, so the starting seat holds priority in its upkeep (CR
/// 502.4, 503.1), with `Game`, `Turn`, `Step` and `Priority` on the stack.
#[test]
fn deal_then_keep_hands_off_to_the_first_turn() {
    gx_alloc::alone!();
    let _s = serial();
    let (mut g, mut d, mut x) = started::<NoJournal>(7);
    let armed = gx_alloc::check::arm();
    let mut o = step::<NoJournal, (), St, StoreRng>(
        &mut g,
        &mut d,
        &mut (),
        &mut Env::new(&mut StoreRng, &NoProgram, &mut *x),
    )
    .unwrap();
    let first = decision(o);
    let start = first.seat;
    let mut seen = 0;
    while let Outcome::Decision(dec) = o {
        if dec.kind == DecisionKind::Priority {
            break;
        }
        assert_eq!(dec.kind, DecisionKind::Mulligan);
        assert_eq!(dec.seat as usize, (start as usize + seen) % 4);
        assert_eq!(dec.count, 2);
        assert_eq!(class_of(x.legal[0]), class::KEEP);
        o = apply::<NoJournal, (), St, StoreRng>(
            &mut g,
            &mut d,
            &mut (),
            &mut Env::new(&mut StoreRng, &NoProgram, &mut *x),
            dec.tag,
            0,
        )
        .unwrap();
        seen += 1;
    }
    assert_eq!(armed.disarm(), 0);
    assert_eq!(seen, 4);
    let prio = decision(o);
    assert_eq!(prio.kind, DecisionKind::Priority);
    assert_eq!(prio.seat, start);
    for s in 0..4 {
        assert_eq!(g.zone_slots(zone::hand(s)).len(), 7);
        assert_eq!(g.zone_slots(zone::library(s)).len(), 13);
        assert_eq!(g.seats[s].life, 40);
    }
    // Game at the bottom, the first Turn frame above it: turn 1, starting seat.
    assert_eq!(g.control.depth, 4);
    let t = gx_core::control::frame_size(FrameKind::Game, 0, 0);
    assert_eq!(g.frames[t], FrameKind::Turn as u8);
    assert_eq!(
        u32::from_le_bytes(g.frames[t + 8..t + 12].try_into().unwrap()),
        1
    );
    assert_eq!(g.frames[t + 12], start);
}

/// A pending decision is idempotent under `step`; a wrong tag and an index
/// at the count are refused and change nothing.
#[test]
fn stale_and_out_of_range_answers_are_refused() {
    gx_alloc::alone!();
    let _s = serial();
    let (mut g, mut d, mut x) = started::<NoJournal>(3);
    let dec = decision(
        step::<NoJournal, (), St, StoreRng>(
            &mut g,
            &mut d,
            &mut (),
            &mut Env::new(&mut StoreRng, &NoProgram, &mut *x),
        )
        .unwrap(),
    );
    let snap = *g;
    let armed = gx_alloc::check::arm();
    let again = decision(
        step::<NoJournal, (), St, StoreRng>(
            &mut g,
            &mut d,
            &mut (),
            &mut Env::new(&mut StoreRng, &NoProgram, &mut *x),
        )
        .unwrap(),
    );
    assert_eq!(again, dec);
    let e = apply::<NoJournal, (), St, StoreRng>(
        &mut g,
        &mut d,
        &mut (),
        &mut Env::new(&mut StoreRng, &NoProgram, &mut *x),
        dec.tag + 1,
        0,
    );
    assert_eq!(e, Err(StepError::Stale));
    let e = apply::<NoJournal, (), St, StoreRng>(
        &mut g,
        &mut d,
        &mut (),
        &mut Env::new(&mut StoreRng, &NoProgram, &mut *x),
        dec.tag,
        dec.count,
    );
    assert_eq!(e, Err(StepError::OutOfRange));
    assert_eq!(armed.disarm(), 0);
    assert!(*g == snap);
    // The old tag is stale once the decision is answered.
    let next = decision(
        apply::<NoJournal, (), St, StoreRng>(
            &mut g,
            &mut d,
            &mut (),
            &mut Env::new(&mut StoreRng, &NoProgram, &mut *x),
            dec.tag,
            0,
        )
        .unwrap(),
    );
    assert_ne!(next.tag, dec.tag);
    let e = apply::<NoJournal, (), St, StoreRng>(
        &mut g,
        &mut d,
        &mut (),
        &mut Env::new(&mut StoreRng, &NoProgram, &mut *x),
        dec.tag,
        0,
    );
    assert_eq!(e, Err(StepError::Stale));
}

/// Under a caller's `Undo` mark (search undoing a whole transition in
/// place), a mulligan's apply, its shuffle and its redraw, and the step to the
/// next decision, roll back to a byte-equal store; the old decision is then
/// pending again under a new tag (D6, D11, CR 734.1).
#[test]
fn an_undo_mark_rolls_back_apply_and_step_byte_equal() {
    gx_alloc::alone!();
    let _s = serial();
    let (mut g, mut d, mut x) = started::<Undo>(11);
    let dec = decision(
        step::<Undo, (), St, StoreRng>(
            &mut g,
            &mut d,
            &mut (),
            &mut Env::new(&mut StoreRng, &NoProgram, &mut *x),
        )
        .unwrap(),
    );
    let snap = *g;
    let armed = gx_alloc::check::arm();
    let h = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let next = decision(
        apply::<Undo, (), St, StoreRng>(
            &mut g,
            &mut d,
            &mut (),
            &mut Env::new(&mut StoreRng, &NoProgram, &mut *x),
            dec.tag,
            1,
        )
        .unwrap(),
    );
    assert_ne!(next.seat, dec.seat);
    assert!(*g != snap);
    let mut keeps = [gx_state::event::Event::ZERO; 4];
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*g == snap, "store differs after rollback");
    let back = decision(
        step::<Undo, (), St, StoreRng>(
            &mut g,
            &mut d,
            &mut (),
            &mut Env::new(&mut StoreRng, &NoProgram, &mut *x),
        )
        .unwrap(),
    );
    assert_eq!(
        (back.seat, back.kind, back.count),
        (dec.seat, dec.kind, dec.count)
    );
    assert_eq!(back.tag, control_generation(&mut *d));
    assert_ne!(back.tag, dec.tag);
    // The old tag is stale after the rollback; the new one answers by `nth`.
    let e = apply::<Undo, (), St, StoreRng>(
        &mut g,
        &mut d,
        &mut (),
        &mut Env::new(&mut StoreRng, &NoProgram, &mut *x),
        dec.tag,
        0,
    );
    assert_eq!(e, Err(StepError::Stale));
    apply::<Undo, (), St, StoreRng>(
        &mut g,
        &mut d,
        &mut (),
        &mut Env::new(&mut StoreRng, &NoProgram, &mut *x),
        back.tag,
        0,
    )
    .unwrap();
}

/// A fork (a copy of store and `derived` at another address) misses the
/// legal list's tag and answers through `nth`, with the same result as the
/// original (04 "Flow").
#[test]
fn a_fork_answers_through_nth() {
    gx_alloc::alone!();
    let _s = serial();
    let (mut g, mut d, mut x) = started::<NoJournal>(5);
    let dec = decision(
        step::<NoJournal, (), St, StoreRng>(
            &mut g,
            &mut d,
            &mut (),
            &mut Env::new(&mut StoreRng, &NoProgram, &mut *x),
        )
        .unwrap(),
    );
    let mut g2 = Box::new(*g);
    let mut d2 = Box::new(*d);
    let id = legal::Id {
        addr: legal::store_addr(&*g2),
        generation: dec.tag,
        frame: dec.frame,
        seat: dec.seat,
        kind: dec.kind as u8,
    };
    assert!(!legal::hit(&x.legal_tag, id, dec.count));
    let armed = gx_alloc::check::arm();
    let a = apply::<NoJournal, (), St, StoreRng>(
        &mut g2,
        &mut d2,
        &mut (),
        &mut Env::new(&mut StoreRng, &NoProgram, &mut *x),
        dec.tag,
        1,
    );
    let b = apply::<NoJournal, (), St, StoreRng>(
        &mut g,
        &mut d,
        &mut (),
        &mut Env::new(&mut StoreRng, &NoProgram, &mut *x),
        dec.tag,
        1,
    );
    assert_eq!(armed.disarm(), 0);
    assert_eq!(a, b);
    assert!(*g == *g2);
}

/// `step` on a store with no game is refused; `start` twice is refused.
#[test]
fn no_game_and_second_start_are_refused() {
    gx_alloc::alone!();
    let _s = serial();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let e = step::<NoJournal, (), St, StoreRng>(
        &mut g,
        &mut d,
        &mut (),
        &mut Env::new(&mut StoreRng, &NoProgram, &mut *x),
    );
    assert_eq!(e, Err(StepError::NoGame));
    let (mut g, mut d, mut x) = started::<NoJournal>(1);
    let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
    let mut log = ();
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &NoProgram, &mut *x);
    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
    let e = game::start(
        &mut cx,
        &Setup {
            decks: &decks,
            life: 20,
            format: 0,
        },
    );
    assert_eq!(e, Err(StepError::Started));
}
