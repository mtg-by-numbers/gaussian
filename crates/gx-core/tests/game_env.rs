//! One `Env` for every frame (W3-1, Neon-218 F2 to F10, REVIEW-224 F2,
//! REVIEW-229 F4/F13): the deal draws through the env's chance source, the
//! Replace frame runs under `step`/`apply`, the game ends before a pending
//! decision, London mulligans bottom (CR 103.5, 103.5c), `start` is all or
//! nothing, and `ChoiceMade` carries the answer before its effects
//! (docs/hld/04-control-stack.md "Algorithms"; D2, D4, D5, D7).

gx_alloc::install!();

use gx_core::act::{self, Acted};
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, DecisionKind, Env, FrameKind, Outcome, StepError, StoreRng, apply, step,
};
use gx_core::legal::{class, code};
use gx_state::event::{Event, EventKind as K, Purpose, SourceFlag, emit, tally};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::{ChanceError, ChanceSource, Xoshiro256};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{NoProgram, PullCx};
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

/// A tape-like source: seat `seat` starts, every shuffle keeps the order.
struct Fixed {
    seat: u32,
    asked: u32,
}

impl ChanceSource for Fixed {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(&mut self, _p: Purpose, bound: u32) -> Result<u32, ChanceError> {
        self.asked += 1;
        Ok(self.seat % bound)
    }
    fn shuffle(&mut self, order: &mut [u16]) -> Result<(), ChanceError> {
        self.asked += 1;
        for (i, o) in order.iter_mut().enumerate() {
            *o = i as u16;
        }
        Ok(())
    }
}

/// A `Full` log that keeps the first 256 events.
struct Log {
    ev: [Event; 256],
    n: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.ev.get_mut(self.n) {
            *e = *ev;
        }
        self.n += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

fn fresh(seed: u64) -> (Box<St>, Box<Dv>, Box<Scratch>) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(seed));
    (g, Box::new(Dv::ZERO), Box::new(Scratch::ZERO))
}

fn start<C: ChanceSource>(
    g: &mut St,
    d: &mut Dv,
    env: &mut Env<'_, C>,
    decks: &[&[u16]],
) -> Result<(), StepError> {
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, C>::new(g, d, &mut log, env);
    game::start(
        &mut cx,
        &Setup {
            decks,
            life: 20,
            format: 0,
        },
    )
}

fn decision(o: Outcome) -> gx_core::control::Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected a decision, got {other:?}"),
    }
}

/// W3-1 / Neon-218 F2: the deal's seating and every shuffle come from the
/// env's chance source, and the events carry its flag (CR 103.1, 103.3; D5).
#[test]
fn the_deal_draws_through_the_env_chance_source() {
    let (mut g, mut d, mut x) = fresh(1);
    let mut src = Fixed { seat: 2, asked: 0 };
    let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
    let mut env = Env::new(&mut src, &NoProgram, &mut *x);
    start(&mut g, &mut d, &mut env, &decks).unwrap();
    let armed = gx_alloc::check::arm();
    let dec =
        decision(step::<NoJournal, (), St, Fixed>(&mut g, &mut d, &mut (), &mut env).unwrap());
    assert_eq!(armed.disarm(), 0);
    assert_eq!(env.stalls, 0);
    assert_eq!(dec.seat, 2, "the source's seat starts");
    assert_eq!(src.asked, 5, "one seating and four shuffles");
    // An identity shuffle keeps deck order: the hand is the first seven cards.
    let hand: Vec<u16> = g
        .zone_slots(zone::hand(0))
        .iter()
        .map(|&s| g.slots[s as usize].card)
        .collect();
    assert_eq!(hand, &DECK[..7]);
}

/// REVIEW-224 F2: a two-seat game on the four-seat layout asks only its two
/// seats; Neon-218 F4: the game ends before a pending decision once one seat
/// is left, mulligans included (CR 104.2a).
#[test]
fn two_seats_on_four_and_game_over_before_a_pending_decision() {
    let (mut g, mut d, mut x) = fresh(4);
    let mut src = StoreRng;
    let decks: [&[u16]; 2] = [&DECK, &DECK];
    let mut env = Env::new(&mut src, &NoProgram, &mut *x);
    start(&mut g, &mut d, &mut env, &decks).unwrap();
    let a =
        decision(step::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap());
    let b = decision(
        apply::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, a.tag, 0).unwrap(),
    );
    assert_eq!(a.kind, DecisionKind::Mulligan);
    assert_eq!(b.seat, 1 - a.seat);
    // The other seat leaves while its decision is pending.
    g.header.seat_fields[4] = 1 << b.seat;
    let o = step::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap();
    assert_eq!(o, Outcome::Over);
}

/// W3-4 / F7: a two-seat keep after one mulligan bottoms one card through a
/// `Choose` (CR 103.5); at four seats the first mulligan is free (103.5c).
#[test]
fn london_mulligan_bottoms_and_the_first_is_free_in_multiplayer() {
    for (seats, kept) in [(2usize, 6usize), (4, 7)] {
        let (mut g, mut d, mut x) = fresh(8);
        let mut src = StoreRng;
        let decks: Vec<&[u16]> = vec![&DECK; seats];
        let mut env = Env::new(&mut src, &NoProgram, &mut *x);
        start(&mut g, &mut d, &mut env, &decks).unwrap();
        let armed = gx_alloc::check::arm();
        let first = decision(
            step::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap(),
        );
        let s = first.seat as usize;
        // Mulligan (entry 1), the others keep, then the seat keeps.
        let mut o =
            apply::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, first.tag, 1)
                .unwrap();
        loop {
            let dec = decision(o);
            match dec.kind {
                DecisionKind::Mulligan => {
                    o = apply::<NoJournal, (), St, StoreRng>(
                        &mut g,
                        &mut d,
                        &mut (),
                        &mut env,
                        dec.tag,
                        0,
                    )
                    .unwrap();
                }
                DecisionKind::Choose => {
                    assert_eq!(dec.seat as usize, s);
                    o = apply::<NoJournal, (), St, StoreRng>(
                        &mut g,
                        &mut d,
                        &mut (),
                        &mut env,
                        dec.tag,
                        0,
                    )
                    .unwrap();
                }
                _ => break,
            }
        }
        assert_eq!(armed.disarm(), 0);
        assert_eq!(g.zone_slots(zone::hand(s)).len(), kept, "{seats} seats");
        assert_eq!(g.zone_slots(zone::library(s)).len(), 12 - kept);
        // Neon-218 F6: the mulligan bytes are clear once turns begin.
        let gf = gx_core::control::frame_size(FrameKind::Game, 0, 0);
        assert!(gf > 0);
        assert_eq!(g.frames[9], 0, "round cleared");
        // The low byte's bit 0 then marks the first normal turn pushed
        // (REVIEW-main-c078104 F7: a skipped first turn still moves the order).
        assert_eq!(&g.frames[14..16], &[1, 0], "kept mask and cursor cleared");
    }
}

/// Neon-218 F10: a setup with more cards than slots writes nothing; F9:
/// flags above 0x0f are refused.
#[test]
fn start_is_all_or_nothing_and_flags_are_checked() {
    let (mut g, mut d, mut x) = fresh(2);
    let big = [1u16; 200];
    let decks: [&[u16]; 4] = [&big, &big, &big, &big];
    let snap = *g;
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &NoProgram, &mut *x);
    let e = start(&mut g, &mut d, &mut env, &decks);
    assert_eq!(e, Err(StepError::NoSlot));
    assert!(*g == snap, "a refused start left writes");
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
    assert!(matches!(
        cx.push_sized(FrameKind::Game, 80, 0, 0x10, &[]),
        Err(StepError::BadFrame(_))
    ));
}

/// REVIEW-main F11, CR 103.4, 119.1: each seat of the game begins at the
/// starting life, set by `GameSetup`, not gained: no seat's `LIFE_GAINED`
/// tally moves, and a layout seat outside the game is untouched.
#[test]
fn starting_life_is_set_not_gained() {
    let (mut g, mut d, mut x) = fresh(3);
    let mut src = StoreRng;
    let decks: [&[u16]; 2] = [&DECK, &DECK];
    let mut env = Env::new(&mut src, &NoProgram, &mut *x);
    let armed = gx_alloc::check::arm();
    start(&mut g, &mut d, &mut env, &decks).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!([g.seats[0].life, g.seats[1].life], [20, 20]);
    assert_eq!([g.seats[2].life, g.seats[3].life], [0, 0]);
    assert!((0..4).all(|s| g.history[s][tally::LIFE_GAINED] == 0));
}

/// W3-12 / F8: `ChoiceMade` is the first event of an answer and carries the
/// chosen action code in `a`; the mulligan's moves follow it.
#[test]
fn choice_made_carries_the_code_before_the_effects() {
    let (mut g, mut d, mut x) = fresh(3);
    let mut src = StoreRng;
    let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
    let mut env = Env::new(&mut src, &NoProgram, &mut *x);
    start(&mut g, &mut d, &mut env, &decks).unwrap();
    let mut log = Box::new(Log {
        ev: [Event::ZERO; 256],
        n: 0,
    });
    let dec =
        decision(step::<Full, Log, St, StoreRng>(&mut g, &mut d, &mut *log, &mut env).unwrap());
    let from = log.n;
    apply::<Full, Log, St, StoreRng>(&mut g, &mut d, &mut *log, &mut env, dec.tag, 1).unwrap();
    let first = log.ev[from];
    assert_eq!(first.kind, K::ChoiceMade as u8);
    assert_eq!(first.a, code(class::MULLIGAN, 0));
    assert!(
        log.ev[from + 1..log.n]
            .iter()
            .any(|e| e.kind == K::ZoneMove as u8)
    );
}

/// The Replace frame is wired (handoff gx-d7a4 item 1, REVIEW-229 F13): a
/// batch that meets a choice suspends, `step` poses the decider's `Choose`,
/// and `apply` finishes the batch through `replace::resume` (CR 616.1).
#[test]
fn step_and_apply_drive_the_replace_frame() {
    let (mut g, mut d, mut x) = fresh(5);
    g.header.seat_fields[0] = 2;
    let card = |g: &mut St, d: &mut Dv, slot: u32, c: u16, z: u8| -> ObjRef {
        let ev =
            Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create).with_b(c as u32);
        let r = emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).unwrap();
        g.slots[r.slot as usize].set_controller(0);
        r
    };
    for i in 0..5 {
        card(&mut g, &mut d, i, 7, zone::library(0));
    }
    card(&mut g, &mut d, 5, stub::DRAW_TWO, zone::battlefield(4));
    card(&mut g, &mut d, 6, stub::DRAW_TO_LIFE, zone::battlefield(4));
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        cx.push(FrameKind::Melee, 0, &[]).unwrap();
    }
    let a = act::act::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &mut PullCx::new(&NoProgram, &mut *x),
        &[Event::draw(0, 0, 0)],
        &[],
        &[],
    )
    .unwrap();
    assert!(matches!(a, Acted::Suspended { .. }), "{a:?}");
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &NoProgram, &mut *x);
    let armed = gx_alloc::check::arm();
    let dec =
        decision(step::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap());
    assert_eq!(
        (dec.kind, dec.seat, dec.count),
        (DecisionKind::Choose, 0, 2)
    );
    let o = apply::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, 0)
        .unwrap();
    assert_eq!(armed.disarm(), 0);
    // The frame popped and the batch finished: only the base frame is left.
    assert_eq!(o, Outcome::Halt(FrameKind::Melee));
    assert_eq!(g.control.depth, 1);
    assert!(g.zone_slots(zone::hand(0)).len() + (g.seats[0].life != 0) as usize >= 1);
}
