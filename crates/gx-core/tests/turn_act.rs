//! Turn-based actions and frame events through `act` (D4; AUDIT-w4 W4-2,
//! W4-8, W4-9, W4-16): a draw replacement applies
//! to the draw-step draw (CR 614.1a, 504.1), "skip your step" drops the step
//! (614.10, 614.10a), a skip drops the seat's next turn of either kind
//! (500.11), a departed seat's queued extra turn is dropped (800.4j),
//! "until end of turn" ends with the damage in one cleanup batch (514.2) and
//! "until your next turn" as that turn begins (611.2). Every run is armed
//! and allocates nothing.

gx_alloc::install!();

use gx_core::control::{Env, StoreRng};
use gx_view::derive::NoProgram;

use gx_core::control::game::{self, Setup};

use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Outcome, apply, step};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, Journal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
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

use gx_state::event::emit::{RECORD_WORDS, dur, record_to_words};
use gx_state::store::d06_layers::CeRecord;
use gx_view::repl_index::stub;

fn with_cx<R>(
    w: &mut World<Log>,
    f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R,
) -> R {
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &NoProgram, &mut *w.x);
    let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
    f(&mut cx)
}

/// Creates card `card` on the battlefield under `owner`'s control.
fn on_battlefield(w: &mut World<Log>, card: u16, owner: u8) -> ObjRef {
    let slot = (0..w.g.slots.len())
        .find(|&i| zone::bit(&w.g.free, i))
        .unwrap() as u32;
    let ev = Event::zone_move(
        0,
        slot,
        pack_dest(zone::battlefield(4), Pos::Top),
        Cause::Create,
    )
    .with_b(card as u32 | (owner as u32) << 24);
    let o = with_cx(w, |cx| {
        let b = cx.batch().unwrap();
        emit(cx, Event { batch: b, ..ev })
    });
    w.g.slots[o.slot as usize].set_controller(owner);
    o
}

fn inject(w: &mut World<Log>, evs: &[Event]) {
    with_cx(w, |cx| {
        let b = cx.batch().unwrap();
        for e in evs {
            emit(cx, Event { batch: b, ..*e });
        }
    });
}

fn first_priority(w: &mut World<Log>) -> u8 {
    w.drive::<Full>(|_, d| d.kind == DecisionKind::Priority, |_, _| {})
        .seat
}

/// CR 614.1a, 504.1 (W4-2): a "draw two instead" replacement under the
/// active seat applies to its draw-step draw, which now goes through `act`.
#[test]
fn the_draw_step_draw_is_replaced() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Full, Log>(41, Log::new());
    let armed = gx_alloc::check::arm();
    let s0 = first_priority(&mut w);
    let pre = w.log.rows().len();
    armed.disarm();
    on_battlefield(&mut w, stub::DRAW_TWO, s0);
    let armed = gx_alloc::check::arm();
    w.drive::<Full>(|g, _| turn_no(g) == 2, |_, _| {});
    assert_eq!(armed.disarm(), 0);
    let draws: Vec<_> = w.log.rows()[pre..]
        .iter()
        .filter(|e| e.event_kind() == Some(K::Draw))
        .map(|e| (e.seat(), e.batch))
        .collect();
    assert_eq!(draws.len(), 2, "one draw replaced by two: {draws:?}");
    assert!(
        draws.iter().all(|&(s, _)| s == s0) && draws[0].1 != draws[1].1,
        "one player's, one made after the other (CR 121.2): {draws:?}"
    );
}

/// CR 614.10, 614.10a (W4-2): "skip your steps" drops the seat's
/// `StepBegin`s, so its untap step does not happen: its tapped permanent
/// stays tapped and no `Untap`, no turn-based action and no priority come in
/// its turn.
#[test]
fn a_dropped_step_begin_skips_the_step() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Full, Log>(43, Log::new());
    let s0 = first_priority(&mut w);
    let s1 = (s0 + 1) % 4;
    on_battlefield(&mut w, stub::SKIP_STEP, s1);
    let land = on_battlefield(&mut w, 7, s1);
    inject(&mut w, &[Event::tap(0, land.to_u32())]);
    let pre = w.log.rows().len();
    let armed = gx_alloc::check::arm();
    w.drive::<Full>(|g, _| turn_no(g) == 3, |_, _| {});
    assert_eq!(armed.disarm(), 0);
    let t = turns(&w.log.rows()[pre..]);
    let mine = t.iter().find(|t| t.0 == s1).expect("seat 1's turn");
    assert!(mine.2.is_empty(), "no step begins: {:?}", mine.2);
    assert_ne!(
        w.g.slots[land.slot as usize].status & zone::status::TAPPED,
        0
    );
    assert!(
        where_(&w.log.rows()[pre..], K::Untap).next().is_none(),
        "nothing untaps"
    );
}

/// CR 500.11 (W4-9, F9): "skip your next turn" drops the seat's next turn
/// of either kind, here a queued extra turn: `DropTurn`, no `TurnBegin`, the
/// bit and the queue clear, and the normal order goes on.
#[test]
fn a_skip_drops_the_next_extra_turn() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Full, Log>(47, Log::new());
    let s0 = first_priority(&mut w);
    let bit = gx_core::control::turn::skip::TURN as u32;
    inject(
        &mut w,
        &[
            Event::new(K::AddTurn, 0).with_seat(s0),
            Event::new(K::SkipNext, 0).with_seat(s0).with_c(bit),
        ],
    );
    let armed = gx_alloc::check::arm();
    w.drive::<Full>(|g, _| turn_no(g) == 3, |_, _| {});
    assert_eq!(armed.disarm(), 0);
    let t = turns(w.log.rows());
    let seats: Vec<_> = t.iter().map(|t| (t.0, t.1)).collect();
    assert_eq!(
        seats,
        [(s0, false), ((s0 + 1) % 4, false), ((s0 + 2) % 4, false)]
    );
    assert_eq!(where_(w.log.rows(), K::DropTurn).count(), 1);
    assert_eq!(w.g.turn_plan.n_extra(), 0);
    assert!(w.g.turn_plan.skips.iter().all(|&b| b == 0));
}

/// CR 800.4j (W4-8, F14): a queued extra turn of a seat that has left is
/// dropped; that seat takes no turn and draws nothing.
#[test]
fn a_departed_seats_extra_turn_is_dropped() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Full, Log>(53, Log::new());
    let s0 = first_priority(&mut w);
    let s1 = (s0 + 1) % 4;
    inject(
        &mut w,
        &[
            Event::new(K::AddTurn, 0).with_seat(s1),
            Event::new(K::SeatLeaves, 0).with_b(1 << s1),
        ],
    );
    let pre = w.log.rows().len();
    let armed = gx_alloc::check::arm();
    w.drive::<Full>(|g, _| turn_no(g) == 4, |_, _| {});
    assert_eq!(armed.disarm(), 0);
    let log = &w.log.rows()[pre..];
    let t = turns(log);
    assert!(t.iter().all(|t| t.0 != s1), "{t:?}");
    assert_eq!(
        log.iter()
            .filter(|e| e.event_kind() == Some(K::DropTurn))
            .count(),
        1
    );
    assert!(
        log.iter()
            .filter(|e| e.event_kind() == Some(K::Draw))
            .all(|e| e.seat() != s1)
    );
}

fn add_ce(w: &mut World<Log>, k: u32, kind: u8, ctl: u8) {
    let mut r = CeRecord {
        dur_kind: kind,
        ..CeRecord::ZERO
    };
    r.set_controller(ctl);
    let mut p = [0u16; RECORD_WORDS];
    assert!(record_to_words(&r, &mut p));
    with_cx(w, |cx| {
        let b = cx.batch().unwrap();
        cx.emit_with(&Event::new(K::CeAdd, b).with_c(k), &p)
            .unwrap();
    });
}

fn ce_live(g: &St, k: usize) -> bool {
    g.ce_free[k / 32] & (1 << (k % 32)) == 0
}

/// CR 514.2 (W4-16): in cleanup, damage is removed and "until end of turn"
/// effects end simultaneously: one batch of `ClearDamage` and `CeEnd`.
#[test]
fn until_end_of_turn_ends_with_the_damage_in_one_batch() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Full, Log>(59, Log::new());
    let s0 = first_priority(&mut w);
    let c = on_battlefield(&mut w, 7, s0);
    inject(
        &mut w,
        &[Event::new(K::MarkDamage, 0).with_a(c.to_u32()).with_c(2)],
    );
    add_ce(&mut w, 0, dur::END_OF_TURN, s0);
    assert!(ce_live(&w.g, 0));
    let armed = gx_alloc::check::arm();
    w.drive::<Full>(|g, _| turn_no(g) == 2, |_, _| {});
    assert_eq!(armed.disarm(), 0);
    let log = w.log.rows();
    let clear: Vec<_> = where_(log, K::ClearDamage)
        .map(|(_, s, e)| (s, e.batch))
        .collect();
    let end: Vec<_> = where_(log, K::CeEnd)
        .map(|(_, s, e)| (s, e.batch, e.c()))
        .collect();
    assert_eq!(clear.len(), 1);
    assert_eq!(
        end,
        [(id::CLEANUP, clear[0].1, 0)],
        "same batch as the damage"
    );
    assert!(!ce_live(&w.g, 0));
}

/// CR 611.2, 302.6 (W4-16; w5-attach3 "Not done" 3): "until your next turn"
/// ends as that seat's next turn begins, in a `CeEnd` batch right after its
/// `TurnBegin` and before any step of the turn: a turn that a replacement
/// dropped ends no duration, so the end waits for the turn number to move
/// (CR 614.10, 611.2; #426).
#[test]
fn until_your_next_turn_ends_as_it_begins() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Full, Log>(61, Log::new());
    let s0 = first_priority(&mut w);
    let s1 = (s0 + 1) % 4;
    add_ce(&mut w, 0, dur::UNTIL_YOUR_NEXT_TURN, s1);
    let pre = w.log.rows().len();
    let armed = gx_alloc::check::arm();
    w.drive::<Full>(|g, _| turn_no(g) == 3, |_, _| {});
    assert_eq!(armed.disarm(), 0);
    let log = &w.log.rows()[pre..];
    let at = log
        .iter()
        .position(|e| e.event_kind() == Some(K::CeEnd))
        .expect("CeEnd");
    let begin = log[..at]
        .iter()
        .rposition(|e| e.event_kind() == Some(K::TurnBegin))
        .expect("a TurnBegin before");
    assert_eq!(log[begin].seat(), s1);
    assert!(
        log[begin + 1..at]
            .iter()
            .all(|e| e.event_kind() != Some(K::StepBegin))
    );
    assert!(!ce_live(&w.g, 0));
}

/// CR 614.10b: "skip each of your steps; gain 1
/// life instead" replaces every `StepBegin` of the seat with a `GainLife`:
/// the batch emits a row, but no step happens, so the seat's tapped
/// permanent stays tapped and nothing untaps in its turn.
#[test]
fn an_instead_step_begin_skips_the_step() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Full, Log>(43, Log::new());
    let s0 = first_priority(&mut w);
    let s1 = (s0 + 1) % 4;
    on_battlefield(&mut w, stub::SKIP_STEP_GAIN, s1);
    let land = on_battlefield(&mut w, 7, s1);
    inject(&mut w, &[Event::tap(0, land.to_u32())]);
    let life = w.g.seats[s1 as usize].life;
    let pre = w.log.rows().len();
    let armed = gx_alloc::check::arm();
    w.drive::<Full>(|g, _| turn_no(g) == 3, |_, _| {});
    assert_eq!(armed.disarm(), 0);
    let t = turns(&w.log.rows()[pre..]);
    let mine = t.iter().find(|t| t.0 == s1).expect("seat 1's turn");
    assert!(mine.2.is_empty(), "no step begins: {:?}", mine.2);
    assert!(w.g.seats[s1 as usize].life > life, "the instead rows ran");
    assert_ne!(
        w.g.slots[land.slot as usize].status & zone::status::TAPPED,
        0,
        "no untap step happened"
    );
    assert!(
        where_(&w.log.rows()[pre..], K::Untap).next().is_none(),
        "nothing untaps"
    );
}

/// CR 500.11, 103.1: a skipped first turn passes
/// the turn to the next seat in order; the starting seat does not take it
/// again just because the turn number never moved.
#[test]
fn a_skipped_first_turn_passes_to_the_next_seat() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Full, Log>(53, Log::new());
    let bit = gx_core::control::turn::skip::TURN as u32;
    let armed = gx_alloc::check::arm();
    // The first decision comes before any turn (the mulligans).
    w.drive::<Full>(|_, _| true, |_, _| {});
    assert_eq!(turn_no(&w.g), 0, "before the first turn");
    // The `Game` frame (the bottom one) holds the starting seat (CR 103.1).
    let seat = w.g.frames[8];
    inject(
        &mut w,
        &[Event::new(K::SkipNext, 0).with_seat(seat).with_c(bit)],
    );
    w.drive::<Full>(|g, _| turn_no(g) == 2, |_, _| {});
    assert_eq!(armed.disarm(), 0);
    let t = turns(w.log.rows());
    let seats: Vec<_> = t.iter().map(|t| t.0).collect();
    assert_eq!(seats, [(seat + 1) % 4, (seat + 2) % 4], "{seats:?}");
}

/// CR 514.2, 616.1 (fx-turn4 F27 (b)): the cleanup batch that wears effects
/// off holds a `ClearDamage` with an optional replacement (a choice), and 40
/// "until end of turn" records, more than the 32 rows one watch call
/// returns. The batch waits in a `Replace` frame; once it pops, the step
/// runs the stage again, so the 8 records past the first 32 end too. Before
/// the fix the stage was not repeated and they stayed live past the turn.
#[test]
fn a_cleanup_batch_that_waits_on_a_choice_still_ends_every_effect() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Full, Log>(59, Log::new());
    let s0 = first_priority(&mut w);
    let c = on_battlefield(&mut w, 7, s0);
    on_battlefield(&mut w, stub::MAY_KEEP_DAMAGE, s0);
    inject(
        &mut w,
        &[Event::new(K::MarkDamage, 0).with_a(c.to_u32()).with_c(2)],
    );
    const N: usize = 40;
    assert!(w.g.ce.len() >= N, "room for {N} effect records");
    for k in 0..N {
        add_ce(&mut w, k as u32, dur::END_OF_TURN, s0);
    }
    assert!((0..N).all(|k| ce_live(&w.g, k)));
    let mut waited = 0;
    let armed = gx_alloc::check::arm();
    w.drive::<Full>(
        |g, _| turn_no(g) == 2,
        |cx, d| {
            let kind = cx.frame(d.frame).map(|f| f.kind);
            waited += usize::from(kind == Some(gx_core::control::FrameKind::Replace));
        },
    );
    assert_eq!(armed.disarm(), 0);
    // #385 (CR 514.2, 614.5): the damage row is proposed once per cleanup,
    // so its replacement choice is posed exactly once.
    assert_eq!(waited, 1, "the damage-removal choice is posed once");
    let log = w.log.rows();
    let ends: Vec<u32> = where_(log, K::CeEnd).map(|(_, _, e)| e.c()).collect();
    assert_eq!(ends.len(), N, "every record ends once: {ends:?}");
    let batches: std::collections::BTreeSet<u16> =
        where_(log, K::CeEnd).map(|(_, _, e)| e.batch).collect();
    assert!(batches.len() >= 2, "the records span batches: {batches:?}");
    assert!((0..N).all(|k| !ce_live(&w.g, k)), "none left live");
}
