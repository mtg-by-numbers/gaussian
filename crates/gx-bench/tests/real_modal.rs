//! A "choose one" instant from card text, proved on real cards (w10-modal;
//! CR 700.2, 700.2a, 700.2c, 601.2b, 601.2c): a card is chosen by its shape
//! (never by name), lowered (`gx-front::lower::modal`), compiled
//! (`gx-compile::routine::modal`), linked into the program and cast in a
//! four-seat game under the armed checking allocator (zero allocations), in
//! two different modes. Prints counts only. Skips, saying so, when the
//! release is absent.
//!
//! - "choose one": the caster is asked for the mode first, among the modes
//!   whose targets can be chosen, then for the chosen mode's targets alone;
//!   the spell on the stack holds that mode and no other.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, apply, step};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Effect, TargetKind};
use gx_front::ir::filter::CardType;
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::{Rng, Xoshiro256};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: RealBook,
}

impl World {
    /// Four seats, each library 60 cards cycling the program's card ids,
    /// paid automatically.
    fn new(book: RealBook) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(17));
        let ids = w.book.len() as u16;
        let deck: Vec<u16> = (0..60).map(|i| 1 + (i % ids)).collect();
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| {
            gx_core::control::game::start_with(
                cx,
                &gx_core::control::game::Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
                gx_core::control::game::Options { autopay: true },
            )
            .unwrap();
        });
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, Rng>) -> R) -> R {
        let mut src = Rng::new(Xoshiro256::from_seed(1));
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, Rng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = Rng::new(Xoshiro256::from_seed(1));
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, Rng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = Rng::new(Xoshiro256::from_seed(1));
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, Rng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }
    fn list(&mut self, d: &Decision) -> ([u32; 256], usize) {
        let mut out = [0u32; 256];
        let n = self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let mut sink = legal::Sink::all(&mut out);
            legal::enumerate(cx, f, d.kind, &mut sink);
            sink.count() as usize
        });
        (out, n.min(256).min(u32::from(d.count) as usize))
    }
    /// Moves the first card `card` of seat `s`'s library to zone `to`.
    fn put(&mut self, s: u8, card: u16, to: u8) -> Ref {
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
    /// `n` lands (card ids from `from`, cycling five) onto seat `s`'s
    /// battlefield.
    fn lands(&mut self, s: u8, from: u16, n: usize) {
        for i in 0..n {
            self.put(s, from + (i % 5) as u16, zone::battlefield(4));
        }
    }
    fn stack_len(&self) -> u32 {
        self.g.zones[zone::stack(4) as usize].len.into()
    }
    /// The entry this harness answers a decision with: keep a hand, declare
    /// no attacker or blocker, `DONE` in a mana window, else the first.
    fn plain(&mut self, d: &Decision) -> u16 {
        let (l, n) = self.list(d);
        let find = |c: u8| l[..n].iter().position(|&x| class_of(x) == c);
        let at = match d.kind {
            DecisionKind::Mulligan => find(class::KEEP),
            DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => find(class::DONE),
            DecisionKind::Choose => find(class::DONE),
            _ => None,
        };
        at.unwrap_or(0) as u16
    }
    /// Steps to the first priority decision; `setup` runs there.
    fn first_priority(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..200 {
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
    /// From `d`, the first priority decision that offers to cast card 1.
    fn until_cast(&mut self, mut d: Decision) -> (Decision, u16) {
        for _ in 0..4000 {
            if d.kind == DecisionKind::Priority {
                let (l, n) = self.list(&d);
                let cast = l[..n].iter().position(|&c| {
                    class_of(c) == class::CAST
                        && self.g.slots[usize::from(gx_core::control::cast::split(arg_of(c)).0)]
                            .card
                            == 1
                });
                if let Some(i) = cast {
                    return (d, i as u16);
                }
            }
            let at = self.plain(&d);
            d = decision(self.apply(&d, at));
        }
        panic!("the spell is never offered");
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

fn pool() -> Option<Vec<Lowered>> {
    let dir = ogram::default_dir()?;
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    Some(lower::cached(&rel).expect("the faces decode"))
}

fn compiles(l: &Lowered) -> bool {
    gx_compile::layout::compile(&l.card, &gx_compile::filter::Subtypes::default()).is_ok()
}

/// `cards`, then one basic land of each type (CR 305.6), ids after them.
fn with_lands<'a>(pool: &'a [Lowered], cards: &[&'a Lowered]) -> Vec<&'a Lowered> {
    let mut v = cards.to_vec();
    for name in ["Plains", "Island", "Swamp", "Mountain", "Forest"] {
        let land = pool.iter().find(|l| {
            l.card.is(CardType::Land)
                && l.card.supertypes == [gx_front::ir::filter::Supertype::Basic]
                && l.card.subtypes == [name]
                && compiles(l)
        });
        v.push(land.expect("a basic land of each type"));
    }
    v
}

/// The spell ability's modes, when the whole card is one modal instant with
/// no X, whose cost the harness's ten basic lands pay, and with at least two
/// modes whose targets (if any) are players or any target (the table has no
/// creature to aim at).
fn modal_instant(l: &Lowered) -> bool {
    let c = &l.card;
    let [Ability::Spell(b)] = c.abilities.as_slice() else {
        return false;
    };
    let [Effect::Modal(m)] = b.effects.as_slice() else {
        return false;
    };
    let Some(cost) = c.cost.as_ref() else {
        return false;
    };
    let plain = cost.x == 0
        && cost.pips.get(5).copied().unwrap_or(0) == 0
        && cost.pips.get(6).copied().unwrap_or(0) == 0
        && cost.value() <= 5;
    let playable = |k: usize| {
        let first = usize::from(m.modes.get(k).map_or(0, |x| x.0));
        let end = m
            .modes
            .get(k + 1)
            .map_or(b.targets.len(), |x| usize::from(x.0));
        b.targets
            .get(first..end)
            .unwrap_or(&[])
            .iter()
            .all(|t| matches!(t.kind, TargetKind::Player | TargetKind::Any))
    };
    let modes = (0..m.modes.len()).filter(|&k| playable(k)).count();
    plain && c.is(CardType::Instant) && modes >= 2 && compiles(l)
}

impl World {
    /// Casts card 1 from the first priority that offers it and answers the
    /// mode decision with the `k`th listed mode, then every target with its
    /// first candidate, until the caster has priority with the spell on the
    /// stack. The mode word of that spell and the modes that were listed.
    fn cast_in_mode(&mut self, k: usize) -> (u32, usize) {
        let d = self.first_priority();
        for s in 0..4u8 {
            self.lands(s, 2, 10);
            self.put(s, 1, zone::hand(usize::from(s)));
        }
        let (d, at) = self.until_cast(d);
        let mut d = decision(self.apply(&d, at));
        assert_eq!(d.kind, DecisionKind::Choose, "the mode is chosen first");
        let (l, n) = self.list(&d);
        assert!(l[..n].iter().all(|&c| class_of(c) == class::CHOOSE));
        let listed = n;
        assert!(listed >= 2, "two modes can be chosen at this table");
        d = decision(self.apply(&d, k as u16));
        for _ in 0..8 {
            if d.kind != DecisionKind::Choose {
                break;
            }
            // A target of the chosen mode: its first candidate.
            d = decision(self.apply(&d, 0));
        }
        assert_eq!(d.kind, DecisionKind::Priority, "601.2i: the cast is done");
        assert_eq!(self.stack_len(), 1);
        let obj = {
            let r = self.g.regions();
            let s = zone::segment(r.order, r.zones, r.index, zone::stack(4))[0];
            Ref {
                slot: s,
                incarnation: r.slots[usize::from(s)].incarnation,
            }
        };
        let word = gx_core::control::cast::mode_of(&mut *self.g, obj);
        // Everyone passes and it resolves.
        for _ in 0..64 {
            if self.stack_len() == 0 {
                break;
            }
            let at = self.plain(&d);
            d = decision(self.apply(&d, at));
        }
        assert_eq!(self.stack_len(), 0, "the spell resolved");
        (word, listed)
    }
}

/// CR 700.2a, 601.2b: a pool "choose one" instant is cast in a four-seat game
/// in two different modes; each time the spell holds the one mode chosen.
#[test]
fn a_choose_one_instant_is_cast_in_two_modes() {
    let Some(pool) = pool() else {
        println!("real_modal: SKIP: {}", ogram::ABSENT);
        return;
    };
    let spell = pool
        .iter()
        .find(|l| modal_instant(l))
        .expect("a modal instant that compiles");
    let mut words = Vec::new();
    for k in [0usize, 1] {
        let mut w = World::new(RealBook::of(&with_lands(&pool, &[spell])).unwrap());
        let armed = gx_alloc::check::arm();
        let (word, listed) = w.cast_in_mode(k);
        assert_eq!(armed.disarm(), 0);
        assert!(word.count_ones() == 1, "exactly one mode is chosen");
        words.push((word, listed));
    }
    assert_ne!(words[0].0, words[1].0, "two different modes");
    println!(
        "real_modal: choose-one instant cast in modes {:#x} and {:#x} of {} listed",
        words[0].0, words[1].0, words[0].1
    );
}

/// CR 700.2, 702.120a, 603.3c: `RealBook` serves `mode_pick` and
/// `mode_targets` for multi-mode/escalate spells and `effect.modes` +
/// `mode_targets` for modal triggers.
#[test]
fn real_book_serves_mode_pick_and_trigger_modes() {
    use gx_front::ir::ability::TriggerEvent;
    use gx_front::ir::card::Card;
    use gx_front::ir::cost::ManaCost;
    use gx_front::ir::effect::{Body, Players, Target};
    use gx_front::ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
    use gx_front::ir::modal::{Modal, ModalPick};
    use gx_front::ir::value::Value;
    use gx_prog::spell::ModePick;
    use gx_view::ce::part::Program;

    let gain = |n| Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(n));
    let target_art = Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Artifact),
        players: Players::All,
    };
    let escalate_card = Lowered {
        oracle_id: "standin-escalate".into(),
        name: "Standin Escalate".into(),
        card: Card {
            types: vec![CardType::Instant],
            cost: Some(ManaCost {
                generic: 1,
                pips: [0, 0, 0, 0, 1, 0],
                ..ManaCost::default()
            }),
            abilities: vec![Ability::Spell(Body {
                targets: vec![target_art.clone()],
                effects: vec![Effect::ModalPick(Box::new(ModalPick {
                    modal: Modal {
                        modes: vec![
                            (0, vec![Effect::Destroy(ObjSet::One(ObjRef::Target(0)))]),
                            (1, vec![gain(3)]),
                            (1, vec![gain(1)]),
                        ],
                    },
                    min: 1,
                    max: 3,
                    surcharge: ManaCost {
                        pips: [0, 0, 0, 0, 1, 0],
                        ..ManaCost::default()
                    },
                    by: gx_front::ir::modal::PickBy::Choice,
                    when: None,
                }))],
                ..Default::default()
            })],
            ..Card::default()
        },
        ..Lowered::default()
    };
    let modal_trig_card = Lowered {
        oracle_id: "standin-modal-trigger".into(),
        name: "Standin Modal Trigger".into(),
        card: Card {
            types: vec![CardType::Creature],
            pt: Some((5, 5)),
            abilities: vec![Ability::Triggered {
                event: TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)),
                body: Body {
                    targets: vec![target_art],
                    effects: vec![Effect::Modal(Box::new(Modal {
                        modes: vec![
                            (0, vec![gain(3)]),
                            (0, vec![Effect::Destroy(ObjSet::One(ObjRef::Target(0)))]),
                        ],
                    }))],
                    ..Default::default()
                },
            }],
            ..Card::default()
        },
        ..Lowered::default()
    };

    let book = RealBook::of(&[&escalate_card, &modal_trig_card]).expect("links");
    let sp = book.spell(1, 0).expect("escalate spell");
    assert_eq!(sp.modes, 3);
    assert_eq!(book.mode_targets(sp.routine), &[0, 1, 1, 1]);
    assert_eq!(
        book.mode_pick(sp.routine),
        ModePick {
            min: 1,
            max: 3,
            by: Default::default(),
            surcharge: [0, 0, 0, 0, 1, 0, 0, 0],
            budget: 0,
        }
    );

    let trig = book.trigger(2, 0, 0).expect("modal trigger");
    assert_eq!(trig.effect.modes, 2);
    assert_eq!(book.mode_targets(trig.effect.routine), &[0, 0, 1]);
    assert_eq!(book.mode_pick(trig.effect.routine), ModePick::ONE);
}

fn cost(generic: u8, red: u8) -> gx_front::ir::cost::ManaCost {
    gx_front::ir::cost::ManaCost {
        generic,
        pips: [0, 0, 0, red, 0, 0],
        ..Default::default()
    }
}

/// CR 700.2h, 702.172a: a spree spell's modes' own costs reach the program
/// (`RealBook::mode_costs`), the pick takes one or more and no budget.
#[test]
fn real_book_serves_the_own_costs_of_a_spree_spells_modes() {
    use gx_front::ir::card::Card;
    use gx_front::ir::effect::Body;
    use gx_front::ir::filter::{PlayerRef, PlayerSet};
    use gx_front::ir::modal::{Modal, ModalPick, ModalWeighted};
    use gx_front::ir::value::Value;
    use gx_view::ce::part::Program;

    let gain = |n| Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(n));
    let spree = Lowered {
        oracle_id: "standin-spree".into(),
        name: "Standin Spree".into(),
        card: Card {
            types: vec![CardType::Instant],
            cost: Some(cost(1, 0)),
            abilities: vec![Ability::Spell(Body {
                effects: vec![Effect::ModalWeighted(Box::new(ModalWeighted {
                    pick: ModalPick {
                        modal: Modal {
                            modes: vec![(0, vec![gain(1)]), (0, vec![gain(2)]), (0, vec![gain(3)])],
                        },
                        min: 1,
                        max: 3,
                        by: Default::default(),
                        surcharge: Default::default(),
when: None,
},
                    budget: 0,
                    weights: Vec::new(),
                    same: Vec::new(),
                    costs: vec![cost(1, 0), cost(0, 1), cost(2, 0)],
                }))],
                ..Default::default()
            })],
            ..Card::default()
        },
        ..Lowered::default()
    };
    let book = RealBook::of(&[&spree]).expect("links");
    let sp = book.spell(1, 0).expect("spree spell");
    assert_eq!((book.mode_pick(sp.routine).min, book.mode_pick(sp.routine).max), (1, 3));
    assert_eq!(
        book.mode_costs(sp.routine),
        &[
            [0, 0, 0, 0, 0, 0, 0, 1],
            [0, 0, 0, 1, 0, 0, 0, 0],
            [0, 0, 0, 0, 0, 0, 0, 2]
        ]
    );
}
