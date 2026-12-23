//! A departure batch whose exile row (CR 800.4a step 3) suspends in a
//! `Replace` frame (CR 616.1, 614.5; docs/hld/13-multiplayer.md "Leave",
//! "Split departure"; issue #374). Every engine call around a departure runs
//! armed with zero allocations.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, FrameRef, Outcome, StepError, StoreRng, apply,
    frame_at, step,
};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_core::replace::DECLINE;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{GENERIC, Spell, Timing};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program, Static};
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;

const CARD: u16 = 301;
const ROUTINE: u16 = 9;
use gx_compile::layout::types::CREATURE;

struct Book {
    ret: [Instr; 2],
}

impl Book {
    fn spell(&self) -> Spell<'_> {
        let mut cost = [0u8; 8];
        cost[GENERIC] = 2;
        Spell {
            cost,
            timing: Timing::Instant,
            ops: &self.ret,
            regs: 1,
            routine: ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, _card: u16, _face: u8) -> Face {
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: 1,
            ..Face::default()
        }
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn spell(&self, _card: u16, _face: u8) -> Option<Spell<'_>> {
        Some(Book::spell(self))
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| Book::spell(self))
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| {
    let mut ret = [Instr::ZERO; 2];
    assemble("RET", &mut ret).unwrap();
    Book { ret }
});

struct Log {
    ev: [Event; 16384],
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

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
    next: u16,
}

const DECK: [u16; 12] = [CARD; 12];

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl W {
    /// A four-seat game at its first priority decision.
    fn new(seed: u64) -> (W, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 16384],
                n: 0,
            }),
            next: 100,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let s = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start(cx, &s).unwrap()
        });
        let o = w.step();
        let d = w.until(o, |_, d| d.kind == DecisionKind::Priority);
        (w, decision(d))
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut *self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn try_step(&mut self) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env)
    }

    fn step(&mut self) -> Outcome {
        self.try_step().unwrap()
    }

    fn try_apply(&mut self, d: &Decision, i: u16) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        self.try_apply(d, i).unwrap()
    }

    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    fn to(&mut self, stop: impl FnMut(&mut W, &Decision) -> bool) -> Decision {
        let o = self.step();
        decision(self.until(o, stop))
    }

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    fn stack_top(&mut self) -> (u8, Option<FrameRef>) {
        let r = self.g.regions();
        let depth = r.control.depth;
        let top = (depth > 0)
            .then(|| frame_at(r.frames, r.control.used, r.control.top))
            .flatten();
        (depth, top)
    }

    /// Lists all legal action codes for decision `d`.
    fn legal_codes(&mut self, d: &Decision) -> Vec<u32> {
        let (posing, kind, count) = (d.frame, d.kind, d.count);
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            (0..u32::from(count))
                .map(|i| legal::nth(cx, f, kind, i).unwrap())
                .collect()
        })
    }

    fn index_where(&mut self, d: &Decision, want: impl Fn(u32) -> bool) -> Option<u16> {
        let (posing, kind, count) = (d.frame, d.kind, d.count);
        self.with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count))
                .find(|&i| legal::nth(cx, f, kind, i).is_some_and(&want))
                .map(|i| i as u16)
        })
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    /// Puts `card` owned by `owner` and controlled by `ctl` into zone `z`.
    fn put_ctl(&mut self, card: u16, owner: u8, ctl: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(ctl);
        r
    }

    fn bf(&mut self, card: u16, owner: u8) -> ObjRef {
        self.put_ctl(card, owner, owner, zone::battlefield(n4::N))
    }

    /// A permanent owned by `owner` under `ctl`'s control without a control
    /// effect (CR 800.4a step 3: exiled when `ctl` leaves).
    fn bf_controlled(&mut self, card: u16, owner: u8, ctl: u8) -> ObjRef {
        self.put_ctl(card, owner, ctl, zone::battlefield(n4::N))
    }

    fn concede(&mut self, mask: u8) -> Result<bool, StepError> {
        let armed = gx_alloc::check::arm();
        let r = self.with(|cx| game::leave(cx, mask));
        assert_eq!(armed.disarm(), 0);
        r
    }

    fn log_from(&self, from: usize) -> &[Event] {
        &self.log.ev[from..self.log.n.min(self.log.ev.len())]
    }

    fn seat_leaves_count(&self, from: usize, seat: u8) -> usize {
        self.log_from(from)
            .iter()
            .filter(|e| e.event_kind() == Some(K::SeatLeaves) && e.b == 1 << seat)
            .count()
    }

    fn draws(&self, from: usize, seat: u8) -> usize {
        self.log_from(from)
            .iter()
            .filter(|e| e.event_kind() == Some(K::Draw) && e.seat() == seat)
            .count()
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    fn play_on(&mut self, mut o: Outcome, gone: u8, n: usize) {
        let armed = gx_alloc::check::arm();
        for _ in 0..n {
            let Outcome::Decision(x) = o else { break };
            assert_eq!(gone & (1 << x.answerer), 0, "a left seat is asked {x:?}");
            o = self.try_apply(&x, 0).expect("the game goes on");
        }
        assert_eq!(armed.disarm(), 0);
    }
}

fn active(w: &mut W) -> u8 {
    gx_core::control::step::active(&mut *w.g)
}

fn applies(c: u32) -> bool {
    class_of(c) == class::CHOOSE && arg_of(c) & u32::from(DECLINE) == 0
}

fn declines(c: u32) -> bool {
    class_of(c) == class::CHOOSE && arg_of(c) & u32::from(DECLINE) != 0
}

/// CR 800.4a, 616.1, 614.5, 800.4h (#374): seat 1 controls a permanent owned
/// by seat 2 (no control effect) and concedes at priority while two
/// replacement sources (seat 3's optional exile-to-hand, seat 0's mandatory
/// exile-to-graveyard) apply to the exile row.
///
/// The concession suspends in a `Replace` frame; `step` poses one choice to a
/// live seat (next live in turn order from the departed controller, CR 800.4h:
/// seat 2). Answering each candidate sends the permanent to the chosen zone,
/// emits `SeatLeaves` for seat 1 once, restores the pre-concession frame
/// stack, and returns priority to a live seat.
#[test]
fn a_departure_whose_exile_row_has_two_candidates_poses_one_choice() {
    // Two runs: pick the first candidate (MAY_EXILE_TO_HAND -> seat 2's hand),
    // then pick the second candidate (EXILE_TO_GRAVEYARD -> seat 2's graveyard).
    let expected = [
        (0usize, zone::hand(2), "MAY_EXILE_TO_HAND sends to hand"),
        (
            1usize,
            zone::graveyard(2),
            "EXILE_TO_GRAVEYARD sends to graveyard",
        ),
    ];
    for (which_apply, dest_zone, msg) in expected {
        let (mut w, _d0) = W::new(51);
        // Lower slot: seat 3's optional MAY_EXILE_TO_HAND (entry 0).
        // Higher slot: seat 0's mandatory EXILE_TO_GRAVEYARD (entry 1).
        w.bf(stub::MAY_EXILE_TO_HAND, 3);
        w.bf(stub::EXILE_TO_GRAVEYARD, 0);
        let lent = w.bf_controlled(CARD, 2, 1);

        let (depth_before, top_before) = w.stack_top();
        let top_before = top_before.expect("Priority frame on top");
        assert_eq!(top_before.kind, FrameKind::Priority);

        let from = w.log.n;
        assert_eq!(w.concede(1 << 1), Ok(true));

        let armed = gx_alloc::check::arm();
        let d = decision(w.step());
        assert_eq!(armed.disarm(), 0);

        assert_eq!(w.posing(&d), Some(FrameKind::Replace));
        assert_ne!(d.answerer, 1, "decider must be a live seat (800.4h)");
        assert_eq!(d.answerer, 2, "next live seat after seat 1 in turn order");
        assert_eq!(
            w.seat_leaves_count(from, 1),
            1,
            "SeatLeaves emitted once before the exile choice"
        );

        let codes = w.legal_codes(&d);
        let apply_indices: Vec<u16> = codes
            .iter()
            .enumerate()
            .filter(|&(_, &c)| applies(c))
            .map(|(i, _)| i as u16)
            .collect();
        assert_eq!(
            apply_indices.len(),
            2,
            "both replacement candidates are offered: {codes:?}"
        );
        let pick = apply_indices[which_apply];

        let armed = gx_alloc::check::arm();
        let o = w.try_apply(&d, pick).expect("the answer is accepted");
        assert_eq!(armed.disarm(), 0);

        assert_eq!(w.zone(lent), dest_zone, "{msg}");
        assert_eq!(
            w.seat_leaves_count(from, 1),
            1,
            "SeatLeaves for seat 1 appears in the log exactly once"
        );
        let owned_left = (0..w.g.slots.len())
            .filter(|&i| w.g.slots[i].zone != zone::NONE && w.g.slots[i].owner() == 1)
            .count();
        assert_eq!(owned_left, 0, "all of seat 1's owned objects ceased");

        let (depth_after, top_after) = w.stack_top();
        assert_eq!(depth_after, depth_before, "frame stack depth restored");
        assert_eq!(
            top_after.map(|f| (f.at, f.kind)),
            Some((top_before.at, FrameKind::Priority)),
            "pre-concession Priority frame was not popped"
        );

        let next = decision(o);
        assert_eq!(next.kind, DecisionKind::Priority);
        assert_ne!(next.answerer, 1, "priority goes to a live seat");
        w.play_on(Outcome::Decision(next), 1 << 1, 200);
    }
}

/// CR 800.4a, 616.1, 614.5 (#374): a split departure (>320 rows, so
/// `stage_steps` splits across batches with `TAIL_OWED` set) while another
/// `Replace` frame (seat 0's optional draw offer, with seat 1's `PREVENT_SELF`
/// numbered below it) is already open.
///
/// The departure's exile choice sits on top of the buried `Replace` frame
/// without popping it; answering the exile choice finishes the departure and
/// leaves the buried `Replace` frame intact and answerable in the post-departure
/// entry numbering.
#[test]
fn a_split_departures_second_choice_does_not_pop_the_first_frame() {
    for (want, expected_draws) in [(applies as fn(u32) -> bool, 2), (declines, 1)] {
        // Find a seed where seat 0 is the active seat drawing its card.
        let (mut w, d0) = (60..)
            .map(|seed| {
                let (mut w, _) = W::new(seed);
                // Put seat 1's PREVENT_SELF at a lower slot than MAY_DRAW_TWO
                // so seat 1's departure shifts repl_index entry numbers down.
                for s in 0..4 {
                    w.bf(stub::PREVENT_SELF, s);
                }
                for s in 0..4 {
                    w.bf(stub::MAY_DRAW_TWO, s);
                }
                let d = w.to(|w, d| w.posing(d) == Some(FrameKind::Replace));
                (w, d)
            })
            .find(|(_, d)| d.answerer == 0)
            .unwrap();
        assert_eq!(active(&mut w), 0);
        assert_eq!(w.posing(&d0), Some(FrameKind::Replace));

        // Add 370 library cards for seat 1 so the departure splits across
        // batches (stage_steps returns all == false), plus the two exile
        // replacements and seat 2's permanent controlled by seat 1.
        for _ in 0..370 {
            w.put_ctl(CARD, 1, 1, zone::library(1));
        }
        w.bf(stub::MAY_EXILE_TO_HAND, 3);
        w.bf(stub::EXILE_TO_GRAVEYARD, 0);
        let lent = w.bf_controlled(CARD, 2, 1);

        let (depth_before, top_before) = w.stack_top();
        let top_before = top_before.expect("first Replace frame on top");
        assert_eq!(top_before.at, d0.frame);
        assert_eq!(top_before.kind, FrameKind::Replace);

        let from = w.log.n;
        assert_eq!(w.concede(1 << 1), Ok(true));

        // The departure's Replace frame must sit ON TOP of the buried one.
        let (depth_mid, top_mid) = w.stack_top();
        let top_mid = top_mid.expect("departure Replace frame on top");
        assert_eq!(depth_mid, depth_before + 1, "buried frame was not popped");
        assert_eq!(top_mid.kind, FrameKind::Replace);
        assert_eq!(
            top_mid.below, top_before.at,
            "departure Replace sits directly on top of the first Replace frame"
        );

        let armed = gx_alloc::check::arm();
        let d_exile = decision(w.step());
        assert_eq!(armed.disarm(), 0);
        assert_eq!(w.posing(&d_exile), Some(FrameKind::Replace));
        assert_eq!(d_exile.frame, top_mid.at);
        assert_eq!(d_exile.answerer, 2);

        // Answer the exile choice with MAY_EXILE_TO_HAND (first apply code).
        let pick_hand = w.index_where(&d_exile, applies).unwrap();
        let armed = gx_alloc::check::arm();
        let o = w
            .try_apply(&d_exile, pick_hand)
            .expect("exile choice accepted");
        assert_eq!(armed.disarm(), 0);

        assert_eq!(w.zone(lent), zone::hand(2), "lent moved to seat 2's hand");
        assert_eq!(w.seat_leaves_count(from, 1), 1);
        let owned_left = (0..w.g.slots.len())
            .filter(|&i| w.g.slots[i].zone != zone::NONE && w.g.slots[i].owner() == 1)
            .count();
        assert_eq!(owned_left, 0, "all of seat 1's 382+ owned objects ceased");

        // Now the first Replace frame is back on top and must be answerable
        // in the post-departure entry numbering!
        let (depth_after, top_after) = w.stack_top();
        assert_eq!(depth_after, depth_before);
        assert_eq!(top_after.map(|f| f.kind), Some(FrameKind::Replace));

        let d_draw = decision(o);
        assert_eq!(w.posing(&d_draw), Some(FrameKind::Replace));
        assert_eq!(d_draw.answerer, 0);
        let pick_draw = w
            .index_where(&d_draw, want)
            .expect("draw option listed in post-departure entry numbering");
        let armed = gx_alloc::check::arm();
        let o = w
            .try_apply(&d_draw, pick_draw)
            .expect("draw choice accepted after buried frame resurfaces");
        assert_eq!(armed.disarm(), 0);

        let o = w.until(o, |_, d| d.kind == DecisionKind::Priority);
        assert_eq!(
            w.draws(from, 0),
            expected_draws,
            "the draw offer applied or declined cleanly"
        );
        w.play_on(o, 1 << 1, 200);
    }
}

/// CR 614.5, 800.4a, 616.1 (#374): a buried `Replace` frame with a non-empty
/// applied set (`DRAW_TWO` already applied to the draw, waiting on
/// `MAY_DRAW_TWO`) survives two separate `repl_index` shifts — first when seat
/// 1's `PREVENT_SELF` ceases in batch 1 (`translate_buried`), then when seat
/// 2's `PREVENT_SELF` under seat 1's control moves to hand in the exile batch
/// (`buried::before`/`after`). `DRAW_TWO` never applies a second time: two
/// draws in all.
#[test]
fn a_buried_applied_set_survives_a_two_stage_departure_shift() {
    let (mut w, d0) = (70..)
        .map(|seed| {
            let (mut w, _) = W::new(seed);
            // Slot order: seat 1's PREVENT_SELF, lent PREVENT_SELF (owned by
            // seat 2, controlled by seat 1), then DRAW_TWO and MAY_DRAW_TWO,
            // so BOTH batch 1 and the exile batch shift DRAW_TWO's index down.
            w.bf(stub::PREVENT_SELF, 1);
            let lent = w.bf_controlled(stub::PREVENT_SELF, 2, 1);
            for s in 0..4 {
                w.bf(stub::DRAW_TWO, s);
            }
            for s in 0..4 {
                w.bf(stub::MAY_DRAW_TWO, s);
            }
            let first = w.to(|w, d| w.posing(d) == Some(FrameKind::Replace));
            let i = w.index_where(&first, applies).unwrap();
            let child = decision(w.apply(&first, i));
            assert_eq!(w.posing(&child), Some(FrameKind::Replace));
            (w, (child, lent))
        })
        .find(|(_, (d, _))| d.answerer == 0)
        .unwrap();
    let (d0, lent) = d0;
    assert_eq!(active(&mut w), 0);
    w.bf(stub::MAY_EXILE_TO_HAND, 3);
    w.bf(stub::EXILE_TO_GRAVEYARD, 0);

    let from = w.log.n;
    assert_eq!(w.concede(1 << 1), Ok(true));

    let d_exile = decision(w.step());
    assert_eq!(w.posing(&d_exile), Some(FrameKind::Replace));
    assert_ne!(d_exile.frame, d0.frame);
    assert_eq!(d_exile.answerer, 2);

    let pick_hand = w.index_where(&d_exile, applies).unwrap();
    let armed = gx_alloc::check::arm();
    let mut o = w
        .try_apply(&d_exile, pick_hand)
        .expect("exile choice accepted");
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.zone(lent), zone::hand(2));

    // Decline every remaining optional MAY_DRAW_TWO offer on the resurfaced
    // frame: DRAW_TWO must not re-apply to the draw (CR 614.5).
    for _ in 0..8 {
        let Outcome::Decision(d) = o else { break };
        if w.posing(&d) != Some(FrameKind::Replace) {
            break;
        }
        let i = w.index_where(&d, declines).expect("decline listed");
        let armed = gx_alloc::check::arm();
        o = w.try_apply(&d, i).expect("decline accepted");
        assert_eq!(armed.disarm(), 0);
    }
    assert_eq!(w.draws(from, 0), 2, "DRAW_TWO applied once (CR 614.5)");
    w.play_on(o, 1 << 1, 200);
}

/// CR 800.4a, 616.1 (#374): the drawing seat (seat 1) concedes while its own
/// optional draw offer is open and its departure's exile row suspends on top
/// of it. After the exile choice is answered, the resurfaced draw frame drops
/// the left seat's draw row (0 draws emitted for seat 1) and priority resumes
/// for a live seat.
#[test]
fn a_leavers_buried_draw_frame_is_dropped_after_its_exile_choice() {
    let (mut w, d0) = (80..)
        .map(|seed| {
            let (mut w, _) = W::new(seed);
            for s in 0..4 {
                w.bf(stub::MAY_DRAW_TWO, s);
            }
            let d = w.to(|w, d| w.posing(d) == Some(FrameKind::Replace));
            (w, d)
        })
        .find(|(_, d)| d.answerer == 1)
        .unwrap();
    assert_eq!(active(&mut w), 1);

    w.bf(stub::MAY_EXILE_TO_HAND, 3);
    w.bf(stub::EXILE_TO_GRAVEYARD, 0);
    let lent = w.bf_controlled(CARD, 2, 1);

    let from = w.log.n;
    assert_eq!(w.concede(1 << 1), Ok(true));

    let d_exile = decision(w.step());
    assert_eq!(w.posing(&d_exile), Some(FrameKind::Replace));
    assert_ne!(d_exile.frame, d0.frame);
    assert_eq!(d_exile.answerer, 2);

    let pick_hand = w.index_where(&d_exile, applies).unwrap();
    let armed = gx_alloc::check::arm();
    let o = w
        .try_apply(&d_exile, pick_hand)
        .expect("exile choice accepted");
    assert_eq!(armed.disarm(), 0);

    assert_eq!(w.zone(lent), zone::hand(2));
    assert_eq!(w.draws(from, 1), 0, "no draw emitted for the left seat");
    let next = decision(o);
    assert_eq!(next.kind, DecisionKind::Priority);
    assert_ne!(next.answerer, 1);
    w.play_on(Outcome::Decision(next), 1 << 1, 200);
}
