//! The engine gaps closed in wave 6, proved on real cards: for each new
//! family a pool card chosen by its shape (never by name) is lowered,
//! compiled into program rows and played through the engine with the
//! result its IR says, under the armed checking allocator (zero
//! allocations). Prints counts and kind names only. Skips, saying so, when
//! the release is absent.
//!
//! - an activated ability with a target (CR 602.2b, 601.2c, 608.2b);
//! - a triggered ability whose target is chosen as it is put on the stack
//!   (CR 603.3d);
//! - an effect on each object of a set, at once (CR 608.2c; `FOR_EACH_OBJ`);
//! - an effect on each opponent (CR 102.3, 608.2c; `FOR_EACH_SEAT`);
//! - an activated ability whose cost sacrifices its source (CR 602.2b,
//!   701.21a).

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_compile::layout::{Row, types};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_front::ir::ability::Ability;
use gx_front::ir::card::Card;
use gx_front::ir::cost::CostPart;
use gx_front::ir::effect::{Effect, Recipient, TargetKind};
use gx_front::ir::filter::{CardType, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_front::ir::value::Value;
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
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
    /// Four seats, each library 40 cards cycling card ids 1 to `ids`,
    /// paid automatically (05 "Automatic payment").
    fn new(book: RealBook) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let ids = w.book.len() as u16;
        let deck: Vec<u16> = (0..40).map(|i| 1 + (i % ids)).collect();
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
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }
    /// The posing frame's legal list.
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
    /// Two of each land (card ids from 3) onto the battlefield, every seat.
    fn lands(&mut self) {
        for s in 0..4u8 {
            for id in 3..=self.book.len() as u16 {
                for _ in 0..2 {
                    self.put(s, id, zone::battlefield(4));
                }
            }
        }
    }
    fn life(&self, s: u8) -> i32 {
        self.g.seats[usize::from(s)].life
    }
    fn hand(&self, s: u8) -> u16 {
        self.g.zones[zone::hand(usize::from(s)) as usize].len
    }
    fn zone_of(&self, slot: u16) -> u8 {
        self.g.slots[usize::from(slot)].zone
    }
    fn owner(&self, slot: u16) -> u8 {
        self.g.slots[usize::from(slot)].owner()
    }
    /// Steps to the first priority decision listing a `class` action; every
    /// seat keeps its hand and declares no
    /// attack or block. `setup` runs once, at the first priority (after the
    /// mulligans, so what it puts in a hand stays there).
    fn until(&mut self, class: u8, setup: impl FnOnce(&mut Self)) -> (Decision, [u32; 256], usize) {
        let mut setup = Some(setup);
        let mut o = self.step();
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            let (l, n) = self.list(&d);
            let find = |c: u8| l[..n].iter().position(|&x| class_of(x) == c);
            let at = match d.kind {
                DecisionKind::Mulligan => find(class::KEEP).unwrap_or(0),
                DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => {
                    find(class::DONE).unwrap_or(0)
                }
                DecisionKind::Priority => {
                    if let Some(f) = setup.take() {
                        f(self);
                    }
                    // Once per step (an empty pool): a mana event is an
                    // action, so adding at every priority would keep the
                    // step from ending (CR 117.4).
                    let (l, n) = self.list(&d);
                    if l[..n].iter().any(|&c| class_of(c) == class) {
                        return (d, l, n);
                    }
                    // An activated ability is listed when the pool pays it:
                    // the active seat taps its lands first (CR 605.3a).
                    let active = self.g.header.seat_fields[2];
                    let tap = l[..n].iter().position(|&c| class_of(c) == class::MANA);
                    let at = match tap {
                        Some(i) if class == class::ACTIVATE && d.seat == active => i,
                        _ => 0,
                    };
                    o = self.apply(&d, at as u16);
                    continue;
                }
                _ => 0,
            };
            o = self.apply(&d, at as u16);
        }
        panic!("no action of class {class:#x} offered");
    }
    /// Answers `d` with `i`, then passes every priority until the stack is
    /// empty; answers a mana window with `DONE` (the pool pays).
    fn resolve(&mut self, d: &Decision, i: u16) {
        let mut o = self.apply(d, i);
        for _ in 0..64 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            let (l, n) = self.list(&d);
            let l = &l[..n];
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
}

/// The lowered pool, or None (the release is absent).
fn pool() -> Option<Vec<Lowered>> {
    let dir = ogram::default_dir()?;
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    Some(lower::cached(&rel).expect("the faces decode"))
}

/// `cards`, then one basic land of each colour (CR 305.6), ids from 3.
fn with_lands<'a>(pool: &'a [Lowered], cards: &[&'a Lowered]) -> Vec<&'a Lowered> {
    let mut v = cards.to_vec();
    for name in ["Plains", "Island", "Swamp", "Mountain", "Forest"] {
        let land = pool.iter().find(|l| {
            l.card.is(CardType::Land)
                && l.card.supertypes == [gx_front::ir::filter::Supertype::Basic]
                && l.card.subtypes.len() == 1
                && l.card.subtypes[0] == name
                && compiled(l).is_some()
        });
        v.push(land.expect("a basic land of each type"));
    }
    v
}

fn compiled(l: &Lowered) -> Option<Row> {
    gx_compile::layout::compile(&l.card, &gx_compile::filter::Subtypes::default()).ok()
}

fn spell_of(c: &Card) -> Option<&gx_front::ir::effect::Body> {
    c.abilities.iter().find_map(|a| match a {
        Ability::Spell(b) => Some(b),
        _ => None,
    })
}

/// A vanilla creature: no abilities, positive toughness.
fn vanilla(l: &Lowered) -> bool {
    l.card.is(CardType::Creature)
        && l.card.abilities.is_empty()
        && l.card.pt.is_some_and(|p| p.1 > 0)
        && l.card.types.len() == 1
}

fn find(pool: &[Lowered], f: impl Fn(&Lowered, &Row) -> bool) -> Option<&Lowered> {
    pool.iter().find(|l| compiled(l).is_some_and(|r| f(l, &r)))
}

/// What the simple effects do to (target seat's life, caster's life,
/// caster's hand), for a body that is only these.
fn expected(effects: &[Effect]) -> Option<(i32, i32, i32)> {
    let mut d = (0, 0, 0);
    for e in effects {
        let n = |v: &Value| match v {
            Value::Fixed(n) => Some(*n),
            _ => None,
        };
        match e {
            Effect::Damage {
                to: Recipient::Target(0),
                amount,
            } => d.0 -= n(amount)?,
            Effect::GainLife(PlayerSet::One(PlayerRef::You), v) => d.1 += n(v)?,
            Effect::LoseLife(PlayerSet::One(PlayerRef::You), v) => d.1 -= n(v)?,
            Effect::LoseLife(PlayerSet::One(PlayerRef::Target(0)), v) => d.0 -= n(v)?,
            Effect::GainLife(PlayerSet::One(PlayerRef::Target(0)), v) => d.0 += n(v)?,
            Effect::Draw(PlayerSet::One(PlayerRef::You), v) => d.2 += n(v)?,
            _ => return None,
        }
    }
    Some(d)
}

/// A one-target body that only hurts its target player: its life change.
fn hurts_target(b: &gx_front::ir::effect::Body) -> Option<i32> {
    use gx_front::ir::filter::Filter;
    let [t] = b.targets.as_slice() else {
        return None;
    };
    let player = matches!(t.kind, TargetKind::Player | TargetKind::Any) && t.filter == Filter::Any;
    let (a, dc, dh) = expected(&b.effects)?;
    (player && a < 0 && (dc, dh) == (0, 0)).then_some(a)
}

/// Battlefield objects now.
fn on_battlefield(w: &World) -> usize {
    w.g.zones[zone::battlefield(4) as usize].len as usize
}

/// Family: an activated ability with a target (CR 602.2b, 601.2c): the
/// activator chooses it after the ability goes on the stack (the first
/// candidate), and the effect removes it from the battlefield.
#[test]
fn an_activated_ability_with_a_target_resolves() {
    let Some(pool) = pool() else {
        println!("real_gaps: SKIP: {}", ogram::ABSENT);
        return;
    };
    let creature = find(&pool, |l, _| vanilla(l)).expect("a vanilla creature");
    let src = find(&pool, |l, r| {
        let [Ability::Activated { cost, body, limits }] = l.card.abilities.as_slice() else {
            return false;
        };
        let plain = cost
            .parts
            .iter()
            .all(|p| matches!(p, CostPart::Mana(m) if m.x == 0) || *p == CostPart::Tap);
        let removes = matches!(
            body.effects.as_slice(),
            [Effect::Destroy(ObjSet::One(ObjRef::Target(0)))]
                | [Effect::Move(ObjSet::One(ObjRef::Target(0)), _)]
        );
        r.types == types::ARTIFACT
            && plain
            && !limits.sorcery
            && removes
            && matches!(
                body.targets.as_slice(),
                [t] if t.kind == TargetKind::Object(Zone::Battlefield)
            )
    })
    .expect("an artifact with a targeted removal ability");
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[creature, src])).unwrap());
    let armed = gx_alloc::check::arm();
    let (d, l, ln) = w.until(class::ACTIVATE, |w| {
        w.lands();
        for s in 0..4u8 {
            w.put(s, 2, zone::battlefield(4));
            w.put(s, 1, zone::battlefield(4));
        }
    });
    let at = l[..ln]
        .iter()
        .position(|&c| class_of(c) == class::ACTIVATE)
        .unwrap();
    let before = on_battlefield(&w);
    w.resolve(&d, at as u16);
    assert_eq!(
        on_battlefield(&w) + 1,
        before,
        "608.2b: the chosen target left"
    );
    assert_eq!(armed.disarm(), 0);
}

/// Family: a triggered ability with a target (CR 603.3d): "when this
/// enters" puts it on the stack, its controller chooses the target (the
/// first candidate, seat 0), and it resolves.
#[test]
fn a_trigger_chooses_its_target_as_it_is_put() {
    use gx_front::ir::ability::TriggerEvent;
    use gx_front::ir::filter::Filter;
    let Some(pool) = pool() else {
        println!("real_gaps: SKIP: {}", ogram::ABSENT);
        return;
    };
    let creature = find(&pool, |l, _| vanilla(l)).expect("a vanilla creature");
    let (trig, a) = pool
        .iter()
        .find_map(|l| {
            let [Ability::Triggered { event, body }] = l.card.abilities.as_slice() else {
                return None;
            };
            let enters = *event
                == TriggerEvent::ZoneChange {
                    from: None,
                    to: Zone::Battlefield,
                    objects: Filter::SameObject(ObjRef::Source),
                };
            (enters && l.card.types == [CardType::Creature] && compiled(l).is_some())
                .then(|| hurts_target(body).map(|a| (l, a)))
                .flatten()
        })
        .expect("an enters trigger with a target");
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[trig, creature])).unwrap());
    let armed = gx_alloc::check::arm();
    let (d, l, ln) = w.until(class::CAST, |w| {
        w.lands();
        for s in 0..4u8 {
            w.put(s, 1, zone::hand(usize::from(s)));
        }
    });
    let at = l[..ln]
        .iter()
        .position(|&c| {
            class_of(c) == class::CAST
                && w.g.slots[usize::from(gx_core::control::cast::split(arg_of(c)).0)].card == 1
        })
        .expect("the creature is castable");
    let before = w.life(0);
    w.resolve(&d, at as u16);
    assert_eq!(w.life(0) - before, a, "603.3d: the chosen target");
    assert_eq!(armed.disarm(), 0);
}

/// Family: an effect on each object of a set (CR 608.2c): a spell that
/// destroys every creature, one event batch, leaves none.
#[test]
fn a_spell_destroys_each_creature() {
    use gx_front::ir::filter::Filter;
    let Some(pool) = pool() else {
        println!("real_gaps: SKIP: {}", ogram::ABSENT);
        return;
    };
    let creature = find(&pool, |l, _| vanilla(l)).expect("a vanilla creature");
    let wrath = find(&pool, |l, _| {
        let all = Effect::Destroy(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)]),
        });
        l.card.abilities.len() == 1
            && spell_of(&l.card).is_some_and(|b| b.targets.is_empty() && b.effects == [all.clone()])
    })
    .expect("a spell that destroys each creature");
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[wrath, creature])).unwrap());
    let armed = gx_alloc::check::arm();
    let mut bodies = [Ref::from_u32(0); 4];
    let (d, l, ln) = w.until(class::CAST, |w| {
        w.lands();
        for s in 0..4u8 {
            bodies[usize::from(s)] = w.put(s, 2, zone::battlefield(4));
            w.put(s, 1, zone::hand(usize::from(s)));
        }
    });
    let at = l[..ln]
        .iter()
        .position(|&c| {
            class_of(c) == class::CAST
                && w.g.slots[usize::from(gx_core::control::cast::split(arg_of(c)).0)].card == 1
        })
        .expect("the spell is castable");
    w.resolve(&d, at as u16);
    for b in bodies {
        assert_ne!(w.zone_of(b.slot), zone::battlefield(4), "701.8: destroyed");
    }
    assert_eq!(armed.disarm(), 0);
}

/// Family: an effect on each opponent (CR 102.3): every other seat loses
/// the life, the caster none.
#[test]
fn a_spell_hurts_each_opponent() {
    let Some(pool) = pool() else {
        println!("real_gaps: SKIP: {}", ogram::ABSENT);
        return;
    };
    let creature = find(&pool, |l, _| vanilla(l)).expect("a vanilla creature");
    let (drain, n) = pool
        .iter()
        .find_map(|l| {
            let b = spell_of(&l.card)?;
            let [
                Effect::Damage {
                    to: Recipient::Players(PlayerSet::Opponents(PlayerRef::You)),
                    amount: Value::Fixed(n),
                },
            ] = b.effects.as_slice()
            else {
                return None;
            };
            (b.targets.is_empty() && l.card.abilities.len() == 1 && compiled(l).is_some())
                .then_some((l, *n))
        })
        .expect("a spell where each opponent loses life");
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[drain, creature])).unwrap());
    let armed = gx_alloc::check::arm();
    let (d, l, ln) = w.until(class::CAST, |w| {
        w.lands();
        for s in 0..4u8 {
            w.put(s, 1, zone::hand(usize::from(s)));
        }
    });
    let seat = d.seat;
    let at = l[..ln]
        .iter()
        .position(|&c| {
            class_of(c) == class::CAST
                && w.g.slots[usize::from(gx_core::control::cast::split(arg_of(c)).0)].card == 1
        })
        .expect("the spell is castable");
    let before: [i32; 4] = core::array::from_fn(|s| w.life(s as u8));
    w.resolve(&d, at as u16);
    for s in 0..4u8 {
        let want = if s == seat { 0 } else { -n };
        assert_eq!(w.life(s) - before[usize::from(s)], want, "seat {s}");
    }
    assert_eq!(armed.disarm(), 0);
}

/// Family: an activated ability whose cost sacrifices its source (CR
/// 602.2b, 701.21a): the source goes to its owner's graveyard as the cost
/// is paid, and the effect still resolves (608.2b reads no source).
#[test]
fn a_sacrifice_cost_is_paid_and_the_ability_resolves() {
    let Some(pool) = pool() else {
        println!("real_gaps: SKIP: {}", ogram::ABSENT);
        return;
    };
    let creature = find(&pool, |l, _| vanilla(l)).expect("a vanilla creature");
    let (art, i, dc, dh) = pool
        .iter()
        .find_map(|l| {
            let r = compiled(l)?;
            if r.types != types::ARTIFACT || !r.triggers.is_empty() {
                return None;
            }
            let acts = l.card.abilities.iter().filter_map(|a| match a {
                Ability::Activated { cost, body, .. } => Some((cost, body)),
                _ => None,
            });
            acts.enumerate().find_map(|(i, (cost, body))| {
                let sac = cost.parts.iter().any(|p| {
                    matches!(
                        p,
                        CostPart::Sacrifice {
                            set: ObjSet::One(ObjRef::Source),
                            ..
                        }
                    )
                });
                let other = cost
                    .parts
                    .iter()
                    .all(|p| matches!(p, CostPart::Mana(_) | CostPart::Sacrifice { .. }));
                let (a, dc, dh) = expected(&body.effects)?;
                (sac && other && body.targets.is_empty() && a == 0 && (dc, dh) != (0, 0))
                    .then_some((l, i as u32, dc, dh))
            })
        })
        .expect("an artifact that sacrifices itself");
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[creature, art])).unwrap());
    let armed = gx_alloc::check::arm();
    let (d, l, ln) = w.until(class::ACTIVATE, |w| {
        w.lands();
        for s in 0..4u8 {
            w.put(s, 2, zone::battlefield(4));
        }
    });
    let seat = d.seat;
    let at = l[..ln]
        .iter()
        .position(|&c| class_of(c) == class::ACTIVATE && arg_of(c) & 0xff == i)
        .expect("the sacrifice ability is listed");
    let (lc, hc) = (w.life(seat), i32::from(w.hand(seat)));
    w.resolve(&d, at as u16);
    let graves = |w: &World| -> usize {
        (0..w.g.slots.len() as u16)
            .filter(|&i| w.g.slots[usize::from(i)].card == 2)
            .filter(|&i| w.zone_of(i) == zone::graveyard(usize::from(w.owner(i))))
            .count()
    };
    assert_eq!(graves(&w), 1, "701.21a: sacrificed");
    assert_eq!(w.life(seat) - lc, dc, "its controller's life");
    assert_eq!(i32::from(w.hand(seat)) - hc, dh, "its controller's hand");
    assert_eq!(armed.disarm(), 0);
}

// ------------------------------------------------- wave 6: largest refusals

/// Every target spec of a compiled row: the spell's, abilities', triggers'.
fn specs(r: &Row) -> Vec<gx_prog::spell::Target> {
    r.targets
        .iter()
        .chain(r.abilities.iter().flat_map(|a| a.targets.iter()))
        .chain(r.triggers.iter().flat_map(|t| t.targets.iter()))
        .copied()
        .collect()
}

/// The IR target filters of a card, in the order [`specs`] lists them.
fn ir_targets(c: &Card) -> Vec<&gx_front::ir::effect::Target> {
    let mut v = Vec::new();
    for pass in 0..3 {
        for a in &c.abilities {
            match (pass, a) {
                (0, Ability::Spell(b))
                | (1, Ability::Activated { body: b, .. })
                | (2, Ability::Triggered { body: b, .. }) => v.extend(b.targets.iter()),
                _ => {}
            }
        }
    }
    v
}

/// Whether `v` is a legal target of `spec` for seat 0, source `src`.
fn legal_for(w: &mut World, spec: &gx_prog::spell::Target, v: u32, src: u32) -> bool {
    w.with(|cx| gx_core::target::legal(cx, spec, v, (0, src), 0).unwrap())
}

/// Family: a subtype in a target filter (CR 205.3, 115.1): a creature
/// whose face has the subtype is legal, one without is not; the ids are
/// the program's own table.
#[test]
fn a_subtype_filter_tests_the_face() {
    use gx_front::ir::filter::Filter;
    let Some(pool) = pool() else {
        println!("real_gaps: SKIP: {}", ogram::ABSENT);
        return;
    };
    // "Target <subtype> creature" or "target <subtype>" on the battlefield.
    let plain = |f: &Filter| -> Option<String> {
        let one = |x: &Filter| match x {
            Filter::Subtype(s) => Some(Some(s.clone())),
            Filter::Type(CardType::Creature) | Filter::Permanent => Some(None),
            _ => None,
        };
        match f {
            Filter::AllOf(v) => v
                .iter()
                .map(one)
                .collect::<Option<Vec<_>>>()?
                .into_iter()
                .flatten()
                .next(),
            x => one(x)?,
        }
    };
    let (card, k, s) = pool
        .iter()
        .find_map(|l| {
            let ts = ir_targets(&l.card);
            let r = compiled(l)?;
            (ts.len() == specs(&r).len()).then_some(())?;
            ts.iter().enumerate().find_map(|(k, t)| {
                (t.kind == TargetKind::Object(Zone::Battlefield))
                    .then(|| plain(&t.filter))
                    .flatten()
                    .map(|s| (l, k, s))
            })
        })
        .expect("a target filter on a subtype");
    let yes = find(&pool, |l, _| vanilla(l) && l.card.subtypes.contains(&s)).expect("one with it");
    let no = find(&pool, |l, _| vanilla(l) && !l.card.subtypes.contains(&s)).expect("one without");
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[card, yes, no])).unwrap());
    let spec = specs(w.book.row(1).unwrap())[k];
    let (a, b) = (
        w.put(0, 2, zone::battlefield(4)),
        w.put(0, 3, zone::battlefield(4)),
    );
    let armed = gx_alloc::check::arm();
    assert!(
        legal_for(&mut w, &spec, a.to_u32(), 0),
        "205.3: it has the subtype"
    );
    assert!(
        !legal_for(&mut w, &spec, b.to_u32(), 0),
        "115.1: it lacks it"
    );
    assert_eq!(armed.disarm(), 0);
}

/// Family: "another target" on an ability (CR 115.1 family, 109.2): with
/// two copies of the source on the battlefield, the other copy is legal
/// and the source is not.
#[test]
fn another_target_excludes_the_source() {
    use gx_front::ir::filter::Filter;
    let Some(pool) = pool() else {
        println!("real_gaps: SKIP: {}", ogram::ABSENT);
        return;
    };
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    let types = |f: &Filter, c: &Card| match f {
        Filter::AllOf(v) => {
            v.iter().all(|x| match x {
                Filter::Type(t) => c.is(*t),
                Filter::Permanent => true,
                x => *x == other,
            }) && v.contains(&other)
        }
        _ => false,
    };
    let (card, k) = pool
        .iter()
        .find_map(|l| {
            let ts = ir_targets(&l.card);
            let r = compiled(l)?;
            (ts.len() == specs(&r).len()).then_some(())?;
            ts.iter()
                .position(|t| {
                    t.kind == TargetKind::Object(Zone::Battlefield) && types(&t.filter, &l.card)
                })
                .map(|k| (l, k))
        })
        .expect("an ability with another target");
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[card])).unwrap());
    let spec = specs(w.book.row(1).unwrap())[k];
    let (src, two) = (
        w.put(0, 1, zone::battlefield(4)),
        w.put(0, 1, zone::battlefield(4)),
    );
    let armed = gx_alloc::check::arm();
    assert!(
        !legal_for(&mut w, &spec, src.to_u32(), src.to_u32()),
        "not the source"
    );
    assert!(
        legal_for(&mut w, &spec, two.to_u32(), src.to_u32()),
        "another copy"
    );
    assert_eq!(armed.disarm(), 0);
}

/// Family: "target player or planeswalker" (CR 115.4, 115.1): a seat is
/// legal, a creature is not.
#[test]
fn a_player_or_planeswalker_target() {
    use gx_front::ir::filter::Filter;
    let Some(pool) = pool() else {
        println!("real_gaps: SKIP: {}", ogram::ABSENT);
        return;
    };
    let creature = find(&pool, |l, _| vanilla(l)).expect("a vanilla creature");
    let (card, k) = pool
        .iter()
        .find_map(|l| {
            let ts = ir_targets(&l.card);
            let r = compiled(l)?;
            (ts.len() == specs(&r).len()).then_some(())?;
            ts.iter()
                .position(|t| {
                    t.kind == TargetKind::Any && t.filter == Filter::Type(CardType::Planeswalker)
                })
                .map(|k| (l, k))
        })
        .expect("a player or planeswalker target");
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[card, creature])).unwrap());
    let spec = specs(w.book.row(1).unwrap())[k];
    let c = w.put(1, 2, zone::battlefield(4));
    let armed = gx_alloc::check::arm();
    assert!(legal_for(&mut w, &spec, 1, 0), "a player");
    assert!(!legal_for(&mut w, &spec, c.to_u32(), 0), "not a creature");
    assert_eq!(armed.disarm(), 0);
}
