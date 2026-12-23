//! The `Choose` frame collects every pick in its pick set and delivers them
//! all at once when the last seat is done: an APNAP discard moves no card
//! until every seat has chosen, and then all in one batch (CR 101.4, 514.1;
//! D4); a picked object is not offered again; `DONE` once `min` picks are
//! made; a phased-out permanent is not a candidate (702.26b); a chooser past
//! the game's seats is refused and the APNAP wrap test cannot underflow.
//! Every run is armed and allocates nothing.

gx_alloc::install!();

use gx_core::control::{Env, StoreRng};
use gx_view::derive::NoProgram;

use gx_core::control::choose;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Outcome, StepError, apply, step};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, Journal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};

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

fn ctx_do<R>(
    w: &mut World<Log>,
    f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R,
) -> R {
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &NoProgram, &mut *w.x);
    let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
    f(&mut cx)
}

/// Answers `dec` with the legal entry whose code is `want`.
fn answer(w: &mut World<Log>, dec: &Decision, want: u32) -> Outcome {
    let i = ctx_do(w, |cx| {
        let f = cx.frame(dec.frame).unwrap();
        (0..dec.count as u32)
            .find(|&i| gx_core::legal::nth(cx, f, dec.kind, i) == Some(want))
            .unwrap()
    });
    apply::<Full, dyn FullLog, St, StoreRng>(
        &mut w.g,
        &mut w.d,
        &mut w.log,
        &mut Env::new(&mut StoreRng, &NoProgram, &mut *w.x),
        dec.tag,
        i as u16,
    )
    .unwrap()
}

/// Pushes a `Choose` over the priority decision `first` (answered first),
/// delivering to its `Step` frame.
fn pose(w: &mut World<Log>, first: &Decision, spec: impl FnOnce(u16) -> choose::Spec) {
    ctx_do(w, |cx| {
        let step_at = cx.frame(first.frame).unwrap().below;
        cx.answer(first.frame, 0).unwrap();
        choose::push(cx, &spec(step_at)).unwrap();
    });
}

fn discards(log: &[Event]) -> Vec<(usize, u16)> {
    log.iter()
        .enumerate()
        .filter(|(_, e)| e.event_kind() == Some(K::ZoneMove) && e.cause == Cause::Discard as u8)
        .map(|(i, e)| (i, e.batch))
        .collect()
}

/// Each seat discards one card, APNAP: no card moves while seats are still
/// choosing, then all four move together, in the step's one batch, after
/// the last seat's answer (CR 101.4, 514.1; D4).
#[test]
fn an_apnap_discard_moves_every_card_at_once_after_the_last_choice() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Full, Log>(17, Log::new());
    let armed = gx_alloc::check::arm();
    let first = w.drive::<Full>(|_, d| d.kind == DecisionKind::Priority, |_, _| {});
    let from = w.log.n;
    pose(&mut w, &first, |dest| choose::Spec {
        kind: choose::kind::HAND,
        seat: first.seat,
        min: 1,
        max: 1,
        apnap: true,
        dest,
        reg: 0,
    });
    let mut moved_early = 0;
    w.drive::<Full>(
        |_, d| d.kind == DecisionKind::Priority,
        |cx, _| {
            let r = cx.g.regions();
            moved_early += (0..4)
                .map(|s| zone::segment(r.order, r.zones, r.index, zone::hand(s)).len())
                .filter(|&n| n != 7)
                .count();
        },
    );
    assert_eq!(armed.disarm(), 0);
    assert_eq!(moved_early, 0, "no hand changes while seats choose");
    let log = &w.log.rows()[from..];
    let d = discards(log);
    assert_eq!(d.len(), 4);
    assert!(d.iter().all(|&(_, b)| b == d[0].1), "one batch");
    let last_answer = log
        .iter()
        .rposition(|e| e.event_kind() == Some(K::ChoiceMade))
        .unwrap();
    assert!(d[0].0 > last_answer, "delivered after the last answer");
    for seat in 0..4 {
        assert_eq!(w.g.zone_slots(zone::hand(seat)).len(), 6);
    }
}

/// One to two picks: after the first pick the picked card is no longer
/// offered and `DONE` is; `DONE` then delivers the one pick.
#[test]
fn a_picked_card_is_not_offered_again_and_done_follows_the_minimum() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Full, Log>(19, Log::new());
    let armed = gx_alloc::check::arm();
    let first = w.drive::<Full>(|_, d| d.kind == DecisionKind::Priority, |_, _| {});
    let s = first.seat;
    let from = w.log.n;
    pose(&mut w, &first, |dest| choose::Spec {
        kind: choose::kind::HAND,
        seat: s,
        min: 1,
        max: 2,
        apnap: false,
        dest,
        reg: 0,
    });
    let o = step::<Full, dyn FullLog, St, StoreRng>(
        &mut w.g,
        &mut w.d,
        &mut w.log,
        &mut Env::new(&mut StoreRng, &NoProgram, &mut *w.x),
    )
    .unwrap();
    let Outcome::Decision(d1) = o else {
        panic!("{o:?}")
    };
    assert_eq!(
        (d1.kind, d1.count),
        (DecisionKind::Choose, 7),
        "no done at zero picks"
    );
    let card = w.g.zone_slots(zone::hand(s as usize))[0];
    let o = answer(
        &mut w,
        &d1,
        gx_core::legal::code(
            gx_core::legal::class::CHOOSE,
            gx_core::legal::operand::OBJECT_BASE + card as u32,
        ),
    );
    let Outcome::Decision(d2) = o else {
        panic!("{o:?}")
    };
    assert_eq!(
        (d2.kind, d2.count),
        (DecisionKind::Choose, 7),
        "six cards and done"
    );
    let offered = ctx_do(&mut w, |cx| {
        let f = cx.frame(d2.frame).unwrap();
        (0..d2.count as u32).any(|i| {
            gx_core::legal::nth(cx, f, d2.kind, i)
                == Some(gx_core::legal::code(
                    gx_core::legal::class::CHOOSE,
                    gx_core::legal::operand::OBJECT_BASE + card as u32,
                ))
        })
    });
    assert!(!offered, "a picked card is not offered again");
    assert_eq!(
        w.g.zone_slots(zone::hand(s as usize)).len(),
        7,
        "nothing moved yet"
    );
    let o = answer(
        &mut w,
        &d2,
        gx_core::legal::code(gx_core::legal::class::DONE, 0),
    );
    assert!(matches!(o, Outcome::Decision(d) if d.kind == DecisionKind::Priority));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(discards(&w.log.rows()[from..]).len(), 1);
    assert_eq!(w.g.zone_slots(zone::graveyard(s as usize)), &[card]);
}

/// A permanent choice offers the chooser's phased-in permanents only
/// (CR 702.26b), with `DONE` at zero picks.
#[test]
fn a_phased_out_permanent_is_not_a_candidate() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Full, Log>(23, Log::new());
    let first = w.drive::<Full>(|_, d| d.kind == DecisionKind::Priority, |_, _| {});
    let s = first.seat as usize;
    let mut on = Vec::with_capacity(2);
    ctx_do(&mut w, |cx| {
        let b = cx.batch().unwrap();
        for _ in 0..2 {
            let slot = {
                let r = cx.g.regions();
                zone::segment(r.order, r.zones, r.index, zone::hand(s))[0]
            };
            let inc = cx.g.regions().slots[slot as usize].incarnation;
            let o = ObjRef {
                slot,
                incarnation: inc,
            };
            let to = pack_dest(zone::battlefield(4), Pos::Top);
            on.push(
                cx.emit_with(&Event::zone_move(b, o.to_u32(), to, Cause::Effect), &[])
                    .unwrap(),
            );
        }
    });
    // Phasing has no fold yet: the test writes the status bit directly.
    w.g.regions().slots[on[1].slot as usize].status |= status::PHASED_OUT;
    let armed = gx_alloc::check::arm();
    pose(&mut w, &first, |dest| choose::Spec {
        kind: choose::kind::PERMANENT,
        seat: s as u8,
        min: 0,
        max: 1,
        apnap: false,
        dest,
        reg: 0,
    });
    let o = step::<Full, dyn FullLog, St, StoreRng>(
        &mut w.g,
        &mut w.d,
        &mut w.log,
        &mut Env::new(&mut StoreRng, &NoProgram, &mut *w.x),
    )
    .unwrap();
    assert_eq!(armed.disarm(), 0);
    let Outcome::Decision(d) = o else {
        panic!("{o:?}")
    };
    let codes: Vec<u32> = ctx_do(&mut w, |cx| {
        let f = cx.frame(d.frame).unwrap();
        (0..d.count as u32)
            .filter_map(|i| gx_core::legal::nth(cx, f, d.kind, i))
            .collect()
    });
    use gx_core::legal::operand::OBJECT_BASE;
    use gx_core::legal::{class, code};
    assert_eq!(
        codes,
        vec![
            code(class::CHOOSE, OBJECT_BASE + on[0].slot as u32),
            code(class::DONE, 0)
        ]
    );
}

/// A chooser past the game's seats is refused (its zone numbers would
/// alias shared zones), and the APNAP wrap test takes any seat bytes
/// without under- or overflow.
#[test]
fn bad_seats_are_refused_not_panics() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Full, Log>(29, Log::new());
    let first = w.drive::<Full>(|_, d| d.kind == DecisionKind::Priority, |_, _| {});
    let r = ctx_do(&mut w, |cx| {
        let dest = cx.frame(first.frame).unwrap().below;
        choose::push(
            cx,
            &choose::Spec {
                kind: choose::kind::HAND,
                seat: 4,
                min: 1,
                max: 1,
                apnap: false,
                dest,
                reg: 0,
            },
        )
    });
    assert_eq!(r, Err(StepError::BadSetup));
    // A start byte past every seat (200 at four seats) is taken mod 4.
    assert!(!choose::apnap_done(200, 1, 2, 4));
    assert!(choose::apnap_done(2, 1, 2, 4), "back at the first seat");
    assert!(!choose::apnap_done(250, 255, 0, 4));
    assert!(!choose::has(0xff, 8) && !choose::has(0xff, 255) && choose::has(0x80, 7));
}
