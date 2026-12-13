//! Minimal four-seat harness for single-card attachment tests in
//! `real_attached.rs`.

use gx_bench::real::RealBook;
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step, step as turn_step,
};
use gx_core::legal::operand::Action;
use gx_core::legal::{self, arg_of, class, class_of};
use gx_state::event::{EmitStore, Event, EventKind};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// Object codes in a target `Choose` list start here (seats below).
const SLOT_BASE: u32 = legal::operand::OBJECT_BASE;
/// Copies of each basic land each seat puts onto the battlefield.
const LANDS: usize = 3;

/// A legal list, held without allocating (the allocator is armed).
#[derive(Clone, Copy)]
pub(crate) struct List {
    c: [u32; 256],
    n: usize,
}

impl core::ops::Deref for List {
    type Target = [u32];
    fn deref(&self) -> &[u32] {
        &self.c[..self.n]
    }
}

/// The source slot of a cast or activation code.
pub(crate) fn source(code: u32) -> u16 {
    match legal::operand::decode(code) {
        Action::Cast { slot, .. } | Action::Activate { slot, .. } => slot,
        _ => u16::MAX,
    }
}

pub(crate) struct World {
    pub(crate) g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: RealBook,
    /// The first basic land's card id (five follow, WUBRG).
    land: u16,
}

impl World {
    /// Four seats, each library cycling the program's card ids, paid
    /// automatically (05 "Automatic payment").
    pub(crate) fn new(book: RealBook, land: u16) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            land,
        };
        w.g.set_rng(&Xoshiro256::from_seed(11));
        let ids = w.book.len() as u16;
        let deck: Vec<u16> = (0..90).map(|i| 1 + (i % ids)).collect();
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| {
            game::start_with(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
                game::Options { autopay: true },
            )
            .unwrap();
        });
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    pub(crate) fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }
    /// The posing frame's legal list.
    pub(crate) fn list(&mut self, d: &Decision) -> List {
        let mut out = [0u32; 256];
        let n = self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let mut sink = legal::Sink::all(&mut out);
            legal::enumerate(cx, f, d.kind, &mut sink);
            sink.count() as usize
        });
        List {
            c: out,
            n: n.min(256).min(usize::from(d.count)),
        }
    }
    /// The live reference of `slot`.
    pub(crate) fn obj(&self, slot: u16) -> Ref {
        Ref {
            slot,
            incarnation: self.g.slots[usize::from(slot)].incarnation,
        }
    }
    /// Moves the first card `card` of seat `s`'s library to zone `to`.
    pub(crate) fn put(&mut self, s: u8, card: u16, to: u8) -> Ref {
        self.with(|cx| {
            let r = cx.g.regions();
            let slot = *zone::segment(r.order, r.zones, r.index, zone::library(usize::from(s)))
                .iter()
                .find(|&&x| r.slots[x as usize].card == card)
                .expect("the card is in the library");
            let o = Ref {
                slot,
                incarnation: r.slots[slot as usize].incarnation,
            };
            let b = cx.batch().unwrap();
            let dest = pack_dest(to, Pos::Top);
            cx.emit_with(&Event::zone_move(b, o.to_u32(), dest, Cause::Effect), &[])
                .unwrap()
        })
    }
    /// [`LANDS`] of each basic land onto the battlefield, every seat.
    pub(crate) fn lands(&mut self) {
        for s in 0..4u8 {
            for id in self.land..self.land + 5 {
                for _ in 0..LANDS {
                    self.put(s, id, zone::battlefield(4));
                }
            }
        }
    }
    /// Moves `o` to its owner's graveyard by an effect.
    pub(crate) fn bury(&mut self, o: Ref) {
        let gy = zone::graveyard(usize::from(self.g.slots[usize::from(o.slot)].owner()));
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, o.to_u32(), pack_dest(gy, Pos::Top), Cause::Effect);
            cx.emit_with(&ev, &[]).unwrap();
        });
    }
    /// Attaches `a` to `host` by an effect (CR 701.3a).
    pub(crate) fn attach(&mut self, a: Ref, host: Ref) {
        self.with(|cx| {
            let ev = Event::new(EventKind::Attach, 0)
                .with_a(a.to_u32())
                .with_b(host.to_u32());
            cx.emit(&ev).unwrap();
        });
    }
    /// Passes priority once (the next seat's priority runs the
    /// state-based checks, CR 704.3).
    pub(crate) fn pass(&mut self) {
        let Outcome::Decision(d) = self.step() else {
            panic!("no decision")
        };
        assert_eq!(d.kind, DecisionKind::Priority);
        self.apply(&d, 0);
    }
    /// Power, toughness and controller of `o` after the layer walk.
    pub(crate) fn chars(&mut self, o: Ref) -> (i16, i16, u8) {
        self.with(|cx| {
            cx.pull(ViewId::Chars).unwrap();
            let v = cx.d.view();
            let s = usize::from(o.slot);
            (
                chars::power(&v, s).unwrap(),
                chars::toughness(&v, s).unwrap(),
                chars::get(&v, s).unwrap().controller(),
            )
        })
    }
    pub(crate) fn zone_of(&self, o: Ref) -> u8 {
        self.g.slots[usize::from(o.slot)].zone
    }
    pub(crate) fn attached(&self, o: Ref) -> u32 {
        self.g.slots[usize::from(o.slot)].attached
    }
    /// The current active player's seat.
    pub(crate) fn active(&self) -> u8 {
        self.g.header.seat_fields[2]
    }
    /// Passes through the rest of `seat`'s current turn and across every
    /// other seat's turn until `seat` has priority in its next main phase,
    /// calling `check` at every decision on a turn whose active player is
    /// not `seat`. Asserts both an opponent and `seat` held priority during
    /// those turns.
    pub(crate) fn across_other_turns(
        &mut self,
        seat: u8,
        mut check: impl FnMut(&Self, &Decision, &List),
    ) {
        let mut left = false;
        let mut foe_prio = false;
        let mut own_prio = false;
        let mut o = self.step();
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            let active = self.active();
            if active != seat {
                left = true;
            } else if left
                && d.kind == DecisionKind::Priority
                && d.seat == seat
                && self.g.turn_plan.cursor == turn_step::id::MAIN1
            {
                assert!(
                    foe_prio && own_prio,
                    "both an opponent and seat {seat} must receive priority on another seat's turn"
                );
                return;
            }
            let l = self.list(&d);
            if active != seat {
                if d.kind == DecisionKind::Priority {
                    if d.seat == seat {
                        own_prio = true;
                    } else {
                        foe_prio = true;
                    }
                }
                check(self, &d, &l);
            }
            let find = |c: u8| l.iter().position(|&x| class_of(x) == c);
            let at = match d.kind {
                DecisionKind::Mulligan => find(class::KEEP).unwrap_or(0),
                DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => {
                    find(class::DONE).unwrap_or(0)
                }
                _ => 0,
            };
            o = self.apply(&d, at as u16);
        }
        panic!("never returned to seat {seat}'s main phase");
    }
    /// Steps from the current state to the first priority decision listing
    /// a `class` action; every seat keeps its hand and declares no attack
    /// or block. `setup` runs once, at the first priority. For an
    /// activation the active seat taps its lands first (CR 605.3a).
    pub(crate) fn until(&mut self, class: u8, setup: impl FnOnce(&mut Self)) -> (Decision, List) {
        let mut setup = Some(setup);
        let mut o = self.step();
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            let l = self.list(&d);
            let find = |c: u8| l.iter().position(|&x| class_of(x) == c);
            let at = match d.kind {
                DecisionKind::Mulligan => find(class::KEEP).unwrap_or(0),
                DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => {
                    find(class::DONE).unwrap_or(0)
                }
                DecisionKind::Priority => {
                    if let Some(f) = setup.take() {
                        f(self);
                    }
                    let l = self.list(&d);
                    if l.iter().any(|&c| class_of(c) == class) {
                        return (d, l);
                    }
                    let active = self.active();
                    let tap = l.iter().position(|&c| class_of(c) == class::MANA);
                    match tap {
                        Some(i) if class == class::ACTIVATE && d.seat == active => i,
                        _ => 0,
                    }
                }
                _ => 0,
            };
            o = self.apply(&d, at as u16);
        }
        panic!("no action of class {class:#x} offered");
    }
    /// Answers `d` with `i`, then passes every priority until the stack is
    /// empty; answers a mana window with `DONE` (the pool pays).
    pub(crate) fn resolve(&mut self, d: &Decision, i: u16) {
        let mut o = self.apply(d, i);
        for _ in 0..64 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            let l = self.list(&d);
            let stack = self.g.zones[zone::stack(4) as usize].len;
            if d.kind == DecisionKind::Priority && stack == 0 {
                return;
            }
            let at = l
                .iter()
                .position(|&c| class_of(c) == class::DONE)
                .unwrap_or(0);
            o = self.apply(&d, at as u16);
        }
        panic!("the stack never emptied");
    }
    /// The entry of `l` whose class is `c` and whose source is card `card`.
    pub(crate) fn action(&self, l: &[u32], c: u8, card: u16) -> Option<u16> {
        l.iter()
            .position(|&x| {
                class_of(x) == c
                    && self
                        .g
                        .slots
                        .get(usize::from(source(x)))
                        .is_some_and(|s| s.card == card)
            })
            .map(|i| i as u16)
    }
    /// The object slots a target `Choose` list offers.
    pub(crate) fn offered(&mut self, d: &Decision) -> List {
        let l = self.list(d);
        let mut out = List { c: [0; 256], n: 0 };
        for &c in l.iter().filter(|&&c| arg_of(c) >= SLOT_BASE) {
            out.c[out.n] = arg_of(c) - SLOT_BASE;
            out.n += 1;
        }
        out
    }
    /// Answers a target `Choose` with the object in `slot`, then resolves.
    pub(crate) fn target(&mut self, d: &Decision, slot: u16) {
        let at = self
            .list(d)
            .iter()
            .position(|&c| arg_of(c) == SLOT_BASE + u32::from(slot))
            .expect("the object is offered");
        self.resolve(d, at as u16);
    }
}

pub(crate) fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}
