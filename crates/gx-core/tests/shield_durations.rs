//! A shield row's duration decides the point that ends it (07 "Shield
//! lifetime"): the end-of-turn code at cleanup (CR 514.2), "until your next
//! turn" as its controller's turn begins (CR 611.2b), the end-of-combat code
//! as the combat phase does (CR 511.3), and a static row that no clock ends.
//! A row written before durations existed holds 0, the end-of-turn code, so
//! its behaviour is unchanged; the free codes 4 to 15 read as static. A
//! departure ends a row of any duration (CR 800.4a). Every engine call runs
//! armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_state::event::emit::shield_dur;
use gx_state::event::{Event, EventKind as K, emit, emit::EmitStore};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::Source;

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 101;

/// An invented 2/2.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: card as u32,
            ..Face::default()
        }
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _routine: u16, _part: u8) -> Option<Part> {
        None
    }
}

static PROG: Cards = Cards;

/// A `Full` log of fixed size, big enough for a round of four seats.
struct Log {
    ev: [Event; 32768],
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

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

impl W {
    /// A four-seat game at its first priority decision.
    fn new(seed: u64) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 32768],
                n: 0,
            }),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        let o = w.step();
        w.until(o, |_, d| d.kind == DecisionKind::Priority);
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    /// Answers entry 0 until `stop` holds at a decision (returned) or the game ends.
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

    /// Passes until a later `Priority` frame (or any `Sba` decision) is reached.
    fn next_check(&mut self) -> Outcome {
        let Outcome::Decision(d) = self.step() else {
            panic!("no decision");
        };
        let first = self.log.n;
        let o = self.apply(&d, 0);
        self.until(o, |w, d| {
            w.posing(d) == Some(FrameKind::Sba)
                || (d.kind == DecisionKind::Priority && w.log.n > first && w.ran_step(first))
        })
    }

    /// Whether a `StepBegin` was logged since row `from`.
    fn ran_step(&self, from: usize) -> bool {
        self.rows(from, K::StepBegin).next().is_some()
    }

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    /// The rows from index `from` of kind `k` that fit in the log.
    fn rows(&self, from: usize, k: K) -> impl Iterator<Item = &Event> {
        let end = self.log.n.min(self.log.ev.len());
        self.log
            .ev
            .get(from.min(end)..end)
            .unwrap_or(&[])
            .iter()
            .filter(move |e| e.event_kind() == Some(k))
    }

    /// The turns of `seat` that began at or after row `from`.
    fn turn_begins(&self, from: usize, seat: u8) -> usize {
        self.rows(from, K::TurnBegin)
            .filter(|e| e.seat() == seat)
            .count()
    }

    /// The log index of the first row from `from` of kind `k` that `sat` holds.
    fn row_index(&self, from: usize, k: K, sat: impl Fn(&Event) -> bool) -> Option<usize> {
        let end = self.log.n.min(self.log.ev.len());
        let from = from.min(end);
        self.log
            .ev
            .get(from..end)?
            .iter()
            .position(|e| e.event_kind() == Some(k) && sat(e))
            .map(|i| from + i)
    }

    /// Puts `card` onto the battlefield under `owner`; `flags` 1 makes a token.
    fn create(&mut self, card: u16, owner: u8, flags: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(card as u32 | (owner as u32) << 24)
        .with_flags(flags);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    /// The active seat: whose turn the first priority decision belongs to.
    fn active(&self) -> u8 {
        self.g.facts().active
    }

    fn live(&mut self, seat: u8) -> bool {
        self.g.regions().header.seat_fields[4] & 1 << seat == 0
    }

    /// A live shield row with a duration code and a controller nibble.
    fn shield(&mut self, k: usize, recipient: u32, source: u32, expires: u8, controller: u8) {
        let mut sh = Shield {
            recipient,
            source,
            remaining: 3,
            ..Shield::ZERO
        };
        sh.set_expires(expires);
        sh.set_controller(controller);
        self.g.shields[k] = sh;
        self.g.shields_free[k / 32] &= !(1 << (k % 32));
    }

    fn shield_free(&self, k: usize) -> bool {
        self.g.shields_free[k / 32] & 1 << (k % 32) != 0
    }
}

/// CR 514.2, 611.2b: cleanup ends an end-of-turn row and leaves an "until
/// your next turn" row of the seat whose turn it is standing.
#[test]
fn cleanup_ends_the_end_of_turn_row_only() {
    let mut w = W::new(11);
    let me = w.active();
    let bear = w.create(BEAR, me, 0);
    w.shield(0, bear.to_u32(), bear.to_u32(), shield_dur::END_OF_TURN, me);
    w.shield(
        1,
        bear.to_u32(),
        bear.to_u32(),
        shield_dur::UNTIL_YOUR_NEXT_TURN,
        me,
    );
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    let o = w.step();
    let _ = w.until(o, |w, _| w.rows(from, K::TurnBegin).next().is_some());
    assert_eq!(armed.disarm(), 0);
    assert!(
        w.shield_free(0),
        "514.2: the end-of-turn row ends at cleanup"
    );
    assert!(!w.shield_free(1), "611.2b: the next-turn row outlives it");
}

/// CR 611.2b: the next-turn row ends as its controller's own turn begins,
/// with a `ShieldEnd` row after that `TurnBegin`, and not at another
/// seat's turn.
#[test]
fn the_next_turn_row_ends_as_its_own_seat_begins() {
    let mut w = W::new(12);
    let me = w.active();
    let bear = w.create(BEAR, me, 0);
    w.shield(
        0,
        bear.to_u32(),
        bear.to_u32(),
        shield_dur::UNTIL_YOUR_NEXT_TURN,
        me,
    );
    let from = w.log.n;
    let o = w.step();
    let o = w.until(o, |w, _| w.rows(from, K::TurnBegin).next().is_some());
    assert!(
        !w.shield_free(0),
        "another seat's turn begins: the row stays"
    );
    let from = w.log.n;
    let _ = w.until(o, |w, _| w.turn_begins(from, me) > 0);
    assert!(
        w.shield_free(0),
        "its controller's next turn begins: it ends"
    );
    let turn = w
        .row_index(from, K::TurnBegin, |e| e.seat() == me)
        .expect("the controller's TurnBegin");
    let end = w
        .row_index(from, K::ShieldEnd, |e| e.c() == 0)
        .expect("a ShieldEnd row for the row");
    assert!(
        end > turn,
        "the ShieldEnd is staged by the act that follows the TurnBegin"
    );
}

/// STATIC: no clock ends the row, and a departure of its recipient's owner
/// does (CR 800.4a).
#[test]
fn a_static_row_outlives_every_clock_and_ends_on_a_departure() {
    let mut w = W::new(13);
    let me = w.active();
    let lv = (me + 1) % 4;
    let other = w.create(BEAR, me, 0);
    w.shield(0, lv as u32, other.to_u32(), shield_dur::STATIC, me);
    let from = w.log.n;
    let o = w.step();
    let _ = w.until(o, |w, _| w.turn_begins(from, me) > 0);
    assert!(
        !w.shield_free(0),
        "a static row survives a cleanup and a turn start"
    );
    assert_eq!(
        w.turn_begins(from, lv),
        1,
        "the leaver's turn began and ended with the row standing"
    );
    w.em(Event::lose_life(0, lv, 20, 0));
    let armed = gx_alloc::check::arm();
    let _ = w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert!(!w.live(lv));
    assert!(w.shield_free(0), "800.4a: a departure ends it");
}

/// CR 800.4a: the first seat's departure ends the row that protects that seat
/// and no row that names no one recipient (`SEAT_NONE`).
#[test]
fn the_first_seats_departure_ends_its_own_row_and_none_that_names_nobody() {
    let mut w = W::new(13);
    let me = w.active();
    let other = w.create(BEAR, 1, 0);
    let nobody = u32::from(gx_state::event::SEAT_NONE);
    w.shield(0, 0, other.to_u32(), shield_dur::STATIC, 1);
    w.shield(1, nobody, other.to_u32(), shield_dur::STATIC, 1);
    assert!(!w.shield_free(0) && !w.shield_free(1), "seat {me} is active");
    w.em(Event::lose_life(0, 0, 20, 0));
    let _ = w.next_check();
    assert!(!w.live(0));
    assert!(w.shield_free(0), "800.4a: the row that protects seat 0 ends");
    assert!(!w.shield_free(1), "a row for nobody in particular stands");
}

/// CR 400.7, 514.2: the cleanup ends a static row whose recipient no longer
/// resolves, as it ends any row, however long its duration.
#[test]
fn a_static_row_ends_at_cleanup_once_its_recipient_is_gone() {
    let mut w = W::new(16);
    let me = w.active();
    let bear = w.create(BEAR, me, 0);
    w.shield(0, bear.to_u32(), bear.to_u32(), shield_dur::STATIC, me);
    w.em(Event::new(K::MarkDamage, 0).with_a(bear.to_u32()).with_c(2));
    let _ = w.next_check();
    assert!(
        w.g.facts().resolve(bear.to_u32()).is_none(),
        "the 2/2 died to lethal damage"
    );
    let from = w.log.n;
    let o = w.step();
    let _ = w.until(o, |w, _| w.rows(from, K::TurnBegin).next().is_some());
    assert!(w.shield_free(0), "400.7: a stale recipient ends at cleanup");
}

/// CR 511.3: the end-of-combat row ends with the combat phase, before any
/// cleanup, and one made after that phase survives the cleanup.
#[test]
fn an_end_of_combat_row_ends_with_the_phase_not_at_cleanup() {
    let mut w = W::new(14);
    let me = w.active();
    let bear = w.create(BEAR, me, 0);
    w.shield(
        0,
        bear.to_u32(),
        bear.to_u32(),
        shield_dur::END_OF_COMBAT,
        me,
    );
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    let mut o = w.step();
    while !w.shield_free(0) {
        let Outcome::Decision(d) = o else {
            panic!("the game ended before the combat phase did");
        };
        o = w.apply(&d, 0);
    }
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        w.rows(from, K::TurnBegin).count(),
        0,
        "511.3: it ended before any cleanup"
    );
    w.shield(
        1,
        bear.to_u32(),
        bear.to_u32(),
        shield_dur::END_OF_COMBAT,
        me,
    );
    let from = w.log.n;
    let _ = w.until(o, |w, _| w.rows(from, K::TurnBegin).next().is_some());
    assert!(
        !w.shield_free(1),
        "a fresh end-of-combat row outlives the cleanup"
    );
}

/// Codes 4 to 15 are free: a row holding 9 ends by no clock.
#[test]
fn an_unknown_duration_code_is_static() {
    let mut w = W::new(15);
    let me = w.active();
    let bear = w.create(BEAR, me, 0);
    w.shield(0, bear.to_u32(), bear.to_u32(), 9, me);
    let from = w.log.n;
    let o = w.step();
    let _ = w.until(o, |w, _| w.rows(from, K::TurnBegin).next().is_some());
    assert!(!w.shield_free(0), "code 9: no clock ends it");
}

/// A turn start with no live record and no used shield row stages nothing
/// and proposes nothing; a used static row stages nothing either.
#[test]
fn a_turn_start_stages_no_row_when_no_shield_ends() {
    use gx_core::control::step;
    use gx_state::journal::NoJournal;
    use gx_view::derive::NoProgram;

    struct World {
        g: Box<St>,
        d: Box<Dv>,
        x: Box<Scratch>,
    }

    impl World {
        fn new() -> Self {
            Self {
                g: Box::new(St::EMPTY),
                d: Box::new(Dv::ZERO),
                x: Box::new(Scratch::ZERO),
            }
        }

        /// Runs the turn-start stage over seat 0's turn and returns whether
        /// it waits, with the scratch's staged rows left to read.
        fn start(&mut self) -> bool {
            let mut src = StoreRng;
            let mut log = ();
            let mut env = Env::new(&mut src, &NoProgram, &mut *self.x);
            let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(
                &mut *self.g,
                &mut *self.d,
                &mut log,
                &mut env,
            );
            step::end_durations(&mut cx, 0, gx_view::ce::Point::TurnBegins(0)).unwrap()
        }
    }

    let mut w = World::new();
    let armed = gx_alloc::check::arm();
    assert!(!w.start(), "no record, no shield: nothing waits");
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.x.staged[0], Event::ZERO, "nothing staged");
    // A used static row is not a turn-start end: still nothing staged.
    w.g.shields[0] = Shield {
        recipient: 1,
        remaining: 3,
        ..Shield::ZERO
    };
    w.g.shields[0].set_expires(shield_dur::STATIC);
    w.g.shields_free[0] &= !1;
    let armed = gx_alloc::check::arm();
    assert!(!w.start(), "a static row does not end at a turn start");
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.x.staged[0], Event::ZERO, "nothing staged");
}
