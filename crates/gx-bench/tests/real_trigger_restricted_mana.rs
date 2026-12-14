// card-data: none (invented IR cards only; uses gx_bench::real::RealBook)
//! `RealBook`'s `RestrictedMana::of` must scan `r.triggers` alongside `r.ops`
//! and `r.abilities` so trigger-produced restricted mana (`Effect::AddManaMore`)
//! sets `has_restricted_mana() == true` and can be spent on matching spells
//! (CR 106.6, 106.6a, 605.1b; issue #1426 item 12).
//!
//! Invented cards only; no card release needed.

gx_alloc::install!();

use core::mem::offset_of;

use gx_bench::real::RealBook;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_front::ir::ability::{Ability, Step, TriggerEvent};
use gx_front::ir::card::Card;
use gx_front::ir::cost::ManaCost;
use gx_front::ir::effect::{Body, Effect, Mana};
use gx_front::ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_front::ir::mana::{ManaMore, Use};
use gx_front::lower::Lowered;
use gx_state::event::{EmitStore, Event, mana};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::Program;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

fn invented(id: &str, card: Card) -> Lowered {
    Lowered {
        oracle_id: id.to_owned(),
        name: String::new(),
        kinds: Default::default(),
        card,
        ..Default::default()
    }
}

/// Card 1: a permanent with ONLY a triggered ability that adds restricted `{W}`
/// ("at the beginning of your precombat main phase, add {W}, spend this mana
/// only to cast a Construct spell").
/// Card 2: a `{W}` Construct creature spell (no restricted mana of its own).
fn book() -> RealBook {
    let shrine = invented(
        "00000000-0000-0000-0000-000000142612",
        Card {
            types: vec![CardType::Artifact],
            cost: Some(ManaCost {
                generic: 2,
                ..ManaCost::default()
            }),
            abilities: vec![Ability::Triggered {
                event: TriggerEvent::Step {
                    step: Step::PrecombatMain,
                    players: PlayerSet::One(PlayerRef::You),
                },
                body: Body {
                    targets: Vec::new(),
                    effects: vec![Effect::AddManaMore(Box::new(ManaMore {
                        mana: vec![(Mana::W, 1)],
                        spell: Use::Any,
                        ability: Use::None,
                        spell_subtype: Some("Construct".into()),
                        ability_subtype: None,
                        ability_any_zone: false,
                        prohibition: false,
                        of_chosen: None,
                        spell_prop: None,
                    }))],
                    ..Default::default()
                },
            }],
            ..Card::default()
        },
    );
    let spell = invented(
        "00000000-0000-0000-0000-000000142613",
        Card {
            types: vec![CardType::Creature],
            subtypes: vec!["Construct".into()],
            cost: Some(ManaCost {
                pips: [1, 0, 0, 0, 0, 0],
                ..ManaCost::default()
            }),
            pt: Some((1, 1)),
            ..Card::default()
        },
    );
    RealBook::of(&[&shrine, &spell]).expect("invented cards compile")
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: RealBook,
    next: u16,
}

impl W {
    fn new(book: RealBook) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            next: 400,
        };
        w.g.set_rng(&Xoshiro256::from_seed(29));
        let deck: Vec<u16> = (0..40).map(|i| 1 + (i % 2)).collect();
        let decks: [&[u16]; 2] = [&deck, &deck];
        w.with(|cx| {
            gx_core::control::game::start(
                cx,
                &gx_core::control::game::Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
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

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }

    fn list(&mut self, d: &Decision) -> ([u32; 256], usize) {
        let mut out = [0u32; 256];
        let n = self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let mut sink = gx_core::legal::Sink::all(&mut out);
            gx_core::legal::enumerate(cx, f, d.kind, &mut sink);
            sink.count() as usize
        });
        (out, n.min(256).min(u32::from(d.count) as usize))
    }

    fn plain(&mut self, d: &Decision) -> u16 {
        let (l, n) = self.list(d);
        match d.kind {
            DecisionKind::Mulligan => l[..n]
                .iter()
                .position(|&x| class_of(x) == class::KEEP)
                .unwrap_or(0) as u16,
            DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => l[..n]
                .iter()
                .position(|&x| class_of(x) == class::DONE)
                .unwrap_or(0)
                as u16,
            _ => 0,
        }
    }

    fn first_priority(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..400 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if d.kind == DecisionKind::Priority {
                return d;
            }
            let at = self.plain(&d);
            o = self.apply(&d, at);
        }
        panic!("no priority");
    }

    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if stop(self, &d) {
                return Outcome::Decision(d);
            }
            let at = self.plain(&d);
            o = self.apply(&d, at);
        }
        panic!("no stop");
    }

    fn active(&mut self) -> u8 {
        self.g.regions().header.seat_fields[offset_of!(SeatHeader, active)]
    }

    fn stack_len(&self) -> u32 {
        self.g.zones[zone::stack(4) as usize].len.into()
    }

    fn pool_units(&self, seat: u8) -> u32 {
        (0..mana::CELLS)
            .map(|i| {
                u32::from(mana::count(mana::cell(
                    &self.g.seats[usize::from(seat)].mana_pool,
                    i,
                )))
            })
            .sum()
    }

    fn create_battlefield(&mut self, card: u16, owner: u8) -> Ref {
        let slot = self.next;
        self.next += 1;
        let r = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(
                b,
                u32::from(slot),
                pack_dest(zone::battlefield(n4::N), Pos::Bottom),
                Cause::Create,
            )
            .with_b(u32::from(card) | u32::from(owner) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(r.slot)].set_controller(owner);
        self.g.slots[usize::from(r.slot)].status &= !status::SICK;
        r
    }

    fn create_hand(&mut self, card: u16, owner: u8) -> Ref {
        let slot = self.next;
        self.next += 1;
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(
                b,
                u32::from(slot),
                pack_dest(zone::hand(usize::from(owner)), Pos::Bottom),
                Cause::Create,
            )
            .with_b(u32::from(card) | u32::from(owner) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        })
    }
}

#[test]
fn real_book_trigger_restricted_mana_is_flagged_and_spendable() {
    let b = book();
    assert!(
        b.has_restricted_mana(),
        "RealBook::has_restricted_mana() must be true when a trigger adds restricted mana"
    );

    let mut w = W::new(b);
    let armed = gx_alloc::check::arm();
    let d = w.first_priority();
    let me = w.active();
    w.create_battlefield(1, me);
    w.create_hand(2, me);

    let at = w.plain(&d);
    let o = w.apply(&d, at);
    // Advance until our precombat main trigger is on the stack, then resolve it.
    let o = w.until(o, |w, _| w.stack_len() > 0);
    let Outcome::Decision(prio) = w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && d.seat == me && w.stack_len() == 0
    }) else {
        panic!("expected priority after trigger resolved");
    };
    assert_eq!(w.pool_units(me), 1, "trigger added 1 restricted {{W}}");

    let (codes, n) = w.list(&prio);
    let cast_idx = codes[..n]
        .iter()
        .position(|&c| class_of(c) == class::CAST)
        .expect("matching Construct spell must be castable with trigger-produced restricted mana")
        as u16;
    let Outcome::Decision(after) = w.apply(&prio, cast_idx) else {
        panic!("expected priority after casting");
    };
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_eq!((w.stack_len(), w.pool_units(me)), (1, 0));
    assert_eq!(armed.disarm(), 0, "zero allocations");
}
