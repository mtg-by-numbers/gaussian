//! The "echo due" mark (CR 702.30a, 603.4): written on entering and on a
//! control change for a face with the echo entry flag, read by `cond::ECHO`,
//! and set `ASKED` when the echo trigger is put. No other face writes one.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::act::{self, echo};
use gx_core::control::follow;
use gx_core::control::{Ctx, Env, StoreRng};
use gx_prog::enter::{Entry, flags};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::facts;
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

/// A creature whose face carries the echo entry flag.
const ECHO_CARD: u16 = 10;
/// A creature with no entry flags.
const PLAIN: u16 = 11;
/// The routines of the control effects the test adds, one per seat.
const RT_STEAL: u16 = 7;

struct Book;

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        (routine == RT_STEAL && part == 0).then_some(Part {
            ext: 0,
            layer: layer::L2,
            op: Op::Control,
            arg: Part::EFFECT_CONTROLLER,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }
    fn has_entries(&self) -> bool {
        true
    }
    fn entry(&self, card: u16, _: u8) -> Entry {
        match card {
            ECHO_CARD => Entry {
                flags: flags::ECHO,
                ..Entry::NONE
            },
            _ => Entry::NONE,
        }
    }
}

static BOOK: Book = Book;

struct Log(Vec<Event>);

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if self.0.len() < self.0.capacity() {
            self.0.push(*ev);
        }
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Log,
    next_slot: u16,
    next_ce: u32,
}

impl W {
    fn new() -> W {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 4;
        g.set_rng(&Xoshiro256::from_seed(3));
        W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log(Vec::with_capacity(4096)),
            next_slot: 0,
            next_ce: 0,
        }
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, &BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut env,
        );
        f(&mut cx)
    }

    /// A card of `owner` in `to`, made as a token-less create.
    fn put(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let slot = self.next_slot;
        self.next_slot += 1;
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(to, Pos::Top), Cause::Create)
            .with_b(u32::from(card) | (u32::from(owner) << 24));
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).expect("create")
    }

    /// Moves `o` to zone `to` through `act` (the entering path runs).
    fn go(&mut self, o: ObjRef, to: u8) -> ObjRef {
        let ev = Event::zone_move(0, o.to_u32(), pack_dest(to, Pos::Top), Cause::Effect);
        let mut pcx = PullCx::new(&BOOK, &mut *self.x);
        let r = act::act::<Full, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut pcx,
            &[ev],
            &[],
            &[],
        );
        assert!(r.is_ok(), "act refused");
        ObjRef {
            slot: o.slot,
            incarnation: zone::next_incarnation(o.incarnation),
        }
    }

    fn bf(&mut self, card: u16, owner: u8) -> ObjRef {
        let o = self.put(card, owner, zone::library(owner.into()));
        self.go(o, zone::battlefield(4))
    }

    /// A control effect that hands `target` to `seat`, later than any before.
    fn steal(&mut self, target: ObjRef, seat: u8) {
        let k = self.next_ce;
        self.next_ce += 1;
        let mut rec = CeRecord {
            src: target.to_u32(),
            scope: target.to_u32(),
            routine: RT_STEAL,
            layer: layer::L2,
            dur_kind: dur::INDEFINITE,
            ..CeRecord::ZERO
        };
        rec.set_controller(seat);
        rec.set_flags(ce_flag::LOCKED);
        let mut words = [0u16; RECORD_WORDS];
        assert!(record_to_words(&rec, &mut words));
        let ev = Event::new(K::CeAdd, 0).with_c(k);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &words).expect("ce");
    }

    fn sync(&mut self) {
        self.with(|cx| follow::sync(cx).expect("sync"));
    }

    /// The echo mark of `o` as `seat + 1 | ASKED << 4` (empty with no seat
    /// fact), read from its facts word (D-ARCH1).
    fn marks(&mut self, o: ObjRef) -> Vec<u16> {
        let w = self.g.regions().facts[usize::from(o.slot)];
        let seat = facts::get(w, facts::ECHO_SEAT) as u16;
        if seat == 0 {
            return Vec::new();
        }
        vec![
            seat | if facts::get(w, facts::ECHO_ASKED) != 0 {
                ASKED
            } else {
                0
            },
        ]
    }

    /// Rows the log holds that write an echo fact, and no `LinkSet` at all.
    fn echo_rows(&self) -> usize {
        assert!(
            self.log
                .0
                .iter()
                .all(|e| e.event_kind() != Some(K::LinkSet)),
            "an echo mark is no link row"
        );
        self.log
            .0
            .iter()
            .filter(|e| matches!(e.event_kind(), Some(K::Designate | K::Undesignate)))
            .filter(|e| {
                matches!(
                    (e.c() & 0xff) as u8,
                    facts::id::ECHO_SEAT | facts::id::ECHO_ASKED
                )
            })
            .count()
    }
}

/// The marks' "asked" bit as `marks` renders it.
const ASKED: u16 = 1 << 4;

/// CR 702.30a: an echo permanent that enters is due for the controller it
/// entered under, and no one else.
#[test]
fn entering_writes_a_mark_for_the_controller() {
    let mut w = W::new();
    let o = w.bf(ECHO_CARD, 2);
    assert_eq!(w.marks(o), vec![3], "seat 2 + 1, not asked");
    assert!(echo::due(&mut *w.g, o.to_u32(), 2));
    assert!(!echo::due(&mut *w.g, o.to_u32(), 1));
}

/// CR 702.30a, 613.1b: two control changes leave the last seat, whose question has not been asked; even when it had been.
#[test]
fn two_control_changes_leave_one_fresh_row() {
    let mut w = W::new();
    let o = w.bf(ECHO_CARD, 0);
    w.steal(o, 1);
    w.sync();
    assert_eq!(w.marks(o), vec![2]);
    w.with(|cx| {
        let b = cx.batch().unwrap();
        echo::ask(cx, o.to_u32(), b).unwrap();
    });
    assert_eq!(w.marks(o), vec![2 | ASKED]);
    w.steal(o, 3);
    w.sync();
    assert_eq!(w.marks(o), vec![4], "last seat, asked clear");
    assert!(echo::due(&mut *w.g, o.to_u32(), 3));
    assert!(!echo::due(&mut *w.g, o.to_u32(), 1));
}

/// CR 400.7: an echo permanent that leaves and returns is a new object with
/// a fresh mark; the old object's is not due.
#[test]
fn a_returning_permanent_has_a_fresh_mark() {
    let mut w = W::new();
    let first = w.bf(ECHO_CARD, 1);
    w.with(|cx| {
        let b = cx.batch().unwrap();
        echo::ask(cx, first.to_u32(), b).unwrap();
    });
    let yard = w.go(first, zone::graveyard(1));
    let second = w.go(yard, zone::battlefield(4));
    assert_ne!(first, second);
    assert_eq!(w.marks(second), vec![2], "fresh and not asked");
    assert!(echo::due(&mut *w.g, second.to_u32(), 1));
    assert!(!echo::due(&mut *w.g, first.to_u32(), 1));
}

/// A face with no echo entry flag writes no echo row on entering or on a
/// control change.
#[test]
fn a_plain_face_writes_no_mark() {
    let mut w = W::new();
    let o = w.bf(PLAIN, 0);
    w.steal(o, 2);
    w.sync();
    assert_eq!(w.echo_rows(), 0);
    assert!(w.marks(o).is_empty());
    assert!(!echo::due(&mut *w.g, o.to_u32(), 2));
}

/// Putting the trigger sets `ASKED` and keeps the seat; a source that has
/// left writes nothing and does not error.
#[test]
fn asking_sets_the_bit_and_a_departed_source_writes_nothing() {
    let mut w = W::new();
    let o = w.bf(ECHO_CARD, 3);
    w.with(|cx| {
        let b = cx.batch().unwrap();
        echo::ask(cx, o.to_u32(), b).unwrap();
    });
    let m = w.marks(o)[0];
    assert_eq!(m & 15, 4, "seat unchanged");
    assert_ne!(m & ASKED, 0);
    assert!(!echo::due(&mut *w.g, o.to_u32(), 3));

    let gone = w.go(o, zone::graveyard(3));
    let _ = gone;
    let before = w.echo_rows();
    w.with(|cx| {
        let b = cx.batch().unwrap();
        assert!(echo::ask(cx, o.to_u32(), b).is_ok());
    });
    assert_eq!(w.echo_rows(), before, "no echo row for a departed source");
}
