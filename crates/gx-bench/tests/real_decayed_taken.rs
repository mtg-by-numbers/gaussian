//! Decayed's end-of-combat sacrifice on the program real games use (`RealBook`), not the
//! scenario runner's wrapper: the player whose creature attacked sacrifices it only while
//! they control it (CR 702.147a, 701.21a). Real cards, by Oracle id. Skips, saying so, when
//! the release is absent.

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

/// A 5/5 with trample and decayed.
const ROT: u16 = 1;
/// An instant: untap an opponent's creature and gain control of it until end of turn.
const TAKE: u16 = 2;
/// The basic land that pays for it.
const SOURCE: u16 = 3;
/// Makes a 2/2 token with decayed as it enters.
const MAKER: u16 = 4;
const IDS: [&str; 4] = [
    "9fee2572-8864-475c-bade-a64e36ef69c4",
    "adf41d29-403d-4936-9689-3148d103e700",
    "b2c6aa39-2d2a-459c-a555-fb48ba993373",
    "21eea63f-72b2-4155-bfad-f9937a8f8614",
];

struct W {
    g: Box<n4::Store>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    book: RealBook,
}

impl W {
    /// Two seats at the first priority decision, 40 cards each.
    fn new() -> Option<W> {
        let rel = pinned_cards::release("real_decayed_taken")?;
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

/// The active player attacks with a creature that has decayed (a token when `token`); with
/// `take`, the other player gains control of it once its trigger has resolved. Whether it is
/// on the battlefield after combat, and whether its attacker still controls it.
fn after_combat(token: bool, take: bool) -> Option<(bool, bool)> {
    let mut w = W::new()?;
    let me = w.decision().seat;
    let field = zone::battlefield(4);
    for _ in 0..4 {
        w.put(1 - me, SOURCE, field);
    }
    let instant = w.put(1 - me, TAKE, zone::hand(usize::from(1 - me)));
    let it = if token {
        let maker = w.put(me, MAKER, field);
        w.until(|w, _| w.stack() > 0);
        w.until(|w, _| w.stack() == 0);
        let it = w.g.slots.iter().position(|s| s.status & status::TOKEN != 0 && s.zone == field);
        let it = it.expect("the token");
        w.g.slots[it].status &= !status::SICK;
        w.go(maker, me, zone::graveyard(me.into()));
        it
    } else {
        w.put(me, ROT, field)
    };
    w.until(|_, d| d.kind == DecisionKind::DeclareAttackers);
    w.answer(|c| class_of(c) == class::ATTACK && (c >> 12 & 0xFFF) as usize == it);
    w.until(|w, _| w.stack() > 0);
    w.until(|w, _| w.stack() == 0);
    if take {
        w.until(|_, d| d.kind == DecisionKind::Priority && d.seat != me);
        w.answer(|c| class_of(c) == class::CAST && (c >> 8 & 0xFFF) as usize == instant);
        w.until(|w, d| d.kind == DecisionKind::Priority && w.stack() > 0);
        w.until(|w, _| w.stack() == 0);
        assert_eq!(w.g.slots[it].controller(), 1 - me, "the other player has it");
    }
    let main2 = gx_core::control::step::id::MAIN2;
    w.until(|w, d| d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == main2);
    let s = &w.g.slots[it];
    Some((s.zone == field, s.controller() == me))
}

#[test]
fn a_decayed_creature_another_player_took_is_not_sacrificed() {
    for token in [false, true] {
        let Some(kept) = after_combat(token, false) else { return };
        assert!(!kept.0, "its attacker sacrifices it, token {token}");
        assert_eq!(after_combat(token, true), Some((true, false)), "token {token}");
    }
}
