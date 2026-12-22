//! The mana a permanent could make by its own power, in the cast listing (CR 208.3,
//! 605.3a, 601.2h), on the program real games use (`RealBook`), not the scenario runner's
//! wrapper. Real cards, by Oracle id. Skips, saying so, when the release is absent.

gx_alloc::install!();

mod pinned_cards;

use gx_bench::real::RealBook;
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id::MAIN1;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, class_of};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};

type J = NoJournal;

/// A {1}{G} creature, the spell.
const SPELL: u16 = 1;
/// "{T}: Add an amount of {G} equal to this creature's power", power 3.
const MAKER: u16 = 2;
/// An Aura that makes the enchanted permanent an enchantment and nothing else.
const AURA: u16 = 3;
const IDS: [&str; 3] = [
    "14c8f55d-d177-4c25-a931-ebeb9e6062a0",
    "225f53ef-da42-47a0-b773-d2aad3338c72",
    "0ab43fc3-53ec-4686-873d-8dbeee2634f4",
];

struct W {
    g: Box<n4::Store>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    book: RealBook,
}

impl W {
    fn new(rel: &gx_front::ogram::Release) -> W {
        let cards = pinned_cards::lower_ids(rel, &IDS);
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
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), n4::Store, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        f(&mut Ctx::new(&mut *self.g, &mut *self.d, &mut log, &mut env))
    }
    /// Answers entry 0 (a pass at priority) until a priority decision `stop` holds at.
    fn until(&mut self, stop: impl Fn(&W) -> bool) -> Decision {
        let mut src = StoreRng;
        let mut o = {
            let mut env = Env::new(&mut src, &self.book, &mut *self.x);
            step::<J, (), _, _>(&mut *self.g, &mut *self.d, &mut (), &mut env).unwrap()
        };
        for _ in 0..200 {
            let Outcome::Decision(d) = o else { panic!("{o:?}") };
            if d.kind == DecisionKind::Priority && stop(self) {
                return d;
            }
            let mut env = Env::new(&mut src, &self.book, &mut *self.x);
            o = apply::<J, (), _, _>(&mut *self.g, &mut *self.d, &mut (), &mut env, d.tag, 0).unwrap();
        }
        panic!("the step was never reached");
    }
    /// A card `card` from seat `s`'s library to zone `to`.
    fn put(&mut self, s: u8, card: u16, to: u8) -> Ref {
        self.with(|cx| {
            let r = cx.g.regions();
            let slot = *zone::segment(r.order, r.zones, r.index, zone::library(usize::from(s)))
                .iter()
                .find(|&&x| r.slots[usize::from(x)].card == card)
                .expect("in the library");
            let o = Ref { slot, incarnation: r.slots[usize::from(slot)].incarnation };
            let b = cx.batch().unwrap();
            cx.emit_with(&Event::zone_move(b, o.to_u32(), pack_dest(to, Pos::Top), Cause::Effect), &[]).unwrap()
        })
    }
    fn casts(&mut self, d: &Decision) -> usize {
        self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            (0..d.count)
                .filter(|&i| class_of(legal::nth(cx, f, d.kind, u32::from(i)).unwrap()) == class::CAST)
                .count()
        })
    }
}

/// With the maker as its only source a seat can cast the spell; once the maker is no
/// creature it has no power, makes no mana, and nothing can be cast.
#[test]
fn a_permanent_that_is_no_creature_makes_no_mana_by_its_power_in_the_listing() {
    let Some(rel) = pinned_cards::release("real_mana_by_power") else { return };
    for enchanted in [false, true] {
        let mut w = W::new(&rel);
        w.until(|_| true);
        let s = gx_core::control::step::active(&mut *w.g);
        w.put(s, SPELL, zone::hand(usize::from(s)));
        let maker = w.put(s, MAKER, zone::battlefield(4));
        w.g.slots[usize::from(maker.slot)].status &= !status::SICK;
        if enchanted {
            let aura = w.put(s, AURA, zone::battlefield(4));
            w.with(|cx| {
                let b = cx.batch().unwrap();
                cx.emit(&Event::new(K::Attach, b).with_a(aura.to_u32()).with_b(maker.to_u32())).unwrap();
            });
        }
        let d = w.until(|w| w.g.turn_plan.cursor == MAIN1);
        assert_eq!(w.casts(&d) > 0, !enchanted, "enchanted {enchanted}");
    }
}
