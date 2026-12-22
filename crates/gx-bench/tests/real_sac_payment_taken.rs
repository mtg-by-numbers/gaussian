//! A resolving "sacrifice this" payment on the program real games use (`RealBook`), not the
//! scenario runner's wrapper: the ability's controller pays it only while they control the
//! source (CR 701.21a, 118.3). Real cards, by Oracle id. Skips, saying so, when the release is
//! absent.

gx_alloc::install!();

mod pinned_cards;

use gx_bench::real::RealBook;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::PullCx;

type J = NoJournal;

/// An artifact that is sacrificed by its own state trigger at three counters, which its
/// upkeep trigger puts on it; if it is, every nonland permanent is destroyed.
const BOILER: u16 = 1;
/// A creature whose enters trigger takes any permanent until end of turn.
const TAKE: u16 = 2;
const IDS: [&str; 2] = ["fef502af-6e79-4c55-a86a-b45adb3fc64a", "1dae6f39-2cbd-485c-b190-017a26401fd4"];

struct W {
    g: Box<n4::Store>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    book: RealBook,
}

impl W {
    /// Two seats at the first priority decision, 40 cards each.
    fn new() -> Option<W> {
        let rel = pinned_cards::release("real_sac_payment_taken")?;
        let cards = pinned_cards::lower_ids(&rel, &IDS);
        let mut w = W {
            g: Box::new(n4::Store::EMPTY),
            d: Box::new(n4::Derived::ZERO),
            x: Box::new(Scratch::ZERO),
            book: RealBook::of(&cards.iter().collect::<Vec<_>>()).expect("links"),
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let deck: Vec<u16> = (0..40).map(|i| 1 + (i % IDS.len() as u16)).collect();
        let setup = Setup { decks: &[&deck[..]; 2], life: 20, format: 0 };
        w.with(|cx| game::start(cx, &setup).unwrap());
        w.until(|_, d| d.kind == DecisionKind::Priority);
        Some(w)
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), n4::Store, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        f(&mut Ctx::new(&mut *self.g, &mut *self.d, &mut log, &mut env))
    }
    fn list(&mut self, d: &Decision) -> Vec<u32> {
        let mut out = vec![0u32; 512];
        let n = self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let mut sink = gx_core::legal::Sink::all(&mut out);
            gx_core::legal::enumerate(cx, f, d.kind, &mut sink);
            sink.count() as usize
        });
        out.truncate(n);
        out
    }
    fn decision(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match step::<J, (), _, _>(&mut *self.g, &mut *self.d, &mut (), &mut env).unwrap() {
            Outcome::Decision(d) => d,
            o => panic!("{o:?}"),
        }
    }
    /// Answers the pending decision with its first entry `pick` accepts.
    fn answer(&mut self, pick: impl Fn(u32) -> bool) {
        let d = self.decision();
        let l = self.list(&d);
        let at = l.iter().position(|&c| pick(c)).unwrap_or_else(|| panic!("{:?}: {l:x?}", d.kind));
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), _, _>(&mut *self.g, &mut *self.d, &mut (), &mut env, d.tag, at as u16).unwrap();
    }
    /// Declares nothing and else takes entry 0 (a pass at priority) until `stop` holds.
    fn until(&mut self, stop: impl Fn(&W, &Decision) -> bool) -> Decision {
        for _ in 0..400 {
            let d = self.decision();
            if stop(self, &d) {
                return d;
            }
            let declares = matches!(d.kind, DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers);
            self.answer(|c| !declares || class_of(c) == class::DONE);
        }
        panic!("no such decision");
    }
    fn stack(&self) -> u32 {
        self.g.zones[usize::from(zone::stack(4))].len.into()
    }
    /// Moves a card `card` of `seat`'s library to `to`; its slot.
    fn put(&mut self, seat: u8, card: u16, to: u8) -> usize {
        let r = self.g.regions();
        let library = zone::segment(r.order, r.zones, r.index, zone::library(usize::from(seat)));
        let mut cards = library.iter().map(|&x| usize::from(x));
        let slot = cards.find(|&x| r.slots[x].card == card).expect("in the library");
        self.go(slot, seat, to);
        slot
    }
    /// Moves the object in `slot` to `to` under `seat`, not summoning sick.
    fn go(&mut self, slot: usize, seat: u8, to: u8) {
        let o = Ref { slot: slot as u16, incarnation: self.g.slots[slot].incarnation };
        let ev = Event::zone_move(0, o.to_u32(), pack_dest(to, Pos::Top), Cause::Effect).with_seat(seat);
        let mut pcx = PullCx::new(&self.book, &mut *self.x);
        gx_core::act::act::<J, (), _>(&mut *self.g, &mut *self.d, &mut (), &mut pcx, &[ev], &[], &[]).expect("act");
        self.g.slots[slot].status &= !status::SICK;
    }
}

/// The artifact's controller gets it to three counters; with `take`, the other player takes it
/// while its state trigger waits. Whether it is still on the battlefield once that trigger
/// has resolved.
fn after_resolving(take: bool) -> Option<bool> {
    let mut w = W::new()?;
    let me = w.decision().seat;
    let field = zone::battlefield(4);
    let it = w.put(me, BOILER, field);
    for _ in 0..2 {
        w.until(|w, _| w.stack() > 0);
        w.until(|w, _| w.stack() == 0);
    }
    w.until(|w, _| w.stack() > 0);
    // Both pass: the third counter goes on, and the state trigger is put on the stack.
    w.answer(|_| true);
    w.answer(|_| true);
    w.until(|w, d| d.kind == DecisionKind::Priority && w.stack() == 1);
    if take {
        w.put(1 - me, TAKE, field);
        // Its enters trigger targets: the artifact is the other candidate than the creature.
        let d = w.until(|_, d| d.kind == DecisionKind::Choose);
        let first = w.list(&d)[0];
        w.answer(|c| c != first);
        w.until(|w, d| d.kind == DecisionKind::Priority && w.stack() == 1);
        assert_eq!(w.g.slots[it].controller(), 1 - me, "the other player has it");
    }
    w.answer(|_| true);
    w.answer(|_| true);
    Some(w.g.slots[it].zone == field)
}

#[test]
fn a_source_another_player_took_is_not_sacrificed_as_the_payment() {
    let Some(kept) = after_resolving(false) else { return };
    assert!(!kept, "its controller pays with it");
    assert_eq!(after_resolving(true), Some(true));
}
