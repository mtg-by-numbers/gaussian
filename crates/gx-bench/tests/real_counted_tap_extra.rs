//! The extra mana of a "tapped for mana" trigger beside a source whose own amount is counted
//! from the board (CR 605.4a, 601.2g), on the program real games use (`RealBook`), not the
//! scenario runner's wrapper: the spell it pays for is listed. Real cards, by Oracle id.
//! Skips, saying so, when the release is absent.

gx_alloc::install!();

mod pinned_cards;

use gx_bench::real::RealBook;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::PullCx;
use gx_view::sba_cand::counter;

type J = NoJournal;

/// "Whenever you tap a permanent for {C}, add an additional {C}."
const EXTRA: u16 = 1;
/// Adds one colourless mana for each charge counter on it.
const COUNTED: u16 = 2;
/// Vanilla artifact creatures that cost two, three and four.
const COSTS: [(u16, u32); 3] = [(3, 2), (4, 3), (5, 4)];
const IDS: [&str; 5] = [
    "7777fab1-df3f-467f-b9e2-46dd2bd2166e",
    "0a79237e-0811-4a8a-bd4d-db3ca91bff22",
    "4caa8e68-e599-416f-b839-3d009569ff29",
    "7d592d5b-95cf-4416-9ade-1c23a8ba01d1",
    "a382165d-d715-4836-b1ce-9e5d8dc56fb4",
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
        let rel = pinned_cards::release("real_counted_tap_extra")?;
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
        self.act(ev);
        self.g.slots[slot].status &= !status::SICK;
    }
    fn act(&mut self, ev: Event) {
        let mut pcx = PullCx::new(&self.book, &mut *self.x);
        gx_core::act::act::<J, (), _>(&mut *self.g, &mut *self.d, &mut (), &mut pcx, &[ev], &[], &[]).expect("act");
    }
}

/// The greatest cost among the listed spells of two to four mana, 0 for none, when the active
/// player has a source with `n` counters and, with `extra`, the trigger beside it.
fn greatest_listed(extra: bool, n: u32) -> Option<u32> {
    let mut w = W::new()?;
    w.until(|w, d| d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == gx_core::control::step::id::MAIN1);
    let me = w.decision().seat;
    let field = zone::battlefield(4);
    if extra {
        w.put(me, EXTRA, field);
    }
    let source = w.put(me, COUNTED, field);
    if n != 0 {
        let o = Ref { slot: source as u16, incarnation: w.g.slots[source].incarnation };
        let c = u32::from(counter::CHARGE) | n << 8;
        w.act(Event::new(K::AddCounters, 0).with_a(o.to_u32()).with_c(c));
    }
    let hand = zone::hand(me.into());
    let spells = COSTS.map(|(card, cost)| (w.put(me, card, hand), cost));
    let d = w.decision();
    let l = w.list(&d);
    let listed = |slot: usize| l.iter().any(|&c| class_of(c) == class::CAST && (c >> 8 & 0xFFF) as usize == slot);
    Some(spells.iter().filter(|s| listed(s.0)).map(|s| s.1).max().unwrap_or(0))
}

#[test]
fn a_counted_source_is_listed_with_the_extra_mana_of_a_tap_trigger() {
    // (the trigger is in play, counters, the greatest cost that can be paid)
    for (extra, n, want) in [(true, 1, 2), (true, 2, 3), (true, 0, 0), (false, 2, 2)] {
        let Some(got) = greatest_listed(extra, n) else { return };
        assert_eq!(got, want, "trigger {extra}, {n} counters");
    }
}
