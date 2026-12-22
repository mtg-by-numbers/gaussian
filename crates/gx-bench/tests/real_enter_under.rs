//! What an entry reads when an effect puts a card onto the battlefield under a player
//! who does not own it (CR 109.5, 110.2a, 614.12), on the program real games use
//! (`RealBook`), not the scenario runner's wrapper. Real cards, by Oracle id, moved
//! through `gx_core::act::act`. Skips, saying so, when the release is absent.

gx_alloc::install!();

mod pinned_cards;

use gx_bench::real::RealBook;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx, ViewId};

type J = NoJournal;

/// A 2/2 with no ability.
const PLAIN: u16 = 1;
/// Enters with a +1/+1 counter for each other creature its controller has.
const COUNTS: u16 = 2;
/// A 3/3 with bloodthirst X.
const THIRST: u16 = 3;
/// "Whenever you put one or more +1/+1 counters on a creature you control".
const WATCH: u16 = 4;
const IDS: [&str; 4] = [
    "14c8f55d-d177-4c25-a931-ebeb9e6062a0",
    "865812c2-1838-4015-bf0d-990af76f7000",
    "3bc9649c-4350-4c6a-8441-dc76a5f833af",
    "068b370f-a358-4244-8050-6c81680c55c7",
];

struct W {
    g: Box<n4::Store>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    book: RealBook,
}

impl W {
    /// Four seats at the first priority decision, 40 cards each.
    fn new() -> Option<W> {
        let rel = pinned_cards::release("real_enter_under")?;
        let cards = pinned_cards::lower_ids(&rel, &IDS);
        let mut w = W {
            g: Box::new(n4::Store::EMPTY),
            d: Box::new(n4::Derived::ZERO),
            x: Box::new(Scratch::ZERO),
            book: RealBook::of(&cards.iter().collect::<Vec<_>>()).expect("links"),
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let deck: Vec<u16> = (0..40).map(|i| 1 + (i % IDS.len() as u16)).collect();
        let setup = Setup { decks: &[&deck[..]; 4], life: 20, format: 0 };
        w.with(|cx| game::start(cx, &setup).unwrap());
        w.settle();
        Some(w)
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), n4::Store, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        f(&mut Ctx::new(&mut *self.g, &mut *self.d, &mut log, &mut env))
    }
    /// Answers entry 0 until a priority decision.
    fn settle(&mut self) {
        self.passes(0);
    }
    /// Answers entry 0 (a pass at priority) until a priority decision with an object on the
    /// stack, or until `n` passes are made; the number of stack objects there. A pending
    /// trigger is put on the stack after the priority decision already posed.
    fn passes(&mut self, mut n: usize) -> usize {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut o = step::<J, (), _, _>(&mut *self.g, &mut *self.d, &mut (), &mut env).unwrap();
        for _ in 0..100 {
            let Outcome::Decision(d) = o else { panic!("{o:?}") };
            if d.kind == DecisionKind::Priority {
                let stack = self.g.zones[usize::from(zone::stack(4))].len.into();
                if stack > 0 || n == 0 {
                    return stack;
                }
                n -= 1;
            }
            o = apply::<J, (), _, _>(&mut *self.g, &mut *self.d, &mut (), &mut env, d.tag, 0).unwrap();
        }
        panic!("no priority decision");
    }
    fn act(&mut self, ev: Event) {
        let mut pcx = PullCx::new(&self.book, &mut *self.x);
        gx_core::act::act::<J, (), _>(&mut *self.g, &mut *self.d, &mut (), &mut pcx, &[ev], &[], &[]).expect("act");
    }
    /// Puts a card `card` seat `owner` owns onto the battlefield under `under`; its slot.
    fn put(&mut self, owner: u8, card: u16, under: u8) -> usize {
        let r = self.g.regions();
        let slot = *zone::segment(r.order, r.zones, r.index, zone::library(usize::from(owner)))
            .iter()
            .find(|&&x| r.slots[usize::from(x)].card == card)
            .expect("in the library");
        let o = Ref { slot, incarnation: r.slots[usize::from(slot)].incarnation };
        let to = pack_dest(zone::battlefield(4), Pos::Top);
        self.act(Event::zone_move(0, o.to_u32(), to, Cause::Effect).with_seat(under));
        assert_eq!(self.g.slots[usize::from(slot)].controller(), under);
        slot.into()
    }
    fn damage(&mut self, seat: u8, n: u32) {
        self.act(Event::new(K::DamageDealt, 0).with_b(seat.into()).with_c(n));
    }
    fn power(&mut self, slot: usize) -> i16 {
        self.with(|cx| {
            cx.pull(ViewId::Chars).unwrap();
            chars::power(&cx.d.view(), slot).unwrap()
        })
    }
}

/// CR 614.12: "each other creature you control" is counted for the new controller.
#[test]
fn a_counted_entry_counts_the_new_controllers_creatures() {
    let Some(mut w) = W::new() else { return };
    let base = {
        let slot = w.put(0, COUNTS, 0);
        w.power(slot)
    };
    // Seat 2 has three creatures, seat 1 (the owner) one.
    for s in [2, 2, 2, 1] {
        w.put(s, PLAIN, s);
    }
    let slot = w.put(1, COUNTS, 2);
    assert_eq!(w.power(slot) - base, 3);
}

/// CR 702.54b: "your opponents" are the new controller's.
#[test]
fn bloodthirst_x_adds_up_the_damage_to_the_new_controllers_opponents() {
    let Some(mut w) = W::new() else { return };
    w.damage(1, 1);
    w.damage(2, 2);
    w.damage(3, 4);
    let slot = w.put(1, THIRST, 2);
    assert_eq!(w.power(slot), 3 + 1 + 4);
}

/// CR 122.6a: the new controller puts the counters, so that player's trigger hears it and
/// the owner's does not.
#[test]
fn the_new_controller_puts_the_entry_counters() {
    for (watcher, stack) in [(2, 1), (1, 0)] {
        let Some(mut w) = W::new() else { return };
        w.put(2, PLAIN, 2);
        w.put(watcher, WATCH, watcher);
        w.put(1, COUNTS, 2);
        assert_eq!(w.passes(2), stack, "watcher {watcher}");
    }
}
