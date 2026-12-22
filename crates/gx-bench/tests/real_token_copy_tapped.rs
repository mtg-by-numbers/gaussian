//! A copy of a token that was made tapped, on the program real games use (`RealBook`), not
//! the scenario runner's wrapper: tapped is a status, not a copiable value, so the copy
//! enters untapped (CR 707.2, 110.5, 111.3). Real cards, by Oracle id. Skips, saying so,
//! when the release is absent.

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

/// A land with an ability that makes a tapped artifact token.
const MAKER: u16 = 1;
/// An artifact that may enter as a copy of an artifact.
const COPY: u16 = 2;
/// The basic land that pays for both.
const SOURCE: u16 = 3;
const IDS: [&str; 3] = [
    "6b78e417-44f8-4ab6-9d3c-e71704fc648e",
    "6c85271c-c711-49b0-a72e-9e576c33714d",
    "b2c6aa39-2d2a-459c-a555-fb48ba993373",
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
        let rel = pinned_cards::release("real_token_copy_tapped")?;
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

#[test]
fn a_copy_of_a_token_made_tapped_enters_untapped() {
    let Some(mut w) = W::new() else { return };
    let me = w.decision().seat;
    let field = zone::battlefield(4);
    let maker = w.put(me, MAKER, field);
    for _ in 0..6 {
        w.put(me, SOURCE, field);
    }
    let copy = w.put(me, COPY, zone::hand(usize::from(me)));
    let main1 = gx_core::control::step::id::MAIN1;
    w.until(|w, d| d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == main1);
    w.answer(|c| class_of(c) == class::ACTIVATE && (c >> 8 & 0xFFF) as usize == maker);
    w.until(|w, d| d.kind == DecisionKind::Priority && w.stack() > 0);
    w.until(|w, d| d.kind == DecisionKind::Priority && w.stack() == 0);
    let token = w.g.slots.iter().position(|s| s.status & status::TOKEN != 0 && s.zone == field);
    let token = token.expect("the token");
    assert_ne!(w.g.slots[token].status & status::TAPPED, 0, "the token is made tapped");
    w.answer(|c| class_of(c) == class::CAST && (c >> 8 & 0xFFF) as usize == copy);
    w.until(|_, d| d.kind == DecisionKind::Choose);
    // "May enter as a copy": option 0 declines, the other is the token.
    w.answer(|c| class_of(c) == class::CHOOSE && c & 0xFFFF != 0);
    let d = w.until(|w, d| d.kind == DecisionKind::Priority && w.stack() == 0);
    let s = w.g.slots[copy];
    assert_eq!(s.zone, field);
    assert_eq!(s.status & status::TAPPED, 0, "the copy enters untapped");
    // The copy has the token's mana ability, which the card itself lacks.
    let mana = |c: u32| class_of(c) == class::MANA && (c >> 8 & 0xFFF) as usize == copy;
    let l = w.list(&d);
    assert!(l.iter().copied().any(mana), "it entered as the copy");
}
