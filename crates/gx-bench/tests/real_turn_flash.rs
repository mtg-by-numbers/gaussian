//! A resolving ability that lets its controller cast spells this turn "as though they
//! had flash" (CR 601.3e, 611.2a), on the real-card program. The only flash
//! permission in the deck is that turn rule (`GRANT_RULE #FLASH_FOR`), no printed static
//! one, so `Program::has_flash_for` must read the book's turn rules too. Stand-in
//! cards built from the IR; needs no card data.
//!
//! - the book says `has_flash_for` (a book without the ability does not);
//! - in the upkeep, a sorcery-speed creature in hand is not listed before the ability
//!   resolves and is listed after it, in the same step;
//! - the same when the book also holds a card with a hybrid pip (#6027): such a book
//!   lists casts through the flexible-pip listing, whose shut-window test once
//!   looked only for permanents with a flash rule and so never saw the turn rule
//!   once its source (sacrificed as a cost) had left.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, class_of};
use gx_front::ir::ability::Ability;
use gx_front::ir::card::Card;
use gx_front::ir::cost::{Cost, CostPart, FlexPip, ManaCost};
use gx_front::ir::effect::{Body, Effect};
use gx_front::ir::filter::{CardType, Colour, Filter, ObjRef, ObjSet};
use gx_front::ir::rule::Rule;
use gx_front::lower::Lowered;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::Program;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// Stand-in 1: a creature whose free activated ability gives "cast spells as though
/// they had flash" this turn.
fn granter() -> Lowered {
    let body = Body {
        effects: vec![Effect::TurnRule(Rule::FlashSpells(Filter::Any))],
        ..Default::default()
    };
    Lowered {
        card: Card {
            types: vec![CardType::Creature],
            pt: Some((1, 1)),
            abilities: vec![Ability::Activated {
                cost: Cost {
                    parts: vec![CostPart::Sacrifice {
                        set: ObjSet::One(ObjRef::Source),
                        count: 1,
                    }],
                },
                limits: Default::default(),
                body,
            }],
            ..Card::default()
        },
        ..Lowered::default()
    }
}

/// Stand-in 2: a plain creature of cost {0} and no ability (sorcery timing).
fn plain() -> Lowered {
    Lowered {
        card: Card {
            types: vec![CardType::Creature],
            pt: Some((1, 1)),
            cost: Some(Default::default()),
            ..Card::default()
        },
        ..Lowered::default()
    }
}

/// Stand-in 3: a creature with one hybrid pip (CR 107.4e). Never dealt: it only makes
/// the book one with flexible pips (`Program::has_flex_pips`).
fn hybrid() -> Lowered {
    let mut cost = ManaCost::default();
    assert!(cost.flex.push(FlexPip::Hybrid(Colour::W, Colour::U)));
    Lowered {
        card: Card {
            types: vec![CardType::Creature],
            pt: Some((1, 1)),
            cost: Some(cost),
            ..Card::default()
        },
        ..Lowered::default()
    }
}

#[test]
fn a_turn_rule_that_grants_flash_makes_the_book_read_flash_for() {
    let (a, b) = (granter(), plain());
    let with = RealBook::of(&[&a, &b]).expect("the program");
    assert!(with.has_flash_for(), "the ability's turn rule may grant flash");
    let without = RealBook::of(&[&b]).expect("the program");
    assert!(!without.has_flash_for());
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: RealBook,
}

impl W {
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn apply(&mut self, d: &Decision, i: usize) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let i = u16::try_from(i).unwrap();
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }
    fn list(&mut self, d: &Decision) -> Vec<u32> {
        let mut out = [0u32; 256];
        let n = self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let mut sink = legal::Sink::all(&mut out);
            legal::enumerate(cx, f, d.kind, &mut sink);
            sink.count() as usize
        });
        out[..n.min(256).min(u32::from(d.count) as usize)].to_vec()
    }
    /// Moves the first card `card` of seat `s`'s library to zone `to`.
    fn put(&mut self, s: u8, card: u16, to: u8) {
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
                .unwrap();
        });
    }
}

fn has(list: &[u32], c: u8) -> bool {
    list.iter().any(|&x| class_of(x) == c)
}

#[test]
fn a_sorcery_speed_creature_is_listed_at_instant_timing_after_the_ability_resolves() {
    let (a, b) = (granter(), plain());
    listed_after_the_ability(RealBook::of(&[&a, &b]).expect("the program"));
}

#[test]
fn a_book_with_hybrid_pips_lists_the_creature_after_the_ability_resolves() {
    let (a, b, c) = (granter(), plain(), hybrid());
    let book = RealBook::of(&[&a, &b, &c]).expect("the program");
    assert!(book.has_flex_pips(), "the book lists through the flexible-pip listing");
    listed_after_the_ability(book);
}

/// Plays a game on `book` (cards 1 and 2 are the granter and the plain creature):
/// the active seat's first priority puts the granter onto the battlefield and the
/// creature in hand; the seat activates the ability in that step, and once it has
/// resolved, the creature is listed in the same step.
fn listed_after_the_ability(book: RealBook) {
    let mut w = W {
        g: Box::new(St::EMPTY),
        d: Box::new(Dv::ZERO),
        x: Box::new(Scratch::ZERO),
        book,
    };
    w.g.set_rng(&Xoshiro256::from_seed(5));
    let deck: Vec<u16> = (0..40).map(|i| 1 + (i % 2)).collect();
    let decks: [&[u16]; 4] = [&deck; 4];
    let setup = Setup {
        decks: &decks,
        life: 20,
        format: 0,
    };
    w.with(|cx| {
        game::start_with(cx, &setup, game::Options { autopay: true }).unwrap();
    });
    let mut o = {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        step::<J, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env).unwrap()
    };
    let mut put = false;
    let mut activated = None;
    for _ in 0..4000 {
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        let l = w.list(&d);
        if d.kind != DecisionKind::Priority {
            let at = l.iter().position(|&c| matches!(class_of(c), class::KEEP | class::DONE));
            o = w.apply(&d, at.unwrap_or(0));
            continue;
        }
        let pass = l.iter().position(|&c| class_of(c) == class::PASS).unwrap();
        if !put {
            // The first priority decision: the cards go to the active seat.
            put = true;
            let s = w.g.header.seat_fields[2];
            w.put(s, 1, zone::battlefield(4));
            w.put(s, 2, zone::hand(usize::from(s)));
            o = w.apply(&d, pass);
            continue;
        }
        let stack = w.g.zones[zone::stack(4) as usize].len;
        if activated.is_none() {
            assert!(!has(&l, class::CAST), "no sorcery-speed cast before the ability");
            if let Some(at) = l.iter().position(|&c| class_of(c) == class::ACTIVATE) {
                activated = Some(d.seat);
                o = w.apply(&d, at);
            } else {
                o = w.apply(&d, pass);
            }
            continue;
        }
        if stack > 0 {
            // The ability is on the stack: pass until it resolves.
            o = w.apply(&d, pass);
            continue;
        }
        if Some(d.seat) != activated {
            o = w.apply(&d, pass);
            continue;
        }
        assert!(
            has(&l, class::CAST),
            "after the ability resolved, the creature is listed in the same step: {l:x?}"
        );
        return;
    }
    panic!("no decision after the ability");
}
