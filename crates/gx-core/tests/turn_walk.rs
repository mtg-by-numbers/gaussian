//! The `Turn`, `Step` and `Priority` frames over whole turns: the base turn
//! plan in CR 500.1 order with its turn-based actions, extra turns and added
//! steps and phases from the plan, skipped steps, and rollback of a mark
//! taken mid-turn (docs/hld/04-control-stack.md "Algorithms"; D6, D7; CR
//! 500.1, 500.7 to 500.11, 502.3, 504.1, 508.8, 514.1, 514.2, 117.3a,
//! 117.3d, 117.4). Every run is armed and allocates nothing.

gx_alloc::install!();

use gx_core::control::{Env, StoreRng};
use gx_view::derive::NoProgram;

use core::mem::offset_of;
use gx_core::control::game::{self, Setup};

use gx_core::control::step::{flag as step_flag, id};
use gx_core::control::{Ctx, Decision, DecisionKind, Outcome, apply, step};
use gx_state::event::{EmitStore, Event, EventKind as K, open_mark, rollback};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, Journal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::FrameStep;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

const DECK: [u16; 30] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
    27, 28, 29, 30,
];

/// A `Full` log that keeps every event row (allocated before arming).
struct Log {
    ev: Box<[Event; 8192]>,
    n: usize,
}

impl Log {
    fn new() -> Self {
        Self {
            ev: Box::new([Event::ZERO; 8192]),
            n: 0,
        }
    }
    fn rows(&self) -> &[Event] {
        &self.ev[..self.n]
    }
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if self.n < self.ev.len() {
            self.ev[self.n] = *ev;
            self.n += 1;
        }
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

struct World<L> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: L,
    priority: u32,
    choose: u32,
}

fn started<J: Journal, L: FullLog + 'static>(seed: u64, mut log: L) -> World<L> {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(seed));
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
    let armed = gx_alloc::check::arm();
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *x);
        let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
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
    World {
        g,
        d,
        x,
        log,
        priority: 0,
        choose: 0,
    }
}

impl<L: FullLog + 'static> World<L> {
    /// Answers every decision with entry 0 (keep, pass, the first card)
    /// until `stop` holds at a decision, which is returned unanswered;
    /// `hook` runs at each decision first.
    fn drive<J: Journal>(
        &mut self,
        mut stop: impl FnMut(&St, &Decision) -> bool,
        mut hook: impl FnMut(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>, &Decision),
    ) -> Decision {
        let mut o = step::<J, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, &NoProgram, &mut *self.x),
        )
        .unwrap();
        for _ in 0..10_000 {
            let Outcome::Decision(dec) = o else {
                panic!("expected a decision, got {o:?}");
            };
            if stop(&self.g, &dec) {
                return dec;
            }
            {
                let mut src = StoreRng;
                let mut env = Env::new(&mut src, &NoProgram, &mut *self.x);
                let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(
                    &mut self.g,
                    &mut self.d,
                    &mut self.log,
                    &mut env,
                );
                hook(&mut cx, &dec);
            }
            match dec.kind {
                DecisionKind::Priority => self.priority += 1,
                DecisionKind::Choose => self.choose += 1,
                _ => {}
            }
            o = apply::<J, dyn FullLog, St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut self.log,
                &mut Env::new(&mut StoreRng, &NoProgram, &mut *self.x),
                dec.tag,
                0,
            )
            .unwrap();
        }
        panic!("no stop within the budget");
    }
}

fn emit<J: Journal>(cx: &mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>, ev: Event) -> ObjRef {
    cx.emit_with(&ev, &[]).unwrap()
}

fn turn_no(g: &St) -> u32 {
    g.turn_plan.turn_no
}

/// Per turn: (active seat, extra flag, the step ids begun in order).
fn turns(log: &[Event]) -> Vec<(u8, bool, Vec<u8>)> {
    let mut out: Vec<(u8, bool, Vec<u8>)> = Vec::new();
    for e in log {
        match e.event_kind() {
            Some(K::TurnBegin) => out.push((e.seat(), e.flags() & 1 != 0, Vec::new())),
            Some(K::StepBegin) => {
                if let Some(t) = out.last_mut() {
                    t.2.push(e.c() as u8);
                }
            }
            _ => {}
        }
    }
    out
}

/// Every event of `kind` after the first `TurnBegin`, with (turn index,
/// step id) at the time.
fn where_<'a>(log: &'a [Event], kind: K) -> impl Iterator<Item = (usize, u8, &'a Event)> + 'a {
    let mut turn = usize::MAX;
    let mut step = 0xff;
    log.iter().filter_map(move |e| {
        match e.event_kind() {
            Some(K::TurnBegin) => turn = turn.wrapping_add(1),
            Some(K::StepBegin) => step = e.c() as u8,
            _ => {}
        }
        (turn != usize::MAX && e.event_kind() == Some(kind)).then_some((turn, step, e))
    })
}

const FULL_TURN: [u8; 10] = [
    id::UNTAP,
    id::UPKEEP,
    id::DRAW,
    id::MAIN1,
    id::BEGIN_COMBAT,
    id::ATTACKERS,
    id::END_COMBAT,
    id::MAIN2,
    id::END,
    id::CLEANUP,
];

/// Two four-seat turns with every seat passing: each turn begins the steps
/// of CR 500.1 in order (declare blockers and combat damage skipped with no
/// attackers, 508.8); untap only untaps the active seat's tapped permanent
/// (502.3), the draw step draws one (504.1), cleanup discards to seven
/// through a `Choose` (514.1) and then removes damage (514.2). Each priority
/// step gives the active seat priority (117.3a), moves it in turn order on
/// each pass (117.3d) and ends after four passes (117.4, 500.2).
#[test]
fn two_turns_run_every_step_in_order_with_their_turn_based_actions() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Full, Log>(7, Log::new());
    let armed = gx_alloc::check::arm();
    let mut placed = false;
    let start = w.drive::<Full>(|_, d| d.kind == DecisionKind::Priority, |_, _| {});
    let start_seat = start.seat;
    let next = (start_seat + 1) % 4;
    let third = (start_seat + 2) % 4;
    let mut objs = [ObjRef::NONE; 2];
    let mut open_choose = 0;
    // A tapped, damaged permanent of the next seat (it untaps in its turn)
    // and a tapped one of the seat after (it stays tapped through the next
    // seat's untap step, 502.3).
    w.drive::<Full>(
        |g, _| turn_no(g) == 3,
        |cx, d| {
            if d.kind == DecisionKind::Choose {
                // The cleanup discard is open: its actions are not done (F9).
                let st = cx.frame(d.frame).unwrap().below;
                let fl = cx.read(st as usize + offset_of!(FrameStep, flags), 1) as u8;
                open_choose += u32::from(fl & step_flag::ACTIONS_DONE == 0);
            }
            if placed || d.kind != DecisionKind::Priority {
                return;
            }
            placed = true;
            for (i, seat) in [next, third].into_iter().enumerate() {
                let card = {
                    let r = cx.g.regions();
                    let hand = zone::segment(r.order, r.zones, r.index, zone::hand(seat as usize));
                    let slot = hand[0];
                    ObjRef {
                        slot,
                        incarnation: r.slots[slot as usize].incarnation,
                    }
                };
                let b = cx.batch().unwrap();
                let to = pack_dest(zone::battlefield(4), Pos::Top);
                let o = emit(cx, Event::zone_move(b, card.to_u32(), to, Cause::Effect));
                emit(cx, Event::tap(b, o.to_u32()));
                if i == 0 {
                    emit(
                        cx,
                        Event::new(K::MarkDamage, b).with_a(o.to_u32()).with_c(2),
                    );
                }
                objs[i] = o;
            }
        },
    );
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        open_choose, 1,
        "cleanup's Choose opened before its actions were done"
    );
    let log = w.log.rows();
    let t = turns(log);
    assert_eq!(t.len(), 3, "two turns run, the third begun");
    assert_eq!(t[2].0, third);
    assert_eq!(t[0], (start_seat, false, FULL_TURN.to_vec()));
    assert_eq!(t[1], (next, false, FULL_TURN.to_vec()));
    assert_eq!(w.priority, 2 * 32, "8 priority steps x 4 passes, per turn");
    // Turn-based actions in their steps.
    let draws: Vec<_> = where_(log, K::Draw)
        .map(|(t, s, e)| (t, s, e.seat()))
        .collect();
    assert_eq!(draws, vec![(0, id::DRAW, start_seat), (1, id::DRAW, next)]);
    let untaps: Vec<_> = where_(log, K::Untap).map(|(t, s, e)| (t, s, e.a)).collect();
    assert_eq!(
        untaps,
        vec![
            (1, id::UNTAP, objs[0].to_u32()),
            (2, id::UNTAP, objs[1].to_u32())
        ],
        "each untaps only in its controller's untap step"
    );
    let clears: Vec<_> = where_(log, K::ClearDamage)
        .map(|(t, s, _)| (t, s))
        .collect();
    assert_eq!(clears, vec![(0, id::CLEANUP)]);
    let discards: Vec<_> = where_(log, K::ZoneMove)
        .filter(|(_, _, e)| e.cause == Cause::Discard as u8)
        .map(|(t, s, e)| (t, s, e.batch))
        .collect();
    assert_eq!(discards.len(), 1, "eight cards at cleanup: one discard");
    assert_eq!((discards[0].0, discards[0].1), (0, id::CLEANUP));
    assert_eq!(w.choose, 1);
    let clear_at = log
        .iter()
        .position(|e| e.event_kind() == Some(K::ClearDamage));
    let discard_at = log
        .iter()
        .position(|e| e.cause == Cause::Discard as u8 && e.event_kind() == Some(K::ZoneMove));
    assert!(discard_at < clear_at, "514.1 before 514.2");
    assert_eq!(w.g.zone_slots(zone::hand(start_seat as usize)).len(), 7);
    // Priority in turn order from the active seat; four passes end the upkeep.
    let ups: Vec<u8> = where_(log, K::PriorityTo)
        .filter(|(t, s, _)| *t == 1 && *s == id::UPKEEP)
        .map(|(_, _, e)| e.seat())
        .collect();
    assert_eq!(
        ups,
        vec![(next + 1) % 4, (next + 2) % 4, (next + 3) % 4, next]
    );
}

/// An extra turn (`AddTurn`) runs right after the current turn, for its
/// seat (CR 500.7); an added upkeep after the draw step and an added combat
/// phase after the first main phase run where the plan puts them (500.8 to
/// 500.10), then the base plan resumes.
#[test]
fn an_extra_turn_and_added_steps_run_from_the_plan() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Full, Log>(9, Log::new());
    let armed = gx_alloc::check::arm();
    let first = w.drive::<Full>(|_, d| d.kind == DecisionKind::Priority, |_, _| {});
    let s0 = first.seat;
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        let b = cx.batch().unwrap();
        emit(&mut cx, Event::new(K::AddTurn, b).with_seat(s0));
        let combat = gx_core::control::step::PHASE | gx_core::control::step::phase::COMBAT;
        emit(
            &mut cx,
            Event::new(K::AddStep, b).with_c(combat as u32 | (id::MAIN1 as u32) << 8),
        );
        emit(
            &mut cx,
            Event::new(K::AddStep, b).with_c(id::UPKEEP as u32 | (id::DRAW as u32) << 8),
        );
    }
    w.drive::<Full>(|g, _| turn_no(g) == 3, |_, _| {});
    assert_eq!(armed.disarm(), 0);
    let t = turns(w.log.rows());
    let c = [id::BEGIN_COMBAT, id::ATTACKERS, id::END_COMBAT];
    let mut want = vec![id::UNTAP, id::UPKEEP, id::DRAW, id::UPKEEP, id::MAIN1];
    want.extend(c);
    want.extend(c);
    want.extend([id::MAIN2, id::END, id::CLEANUP]);
    assert_eq!(t[0], (s0, false, want));
    assert_eq!(
        t[1],
        (s0, true, FULL_TURN.to_vec()),
        "the extra turn is the same seat's"
    );
    assert_eq!(t[2].0, (s0 + 1) % 4, "then turn order resumes");
    assert_eq!(w.g.turn_plan.n_extra(), 0);
}

/// `SkipNext` drops the seat's next draw step and combat phase (this turn's,
/// CR 500.11); the draw step's draw does not happen and each bit clears once
/// used. "Skip your next upkeep" is that seat's own: the next seat's turn keeps
/// its upkeep, and the bit waits for the seat's next turn.
#[test]
fn a_skipped_step_does_not_run() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Full, Log>(13, Log::new());
    let armed = gx_alloc::check::arm();
    let first = w.drive::<Full>(|_, d| d.kind == DecisionKind::Priority, |_, _| {});
    let s0 = first.seat;
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        let b = cx.batch().unwrap();
        for bit in [1u32, 2, 3] {
            emit(
                &mut cx,
                Event::new(K::SkipNext, b).with_seat(s0).with_c(bit),
            );
        }
    }
    w.drive::<Full>(|g, _| turn_no(g) == 3, |_, _| {});
    assert_eq!(armed.disarm(), 0);
    let log = w.log.rows();
    let t = turns(log);
    // The upkeep bit is set during this upkeep, so the next upkeep goes.
    assert_eq!(
        t[0].2,
        vec![
            id::UNTAP,
            id::UPKEEP,
            id::MAIN1,
            id::MAIN2,
            id::END,
            id::CLEANUP
        ]
    );
    assert_ne!(t[1].0, s0, "four seats: turn 2 is another seat's");
    assert_eq!(t[1].2, FULL_TURN.to_vec(), "another seat keeps its upkeep");
    let draws: Vec<_> = where_(log, K::Draw).map(|(t, _, _)| t).collect();
    assert_eq!(draws, vec![1]);
    for (seat, &bits) in w.g.turn_plan.skips.iter().enumerate() {
        if seat == s0 as usize {
            assert_ne!(bits, 0, "the upkeep skip waits for the seat's next turn");
        } else {
            assert_eq!(bits, 0, "seat {seat} has no skips");
        }
    }
}

/// A caller's `Undo` mark opened at a priority decision in the first main
/// phase, then every pass through the rest of the turn (cleanup's discard
/// choice included) into the next turn's upkeep, rolls back to a byte-equal
/// store: frames, turn plan and all (D6, D7, CR 734.1).
#[test]
fn rollback_of_a_mark_taken_mid_turn_restores_the_stack_byte_equal() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Undo, ()>(21, ());
    let armed = gx_alloc::check::arm();
    let main = w.drive::<Undo>(
        |g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1,
        |_, _| {},
    );
    let snap = *w.g;
    let h = open_mark::<Undo, (), St>(&mut w.g, &()).unwrap();
    apply::<Undo, (), St, StoreRng>(
        &mut w.g,
        &mut w.d,
        &mut (),
        &mut Env::new(&mut StoreRng, &NoProgram, &mut *w.x),
        main.tag,
        0,
    )
    .unwrap();
    w.drive::<Undo>(
        |g, d| {
            d.kind == DecisionKind::Priority && turn_no(g) == 2 && g.turn_plan.cursor == id::UPKEEP
        },
        |_, _| {},
    );
    assert!(*w.g != snap);
    let mut keeps = [Event::ZERO; 4];
    rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), h, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*w.g == snap, "store differs after rollback");
    let back = w.drive::<Undo>(|_, _| true, |_, _| {});
    assert_eq!((back.seat, back.kind), (main.seat, main.kind));
}

/// `turn::enter` picks a game up at a written position (a scenario's
/// `turn p2 end`): the end step's priority goes to the active seat, four
/// passes end it, cleanup gives no priority (514.3), and the next turn is
/// the next seat's with the next turn number (CR 500.1, 103.8).
#[test]
fn entering_mid_turn_resumes_the_plan_at_that_step() {
    gx_alloc::alone!();
    let _s = serial();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let mut log = Log::new();
    {
        let r = g.regions();
        r.turn_plan.turn_no = 3;
        r.turn_plan.active = 1;
        r.header.seat_fields[2] = 1;
        r.header.seat_fields[3] = 1;
        // Live seats need life, or the first SBA check ends the game (704.5a).
        for seat in r.seats.iter_mut() {
            seat.life = 20;
        }
    }
    let armed = gx_alloc::check::arm();
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        gx_core::control::turn::enter(&mut cx, id::END).unwrap();
    }
    let mut w = World {
        g,
        d,
        x,
        log,
        priority: 0,
        choose: 0,
    };
    let first = w.drive::<Full>(|_, _| true, |_, _| {});
    w.drive::<Full>(|g, _| turn_no(g) == 4, |_, _| {});
    assert_eq!(armed.disarm(), 0);
    assert_eq!((first.seat, first.kind), (1, DecisionKind::Priority));
    assert_eq!(w.priority, 4);
    let rows = w.log.rows();
    let steps: Vec<u32> = rows
        .iter()
        .filter(|e| e.event_kind() == Some(K::StepBegin))
        .map(|e| e.c())
        .collect();
    assert_eq!(steps[0], id::CLEANUP as u32);
    assert_eq!(steps[1], id::UNTAP as u32);
    assert_eq!(turns(rows)[0].0, 2);
}

/// `turn::enter` gives the step's priority to the holder the header names,
/// not the active seat (a scenario's `priority p3`), and refuses a header
/// whose active seat is not the plan's.
#[test]
fn entering_gives_priority_to_the_named_holder_and_checks_the_active_seat() {
    gx_alloc::alone!();
    let _s = serial();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let mut log = Log::new();
    {
        let r = g.regions();
        r.turn_plan.turn_no = 3;
        r.turn_plan.active = 1;
        r.turn_plan.cursor = id::MAIN1;
        r.header.seat_fields[2] = 0;
        // Live seats need life, or the first SBA check ends the game (704.5a).
        for seat in r.seats.iter_mut() {
            seat.life = 20;
        }
    }
    let armed = gx_alloc::check::arm();
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        let r = gx_core::control::turn::enter(&mut cx, id::MAIN1);
        assert_eq!(r, Err(gx_core::control::StepError::BadSetup));
    }
    {
        let r = g.regions();
        r.header.seat_fields[2] = 1;
        r.header.seat_fields[3] = 2;
    }
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        gx_core::control::turn::enter(&mut cx, id::MAIN1).unwrap();
    }
    let mut w = World {
        g,
        d,
        x,
        log,
        priority: 0,
        choose: 0,
    };
    let first = w.drive::<Full>(|_, _| true, |_, _| {});
    assert_eq!((first.seat, first.kind), (2, DecisionKind::Priority));
    w.drive::<Full>(
        |g, d| g.turn_plan.cursor != id::MAIN1 && d.kind == DecisionKind::Priority,
        |_, _| {},
    );
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.priority, 4, "four passes from seat 2 end the main phase");
    let tos: Vec<u8> = w
        .log
        .rows()
        .iter()
        .filter(|e| e.event_kind() == Some(K::PriorityTo))
        .map(|e| e.seat())
        .collect();
    assert_eq!(
        &tos[..4],
        &[3, 0, 1, 2],
        "turn order from the holder (117.3d)"
    );
}

/// "Skip your next turn" for the next seat: its turn does not happen (no
/// `TurnBegin`, the turn number unchanged), the seat after takes turn 2,
/// and the bit clears (CR 500.11).
#[test]
fn a_skipped_turn_passes_to_the_seat_after() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Full, Log>(37, Log::new());
    let armed = gx_alloc::check::arm();
    let first = w.drive::<Full>(|_, d| d.kind == DecisionKind::Priority, |_, _| {});
    let s0 = first.seat;
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        let b = cx.batch().unwrap();
        let bit = gx_core::control::turn::skip::TURN as u32;
        emit(
            &mut cx,
            Event::new(K::SkipNext, b)
                .with_seat((s0 + 1) % 4)
                .with_c(bit),
        );
    }
    w.drive::<Full>(|g, _| turn_no(g) == 3, |_, _| {});
    assert_eq!(armed.disarm(), 0);
    let t = turns(w.log.rows());
    assert_eq!(
        t[1].0,
        (s0 + 2) % 4,
        "turn 2 is the seat after the skipped one"
    );
    assert_eq!(t[2].0, (s0 + 3) % 4);
    assert!(w.g.turn_plan.skips.iter().all(|&b| b == 0));
}

/// Two `ONCE | END_OF_TURN` step-skip shields for untap and upkeep skip only
/// this turn's steps, and an unused skip-this-turn shield ends at cleanup
/// (CR 500.11, 614.10, 514.2).
#[test]
fn skip_step_this_turn_shields_expire_at_cleanup_for_untap_upkeep_and_draw() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Full, Log>(41, Log::new());
    let first = w.drive::<Full>(|_, d| d.kind == DecisionKind::Priority, |_, _| {});
    let s0 = first.seat;
    // Wait until turn 1 ends and s1's turn begins, then add two untap-this-turn
    // shields, two upkeep-this-turn shields, and two draw-this-turn shields for
    // s0 during s0's turn 1 main1 (all unused this turn -> must all expire at cleanup).
    {
        use gx_state::event::emit::{SHIELD_WORDS, shield_flag, shield_to_words};
        use gx_state::store::d07_replacement::Shield;
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *w.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        let mut row = 0u32;
        for step in [0u8, 1, 2] {
            for _ in 0..2 {
                let sh = Shield {
                    recipient: u32::from(s0),
                    source: 0,
                    remaining: 1,
                    source_filter: 0,
                    rider: gx_view::repl_index::skip_step::shield_rider(step),
                    bits_controller: s0,
                    flags: shield_flag::ONCE,
                };
                let mut words = [0u16; SHIELD_WORDS];
                assert!(shield_to_words(&sh, &mut words));
                let b = cx.batch().unwrap();
                cx.emit_with(&Event::new(K::ShieldAdd, b).with_a(0).with_c(row), &words)
                    .unwrap();
                row += 1;
            }
        }
    }
    // Advance into turn 6 (past s0's second turn, turn 5): none of the unused
    // turn-1 shields may carry over to skip turn 5's untap, upkeep, or draw.
    w.drive::<Full>(|g, _| turn_no(g) == 6, |_, _| {});
    let mut tb = 0u32;
    let mut s0_t5 = Vec::new();
    for e in w.log.rows() {
        if e.event_kind() == Some(K::TurnBegin) {
            tb += 1;
        } else if tb == 5 && e.event_kind() == Some(K::StepBegin) {
            s0_t5.push(e.c() as u8);
        }
    }
    assert!(s0_t5.contains(&0), "untap step on turn 5 not skipped: {s0_t5:?}");
    assert!(s0_t5.contains(&1), "upkeep step on turn 5 not skipped: {s0_t5:?}");
    assert!(s0_t5.contains(&2), "draw step on turn 5 not skipped: {s0_t5:?}");
}
