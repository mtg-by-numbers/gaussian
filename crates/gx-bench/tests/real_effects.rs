//! Continuous effects a spell makes (CR 611.2), proved on real cards: a
//! pool card chosen by its shape (never by name) is lowered, compiled and
//! played through the engine under the armed checking allocator (zero
//! allocations). Prints counts and kind names only; skips, saying so, when
//! the release is absent.
//!
//! - a pump on a target lasts until the cleanup step (CR 611.2a, 514.2);
//! - "creatures you control get" fixes its set as it resolves: a creature
//!   that arrives afterwards is not affected (CR 611.2c);
//! - a keyword grant (CR 613.1f);
//! - "gain control until end of turn": the controller changes as it
//!   resolves and returns at cleanup (CR 613.1b, 514.2).

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_compile::layout::Row;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_front::ir::ability::Ability;
use gx_front::ir::change::{Amount, Change};
use gx_front::ir::continuous::Continuous;
use gx_front::ir::effect::{Body, Effect, Recipient, TargetKind};
use gx_front::ir::filter::{CardType, Filter, ObjSet, Relation, Zone};
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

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

/// A vanilla creature: no abilities, positive toughness.
fn vanilla(l: &Lowered) -> bool {
    l.card.is(CardType::Creature)
        && l.card.abilities.is_empty()
        && l.card.pt.is_some_and(|p| p.1 > 0)
        && l.card.types.len() == 1
}

impl World {
    /// Power, toughness, keywords and controller of `o` after the layers.
    fn chars(&mut self, o: Ref) -> (i16, i16, u64, u8) {
        self.with(|cx| {
            cx.pull(ViewId::Chars).unwrap();
            let v = cx.d.view();
            let s = usize::from(o.slot);
            let e = chars::get(&v, s).unwrap();
            (
                chars::power(&v, s).unwrap(),
                chars::toughness(&v, s).unwrap(),
                chars::keywords(&e),
                e.controller(),
            )
        })
    }
    /// Live effect records (06 "Records").
    fn records(&self) -> usize {
        let n = self.g.ce.len();
        (0..n)
            .filter(|&k| self.g.ce_free[k / 32] & (1 << (k % 32)) == 0)
            .count()
    }
    /// Passes every decision until no effect record is live: the turn's
    /// cleanup ended them (CR 514.2).
    fn past_cleanup(&mut self) {
        let mut o = self.step();
        for _ in 0..4000 {
            if self.records() == 0 {
                return;
            }
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            let (l, n) = self.list(&d);
            let at = l[..n]
                .iter()
                .position(|&c| class_of(c) == class::DONE || class_of(c) == class::KEEP)
                .unwrap_or(0);
            o = self.apply(&d, at as u16);
        }
        panic!("the effect never ended");
    }
}

/// The one continuous effect of a one-target instant or sorcery whose body
/// is only that effect, with a creature target.
fn effect_spell(l: &Lowered) -> Option<&Continuous> {
    let [
        Ability::Spell(Body {
            targets, effects, ..
        }),
    ] = l.card.abilities.as_slice()
    else {
        return None;
    };
    let [Effect::Continuous(x)] = effects.as_slice() else {
        return None;
    };
    let creature = |t: &gx_front::ir::effect::Target| {
        t.kind == TargetKind::Object(Zone::Battlefield)
            && t.filter == Filter::Type(CardType::Creature)
    };
    let fits = match &x.on {
        Recipient::Target(0) => matches!(targets.as_slice(), [t] if creature(t)),
        Recipient::Objects(_) => targets.is_empty(),
        _ => false,
    };
    (fits && compiled(l).is_some()).then_some(x)
}

/// The atoms of a filter, nested conjunctions flattened.
fn atoms<'a>(f: &'a Filter, out: &mut Vec<&'a Filter>) {
    match f {
        Filter::AllOf(v) => v.iter().for_each(|x| atoms(x, out)),
        x => out.push(x),
    }
}

fn fixed(c: &Change) -> Option<(i16, i16)> {
    match *c {
        Change::Pump {
            power: Amount::Fixed(p),
            toughness: Amount::Fixed(t),
        } => Some((p, t)),
        _ => None,
    }
}

fn the_pool() -> Option<Vec<Lowered>> {
    let p = pool();
    if p.is_none() {
        println!("real_effects: SKIP: {}", ogram::ABSENT);
    }
    p
}

/// Casts card 1 from the first priority that offers it, after `setup`;
/// returns the caster.
fn cast_first(w: &mut World, setup: impl FnOnce(&mut World)) -> u8 {
    let (mut d, mut l, mut ln) = w.until(class::CAST, setup);
    for _ in 0..200 {
        let at = l[..ln].iter().position(|&c| {
            class_of(c) == class::CAST
                && w.g.slots[usize::from(gx_core::control::cast::split(arg_of(c)).0)].card == 1
        });
        if let Some(at) = at {
            w.resolve(&d, at as u16);
            return d.seat;
        }
        // Another card is castable here: pass, and look again.
        let pass = l[..ln]
            .iter()
            .position(|&c| class_of(c) == class::PASS)
            .unwrap_or(0);
        w.apply(&d, pass as u16);
        (d, l, ln) = w.until(class::CAST, |_| {});
    }
    panic!(
        "the spell is never castable: {:?}",
        w.book.row(1).map(|r| (r.cost, r.timing, &r.targets))
    )
}

const CREATURE: &str = "0056e07b-416b-487e-9e6c-3697db402dd4";

fn by_id<'a>(pool: &'a [Lowered], id: &str) -> &'a Lowered {
    pool.iter()
        .find(|l| l.oracle_id == id)
        .unwrap_or_else(|| panic!("pinned card {id} lowers"))
}

fn pinned_creature(pool: &[Lowered]) -> &Lowered {
    let l = by_id(pool, CREATURE);
    assert!(
        vanilla(l) && compiled(l).is_some(),
        "pinned vanilla creature compiles"
    );
    l
}

/// 611.2a, 514.2: a pump on a target creature applies at resolution and
/// is gone after the cleanup step.
#[test]
fn a_pump_on_a_target_lasts_until_cleanup() {
    const SPELL: &str = "22fa9020-783e-4292-857e-9d45a3458d71";
    let Some(pool) = the_pool() else { return };
    let creature = pinned_creature(&pool);
    let spell = by_id(&pool, SPELL);
    let x = effect_spell(spell).expect("pinned pump spell compiles");
    let [c] = x.changes.as_slice() else {
        panic!("one pump change");
    };
    let (p, t) = fixed(c).expect("fixed pump");
    assert!(x.on == Recipient::Target(0) && p > 0 && t > 0);
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[spell, creature])).unwrap());
    let base = creature.card.pt.unwrap();
    let mut mine = Vec::with_capacity(8);
    let armed = gx_alloc::check::arm();
    cast_first(&mut w, |w| {
        w.lands();
        for s in 0..4u8 {
            mine.push(w.put(s, 2, zone::battlefield(4)));
            w.put(s, 1, zone::hand(usize::from(s)));
        }
    });
    let pumped = mine
        .iter()
        .filter(|&&o| {
            let (pp, tt, _, _) = w.chars(o);
            (pp, tt) == (base.0 + p, base.1 + t)
        })
        .count();
    assert_eq!(pumped, 1, "611.2: one target, pumped");
    assert_eq!(w.records(), 1);
    w.past_cleanup();
    for &o in &mine {
        let (pp, tt, _, _) = w.chars(o);
        assert_eq!((pp, tt), base, "514.2: the effect ended in cleanup");
    }
    assert_eq!(armed.disarm(), 0);
}

/// 611.2c: "creatures you control get" affects the creatures its
/// controller controls as it resolves; one that enters afterwards does not
/// get the bonus. One record holds the locked set.
#[test]
fn a_locked_set_skips_a_later_creature() {
    const SPELL: &str = "0cd28580-d718-4d0b-96e3-a836c2911c27";
    let Some(pool) = the_pool() else { return };
    let creature = pinned_creature(&pool);
    let spell = by_id(&pool, SPELL);
    let x = effect_spell(spell).expect("pinned locked-set spell compiles");
    let (p, t) = x.changes.iter().find_map(fixed).expect("fixed pump");
    let yours = matches!(&x.on, Recipient::Objects(ObjSet::Zone { zone: Zone::Battlefield, players: None, filter })
        if { let mut v = Vec::new(); atoms(filter, &mut v);
            v.contains(&&Filter::Controller(Relation::You))
            && v.contains(&&Filter::Type(CardType::Creature))
            && v.iter().all(|f| matches!(f, Filter::Controller(Relation::You) | Filter::Type(CardType::Creature) | Filter::Permanent | Filter::Any)) });
    assert!(yours && p > 0, "pinned locked-set spell shape");
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[spell, creature])).unwrap());
    let base = creature.card.pt.unwrap();
    let mut mine = Vec::with_capacity(8);
    let armed = gx_alloc::check::arm();
    let caster = cast_first(&mut w, |w| {
        w.lands();
        for s in 0..4u8 {
            // One more land of each colour (card ids from 3 are W U B R G).
            for id in 3..8 {
                w.put(s, id, zone::battlefield(4));
            }
            mine.push(w.put(s, 2, zone::battlefield(4)));
            w.put(s, 1, zone::hand(usize::from(s)));
        }
    });
    assert_eq!(w.records(), 1, "611.2c: one record, one locked set");
    for (s, &o) in mine.iter().enumerate() {
        let want = if s == usize::from(caster) {
            (base.0 + p, base.1 + t)
        } else {
            base
        };
        assert_eq!(w.chars(o).0, want.0, "seat {s}");
    }
    let late = w.put(caster, 2, zone::battlefield(4));
    assert_eq!(
        w.chars(late).0,
        base.0,
        "611.2c: a later creature is not affected"
    );
    assert_eq!(armed.disarm(), 0);
}

/// 613.1f: a keyword granted until end of turn shows on the target.
#[test]
fn a_keyword_grant_on_a_target() {
    const SPELL: &str = "058a8475-649f-433a-b258-42bc03bf40ba";
    let Some(pool) = the_pool() else { return };
    let creature = pinned_creature(&pool);
    let spell = by_id(&pool, SPELL);
    let x = effect_spell(spell).expect("pinned keyword-grant spell compiles");
    let k = x
        .changes
        .iter()
        .find_map(|c| match c {
            Change::GrantKeyword(k) => Some(k.clone()),
            _ => None,
        })
        .expect("keyword grant");
    assert_eq!(x.on, Recipient::Target(0));
    let bit = gx_compile::layout::keyword_bit(k.clone());
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[spell, creature])).unwrap());
    let mut mine = Vec::with_capacity(8);
    let armed = gx_alloc::check::arm();
    cast_first(&mut w, |w| {
        w.lands();
        for s in 0..4u8 {
            mine.push(w.put(s, 2, zone::battlefield(4)));
            w.put(s, 1, zone::hand(usize::from(s)));
        }
    });
    let granted = mine.iter().filter(|&&o| w.chars(o).2 & bit != 0).count();
    assert_eq!(granted, 1, "613.1f: the target gained {k:?}");
    w.past_cleanup();
    assert!(mine.iter().all(|&o| w.chars(o).2 & bit == 0));
    assert_eq!(armed.disarm(), 0);
}

/// 613.1b, 514.2: "gain control of target creature until end of turn":
/// the caster controls it after the resolution and its owner again after
/// cleanup.
#[test]
fn control_until_end_of_turn_returns() {
    const SPELL: &str = "03a0f7ac-de8a-43cf-be15-07d31e9d6188";
    let Some(pool) = the_pool() else { return };
    let creature = pinned_creature(&pool);
    let spell = by_id(&pool, SPELL);
    let [
        Ability::Spell(Body {
            targets, effects, ..
        }),
    ] = spell.card.abilities.as_slice()
    else {
        panic!("pinned control spell shape");
    };
    let steals = effects.iter().any(|e| {
        matches!(e, Effect::Continuous(x) if x.on == Recipient::Target(0) && x.changes.contains(&Change::Control))
    });
    let plain = effects.iter().all(|e| match e {
        Effect::Continuous(x) => x.on == Recipient::Target(0),
        Effect::Untap(ObjSet::One(gx_front::ir::filter::ObjRef::Target(0))) => true,
        _ => false,
    });
    assert!(
        steals && plain && targets.len() == 1 && compiled(spell).is_some(),
        "pinned control spell compiles"
    );
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[spell, creature])).unwrap());
    let mut theirs = Vec::with_capacity(8);
    let armed = gx_alloc::check::arm();
    let caster = cast_first(&mut w, |w| {
        w.lands();
        for s in 0..4u8 {
            // A third Mountain (card ids from 3 are W U B R G).
            w.put(s, 6, zone::battlefield(4));
            w.put(s, 1, zone::hand(usize::from(s)));
        }
        let active = w.g.header.seat_fields[2];
        for s in (0..4u8).filter(|&s| s != active) {
            theirs.push((s, w.put(s, 2, zone::battlefield(4))));
        }
    });
    let n = theirs
        .iter()
        .filter(|&&(_, o)| w.chars(o).3 == caster)
        .count();
    assert_eq!(n, 1, "613.1b: the caster controls the target");
    let &(owner, o) = theirs
        .iter()
        .find(|&&(_, o)| w.chars(o).3 == caster)
        .unwrap();
    assert_eq!(
        w.g.slots[usize::from(o.slot)].controller(),
        caster,
        "the store follows layer 2"
    );
    w.past_cleanup();
    // The follow runs at the next check (sba::check).
    w.step();
    assert_eq!(w.chars(o).3, owner, "514.2: control returns at cleanup");
    assert_eq!(armed.disarm(), 0);
}

/// 701.19c, 701.8: "Destroy target creature. It can't be regenerated. Its
/// controller creates a 3/3 creature token": a creature with a regeneration
/// shield is destroyed anyway, the shield stays unused, and its controller
/// gets the token (#2146).
#[test]
fn a_destroy_that_cant_be_regenerated_ignores_the_shield() {
    use gx_front::ir::filter::ObjRef as IrRef;
    use gx_state::event::emit::{SHIELD_WORDS, shield_flag};
    use gx_state::store::d07_replacement::Shield;
    const SPELL: &str = "05849bd6-8f38-4031-be2b-e2aa03beb8cc";
    let Some(pool) = the_pool() else { return };
    let creature = pinned_creature(&pool);
    let spell = by_id(&pool, SPELL);
    let [
        Ability::Spell(Body {
            targets, effects, ..
        }),
    ] = spell.card.abilities.as_slice()
    else {
        panic!("pinned destroy spell shape");
    };
    assert!(
        targets.len() == 1
            && effects.first() == Some(&Effect::DestroyNoRegen(ObjSet::One(IrRef::Target(0))))
            && compiled(spell).is_some(),
        "pinned can't-be-regenerated destroy compiles: {effects:?}"
    );
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[spell, creature])).unwrap());
    let (mut victim, mut owner, mut row) = (Ref::from_u32(0), 0u8, 0usize);
    let armed = gx_alloc::check::arm();
    cast_first(&mut w, |w| {
        w.lands();
        for s in 0..4u8 {
            w.put(s, 1, zone::hand(usize::from(s)));
        }
        owner = (w.g.header.seat_fields[2] + 1) % 4;
        victim = w.put(owner, 2, zone::battlefield(4));
        // CR 701.19a: a regeneration shield on the only creature.
        let mut sh = Shield {
            recipient: victim.to_u32(),
            source: victim.to_u32(),
            remaining: 1,
            flags: shield_flag::REGENERATION | shield_flag::ONCE,
            ..Shield::ZERO
        };
        sh.set_controller(owner);
        let mut words = [0u16; SHIELD_WORDS];
        let add = gx_core::replace::add_event(&*w.g, &sh, &mut words, 0, 0).expect("a shield row");
        row = add.c() as usize;
        w.with(|cx| cx.emit_with(&add, &words).expect("ShieldAdd"));
    });
    let s = &w.g.slots[usize::from(victim.slot)];
    assert_eq!(
        s.zone,
        zone::graveyard(usize::from(owner)),
        "701.19c: destroyed"
    );
    assert_ne!(s.incarnation, victim.incarnation, "a new object (CR 400.7)");
    assert_eq!(
        w.g.shields_free[row / 32] & (1 << (row % 32)),
        0,
        "701.19c: the shield was not applied, so it is still there"
    );
    let bf = zone::battlefield(4);
    let mut tokens = 0;
    for i in 0..w.g.slots.len() {
        let (zn, ctl, incarnation) = {
            let s = &w.g.slots[i];
            (s.zone, s.controller(), s.incarnation)
        };
        let o = Ref {
            slot: i as u16,
            incarnation,
        };
        if zn == bf && ctl == owner && w.chars(o).0 == 3 {
            tokens += 1;
        }
    }
    assert_eq!(tokens, 1, "its controller creates the 3/3 token");
    assert_eq!(armed.disarm(), 0);
}
