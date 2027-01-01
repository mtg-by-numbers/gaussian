//! The front end's first families, proved on real cards (wave 6): for each
//! family a pool card chosen by its shape (never by name) is lowered,
//! compiled into program rows, and played through the engine with the
//! result its IR says, under the armed checking allocator (zero
//! allocations). Prints counts and kind names only. Skips, saying so, when
//! the release is absent.
//!
//! - a targeted spell whose target has a context-patched filter ("an
//!   opponent controls", CR 109.5, 115.1): the caster's own creature is not
//!   offered, the opponent's is, and it is destroyed (701.8);
//! - a spell that moves its target to its owner's hand (CR 400.3, 400.7);
//! - a spell of several effects in order (CR 608.2c);
//! - an activated ability with a mana cost that uses the stack (CR 602.2,
//!   602.2b, 605.1a: no mana-ability bit).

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
use gx_prog::filter::patch;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// Slot codes in a `Choose` list start here (seats below).
const SLOT_BASE: u32 = 16;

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

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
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

const CREATURE: &str = "0056e07b-416b-487e-9e6c-3697db402dd4";

fn by_id<'a>(pool: &'a [Lowered], id: &str) -> &'a Lowered {
    pool.iter()
        .find(|l| l.oracle_id == id)
        .unwrap_or_else(|| panic!("pinned card {id} lowers"))
}

fn pinned<'a>(pool: &'a [Lowered], id: &str, f: impl Fn(&Lowered, &Row) -> bool) -> &'a Lowered {
    let l = by_id(pool, id);
    let r = compiled(l).unwrap_or_else(|| panic!("pinned card {id} compiles"));
    assert!(f(l, &r), "pinned card {id} keeps its shape");
    l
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

/// Family: a target filter with a context patch, here "a creature card
/// you own in a graveyard" (CR 108.3, 109.2, 115.1, 404): only the
/// caster's own graveyard creature cards are offered, and the chosen one
/// returns to its owner's hand (400.3).
#[test]
fn a_filtered_target_offers_only_what_passes_and_resolves() {
    const SPELL: &str = "0b8a508b-20c0-4a87-a73a-08af72c39a0a";
    let Some(pool) = pool() else {
        println!("real_families: SKIP: {}", ogram::ABSENT);
        return;
    };
    let creature = pinned(&pool, CREATURE, |l, _| vanilla(l));
    let cr = compiled(creature).unwrap();
    let spell = pinned(&pool, SPELL, |l, r| {
        let Some(b) = spell_of(&l.card) else {
            return false;
        };
        let one = matches!(b.targets.as_slice(), [t] if t.kind == TargetKind::Object(Zone::Graveyard))
            && matches!(
                b.effects.as_slice(),
                [Effect::Move(
                    ObjSet::One(ObjRef::Target(0)),
                    gx_front::ir::effect::Destination::Hand
                )]
            );
        let Some(f) = r.targets.first().map(|t| t.filter) else {
            return false;
        };
        let c = f.clauses[0];
        let colours = gx_view::chars::colour_byte(u64::from(cr.colours)) as u128;
        let sig = u128::from(cr.types) | colours << 24 | 1u128 << (48 + 3) | 1u128 << (64 + 13);
        let m = c.mask & !(0xffu128 << 40);
        one && f.n == 1 && f.atoms_n == 0 && c.patch == patch::OWNER_EQ && sig & m == c.want & m
    });
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[creature, spell])).unwrap());
    let armed = gx_alloc::check::arm();
    let mut mine = [Ref {
        slot: 0,
        incarnation: 0,
    }; 4];
    let (d, l, ln) = w.until(class::CAST, |w| {
        w.lands();
        for s in 0..4u8 {
            w.put(s, 2, zone::hand(usize::from(s)));
            mine[usize::from(s)] = w.put(s, 1, zone::graveyard(usize::from(s)));
        }
    });
    let at = l[..ln]
        .iter()
        .position(|&c| {
            class_of(c) == class::CAST
                && w.g.slots[usize::from(gx_core::control::cast::split(arg_of(c)).0)].card == 2
        })
        .expect("the spell is castable");
    let caster = d.seat;
    let t = decision(w.apply(&d, at as u16));
    assert_eq!(t.kind, DecisionKind::Choose);
    let (buf, n) = w.list(&t);
    let own = mine[usize::from(caster)].slot;
    let mut slots = buf[..n]
        .iter()
        .filter(|&&c| arg_of(c) >= SLOT_BASE)
        .map(|&c| (arg_of(c) - SLOT_BASE) as u16);
    assert!(slots.all(|s| s == own), "108.3: only the caster's own card");
    let pick = buf[..n]
        .iter()
        .position(|&c| arg_of(c) == SLOT_BASE + u32::from(own))
        .expect("the caster's own card is offered");
    w.resolve(&t, pick as u16);
    assert_eq!(
        w.zone_of(own),
        zone::hand(usize::from(caster)),
        "400.3: back to its owner's hand"
    );
    assert_eq!(armed.disarm(), 0);
}

/// Family: a move of the target to its owner's hand (CR 400.3, 400.7).
#[test]
fn a_bounce_spell_returns_its_target_to_its_owners_hand() {
    let Some(pool) = pool() else {
        println!("real_families: SKIP: {}", ogram::ABSENT);
        return;
    };
    const SPELL: &str = "27ffdf11-bb7f-40bf-94c4-6bfbc41668e5";
    let creature = pinned(&pool, CREATURE, |l, _| vanilla(l));
    let spell = pinned(&pool, SPELL, |l, r| {
        let Some(b) = spell_of(&l.card) else {
            return false;
        };
        b.targets.len() == 1
            && matches!(b.targets[0].kind, TargetKind::Object(Zone::Battlefield))
            && matches!(
                b.effects.as_slice(),
                [Effect::Move(
                    ObjSet::One(ObjRef::Target(0)),
                    gx_front::ir::effect::Destination::Hand
                )]
            )
            && r.targets[0].filter.is_any()
    });
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[creature, spell])).unwrap());
    let armed = gx_alloc::check::arm();
    let (d, l, ln) = w.until(class::CAST, |w| {
        w.lands();
        for s in 0..4u8 {
            w.put(s, 2, zone::hand(usize::from(s)));
            w.put(s, 1, zone::battlefield(4));
        }
    });
    let at = l[..ln]
        .iter()
        .position(|&c| {
            class_of(c) == class::CAST
                && w.g.slots[usize::from(gx_core::control::cast::split(arg_of(c)).0)].card == 2
        })
        .unwrap();
    let t = decision(w.apply(&d, at as u16));
    let (buf, n) = w.list(&t);
    let offered = &buf[..n];
    let pick = offered
        .iter()
        .position(|&c| {
            arg_of(c) >= SLOT_BASE && w.g.slots[(arg_of(c) - SLOT_BASE) as usize].card == 1
        })
        .unwrap();
    let victim = (arg_of(offered[pick]) - SLOT_BASE) as u16;
    let owner = w.owner(victim);
    let before = w.hand(owner);
    w.resolve(&t, pick as u16);
    assert_eq!(
        w.zone_of(victim),
        zone::hand(usize::from(owner)),
        "400.3: its owner's hand"
    );
    assert!(w.hand(owner) > before || owner == d.seat);
    assert_eq!(armed.disarm(), 0);
}

/// Family: several effects in order (CR 608.2c), on a player target.
#[test]
fn a_spell_of_several_effects_does_each_in_order() {
    let Some(pool) = pool() else {
        println!("real_families: SKIP: {}", ogram::ABSENT);
        return;
    };
    const SPELL: &str = "13718d93-fe46-4a18-a511-88649ef1c9de";
    let creature = pinned(&pool, CREATURE, |l, _| vanilla(l));
    let spell = pinned(&pool, SPELL, |l, _| {
        let Some(b) = spell_of(&l.card) else {
            return false;
        };
        b.effects.len() >= 2
            && matches!(b.targets.as_slice(), [t] if t.kind == TargetKind::Player)
            && expected(&b.effects).is_some()
    });
    let (dt, dc, dh) = expected(&spell_of(&spell.card).unwrap().effects).unwrap();
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[creature, spell])).unwrap());
    let armed = gx_alloc::check::arm();
    let (d, l, ln) = w.until(class::CAST, |w| {
        w.lands();
        for s in 0..4u8 {
            w.put(s, 2, zone::hand(usize::from(s)));
        }
    });
    let caster = d.seat;
    let at = l[..ln]
        .iter()
        .position(|&c| {
            class_of(c) == class::CAST
                && w.g.slots[usize::from(gx_core::control::cast::split(arg_of(c)).0)].card == 2
        })
        .unwrap();
    let t = decision(w.apply(&d, at as u16));
    let (buf, n) = w.list(&t);
    let offered = &buf[..n];
    let pick = offered
        .iter()
        .position(|&c| arg_of(c) < SLOT_BASE && arg_of(c) != u32::from(caster))
        .unwrap();
    let target = arg_of(offered[pick]) as u8;
    let (lt, lc, hc) = (w.life(target), w.life(caster), i32::from(w.hand(caster)));
    w.resolve(&t, pick as u16);
    assert_eq!(w.life(target) - lt, dt, "the target's life");
    assert_eq!(w.life(caster) - lc, dc, "the caster's life");
    assert_eq!(i32::from(w.hand(caster)) - hc, dh, "the caster's hand");
    assert_eq!(armed.disarm(), 0);
}

/// Family: an activated ability with a mana cost and no mana effect: it
/// uses the stack and resolves (CR 602.2, 602.2b, 605.1a).
#[test]
fn an_activated_ability_with_a_mana_cost_resolves_from_the_stack() {
    let Some(pool) = pool() else {
        println!("real_families: SKIP: {}", ogram::ABSENT);
        return;
    };
    const ARTIFACT: &str = "39ee576a-0803-4063-9c84-f2b537e4d44c";
    let creature = pinned(&pool, CREATURE, |l, _| vanilla(l));
    let artifact = pinned(&pool, ARTIFACT, |l, r| {
        let [Ability::Activated { cost, body, .. }] = l.card.abilities.as_slice() else {
            return false;
        };
        r.types == types::ARTIFACT
            && cost
                .parts
                .iter()
                .any(|p| matches!(p, CostPart::Mana(m) if m.value() > 0))
            && body.targets.is_empty()
            && expected(&body.effects).is_some_and(|e| e != (0, 0, 0) && e.0 == 0)
            && !r.abilities[0].mana
    });
    let Ability::Activated { body, .. } = &artifact.card.abilities[0] else {
        unreachable!()
    };
    let (_, dc, dh) = expected(&body.effects).unwrap();
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[creature, artifact])).unwrap());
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
        .position(|&c| class_of(c) == class::ACTIVATE)
        .unwrap();
    let (lc, hc) = (w.life(seat), i32::from(w.hand(seat)));
    w.resolve(&d, at as u16);
    assert_eq!(w.life(seat) - lc, dc, "its controller's life");
    assert_eq!(i32::from(w.hand(seat)) - hc, dh, "its controller's hand");
    assert_eq!(armed.disarm(), 0);
}

/// The counter ids the compiler writes are the ones the checks read, and the
/// seat counter ids are `gx-state`'s.
#[test]
fn counter_ids_agree() {
    use gx_front::ir::effect::Counter;
    use gx_compile::routine::counter as c;
    use gx_state::event::counter as s;
    use gx_view::sba_cand::counter as v;
    assert_eq!(
        (
            c::PLUS_ONE,
            c::MINUS_ONE,
            c::LOYALTY,
            c::DEFENSE,
            c::STUN,
            c::PAGE,
            c::LORE,
            c::LEVEL,
            c::CHARGE
        ),
        (
            v::PLUS_ONE,
            v::MINUS_ONE,
            v::LOYALTY,
            v::DEFENSE,
            v::STUN,
            v::PAGE,
            v::LORE,
            v::LEVEL,
            v::CHARGE
        )
    );
    // CR 122.1c, 122.1h: the engine's rules read these two by id, and the compiler
    // gives each typed kind its own.
    let kinds = [Counter::Shield, Counter::Finality];
    assert_eq!(
        kinds.map(|k| c::of(k, &gx_compile::filter::Subtypes::default()).expect("an object counter")),
        [v::SHIELD, v::FINALITY]
    );
    assert_eq!(
        (c::SEAT_POISON, c::SEAT_RAD, c::SEAT_ENERGY),
        (s::POISON, s::RAD, s::ENERGY)
    );
    assert_eq!((c::KEYWORD_FROM, c::KEYWORD_TO), (s::KEYWORD_FROM, s::KEYWORD_TO));
}

/// A pinned creature whose one ability is a triggered ability on its own move
/// from `from` to `to`, with an effect on its controller only; and that
/// effect's (life, hand) change.
fn self_trigger<'a>(
    pool: &'a [Lowered],
    id: &str,
    from: Option<Zone>,
    to: Zone,
) -> (&'a Lowered, i32, i32) {
    use gx_front::ir::ability::TriggerEvent;
    use gx_front::ir::filter::Filter;
    let l = by_id(pool, id);
    let [Ability::Triggered { event, body }] = l.card.abilities.as_slice() else {
        panic!("pinned trigger {id} shape");
    };
    let TriggerEvent::ZoneChange {
        from: f,
        to: t,
        objects,
    } = event
    else {
        panic!("pinned trigger {id} event");
    };
    let me = *objects == Filter::SameObject(ObjRef::Source);
    let (a, dc, dh) = expected(&body.effects).expect("pinned trigger effects");
    let ok = me && *f == from && *t == to && body.targets.is_empty() && a == 0;
    assert!(
        ok && (dc, dh) != (0, 0) && l.card.types == [CardType::Creature] && compiled(l).is_some(),
        "pinned trigger {id} compiles"
    );
    (l, dc, dh)
}

/// Family: a triggered ability compiled from card text, "when this enters"
/// (CR 603.2, 603.3, 603.6a): the creature resolves, enters, its trigger
/// is observed after the move, put on the stack and resolves.
#[test]
fn an_enters_trigger_from_card_text_resolves() {
    const TRIG: &str = "05c5752a-6ccb-45ff-bb85-5f89efd5944b";
    let Some(pool) = pool() else {
        println!("real_families: SKIP: {}", ogram::ABSENT);
        return;
    };
    let creature = pinned(&pool, CREATURE, |l, _| vanilla(l));
    let (trig, dc, dh) = self_trigger(&pool, TRIG, None, Zone::Battlefield);
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[trig, creature])).unwrap());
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
        .expect("the creature is castable");
    let (lc, hc) = (w.life(seat), i32::from(w.hand(seat)));
    w.resolve(&d, at as u16);
    assert_eq!(w.life(seat) - lc, dc, "603.3: the trigger resolved");
    assert_eq!(
        i32::from(w.hand(seat)) - hc,
        dh - 1,
        "its controller's hand"
    );
    assert_eq!(armed.disarm(), 0);
}

/// Family: a leaves-the-battlefield trigger compiled from card text, "when
/// this dies" (CR 603.6c, 603.10a, 700.4): a destroy spell kills it, and
/// it triggers from the state before the move.
#[test]
fn a_dies_trigger_from_card_text_looks_back() {
    const TRIG: &str = "070bd1e8-6c61-4b0e-b179-e375b843410f";
    const SPELL: &str = "2f05f3ed-e3b7-4225-b3f2-c12eda335237";
    let Some(pool) = pool() else {
        println!("real_families: SKIP: {}", ogram::ABSENT);
        return;
    };
    let (trig, dc, dh) = self_trigger(&pool, TRIG, Some(Zone::Battlefield), Zone::Graveyard);
    let spell = pinned(&pool, SPELL, |l, r| {
        let Some(b) = spell_of(&l.card) else {
            return false;
        };
        b.targets.len() == 1
            && !r.targets.is_empty()
            && b.targets[0].filter == gx_front::ir::filter::Filter::Type(CardType::Creature)
            && matches!(b.targets[0].kind, TargetKind::Object(Zone::Battlefield))
            && matches!(
                b.effects.as_slice(),
                // "It can't be regenerated" is carried (CR 701.19c, #2146).
                [Effect::DestroyNoRegen(ObjSet::One(ObjRef::Target(0)))]
            )
    });
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[trig, spell])).unwrap());
    let armed = gx_alloc::check::arm();
    let mut mine = [Ref {
        slot: 0,
        incarnation: 0,
    }; 4];
    let (d, l, ln) = w.until(class::CAST, |w| {
        w.lands();
        for s in 0..4u8 {
            mine[usize::from(s)] = w.put(s, 1, zone::battlefield(4));
            w.put(s, 2, zone::hand(usize::from(s)));
        }
    });
    let seat = d.seat;
    let at = l[..ln]
        .iter()
        .position(|&c| {
            class_of(c) == class::CAST
                && w.g.slots[usize::from(gx_core::control::cast::split(arg_of(c)).0)].card == 2
        })
        .expect("the spell is castable");
    let (lc, hc) = (w.life(seat), i32::from(w.hand(seat)));
    let t = decision(w.apply(&d, at as u16));
    let (buf, n) = w.list(&t);
    let own = mine[usize::from(seat)].slot;
    let pick = buf[..n]
        .iter()
        .position(|&c| arg_of(c) == SLOT_BASE + u32::from(own))
        .expect("the caster's creature is a legal target");
    w.resolve(&t, pick as u16);
    assert_eq!(
        w.zone_of(own),
        zone::graveyard(usize::from(seat)),
        "700.4: it died"
    );
    assert_eq!(w.life(seat) - lc, dc, "603.10a: the dies trigger resolved");
    assert_eq!(
        i32::from(w.hand(seat)) - hc,
        dh - 1,
        "its controller's hand"
    );
    assert_eq!(armed.disarm(), 0);
}
