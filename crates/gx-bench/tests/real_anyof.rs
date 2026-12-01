//! "Whenever this enters or attacks" on a real card chosen by shape (never
//! by name), played in a four-seat game, every engine step under the armed
//! checking allocator (zero allocations): the lowered card holds the
//! two alternatives as two triggered abilities with one body
//! (`gx_front::lower::anyof`), and its trigger goes on the stack once when
//! the card enters and once when it attacks, never twice for one event
//! (CR 603.2, 603.2c): cast from a hand, its enters trigger resolves once;
//! put onto the battlefield and sent to attack, its attack trigger resolves
//! once. Prints counts only. Skips, saying so, when the
//! release is absent.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_compile::layout::compile;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{arg_of, class, class_of};
use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{
    CardType, Filter, ObjRef as IrRef, PlayerRef, PlayerSet, Supertype, Zone,
};
use gx_front::ir::value::Value;
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    p: RealBook,
}

impl W {
    /// A four-seat game of 40-card decks (card ids cycle), paid automatically at its first priority.
    fn new(p: RealBook) -> W {
        let mut w = W {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            p,
        };
        w.g.set_rng(&Xoshiro256::from_seed(9));
        let ids = w.p.len() as u16;
        let deck: Vec<u16> = (0..40).map(|i| 1 + (i % ids)).collect();
        let decks: [&[u16]; 4] = [&deck; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.p, &mut *w.x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *w.g, &mut *w.d, &mut log, &mut env);
        let setup = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        game::start_with(&mut cx, &setup, game::Options { autopay: true }).unwrap();
        let o = w.step();
        w.until(o, |d| d.kind == DecisionKind::Priority);
        w
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.p, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap();
        assert_eq!(armed.disarm(), 0, "the engine allocates nothing");
        o
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.p, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
            .unwrap();
        assert_eq!(armed.disarm(), 0, "the engine allocates nothing");
        o
    }
    fn until(&mut self, mut o: Outcome, stop: impl Fn(&Decision) -> bool) -> Outcome {
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else { return o };
            if stop(&d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        (0..d.count)
            .map(|i| {
                let mut src = StoreRng;
                let mut env = Env::new(&mut src, &self.p, &mut *self.x);
                let mut log = ();
                let mut cx =
                    Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
                let f = cx.frame(d.frame).unwrap();
                gx_core::legal::nth(&mut cx, f, d.kind, u32::from(i)).unwrap()
            })
            .collect()
    }
    /// Moves the first card `card` of seat `s`'s library to zone `to` by an
    /// effect, not summoning sick (no act ran: no trigger is probed).
    fn put(&mut self, s: u8, card: u16, to: u8) -> ObjRef {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.p, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        let r = cx.g.regions();
        let slot = *zone::segment(r.order, r.zones, r.index, zone::library(usize::from(s)))
            .iter()
            .find(|&&x| r.slots[x as usize].card == card)
            .expect("the card is in the library");
        let o = ObjRef {
            slot,
            incarnation: r.slots[slot as usize].incarnation,
        };
        let b = cx.batch().unwrap();
        let dest = pack_dest(to, Pos::Top);
        let r = cx
            .emit_with(&Event::zone_move(b, o.to_u32(), dest, Cause::Effect), &[])
            .unwrap();
        cx.g.slots[r.slot as usize].status &= !status::SICK;
        r
    }
    /// Answers `d` with a pass (or the end of a declaration, or the first
    /// choice), so the stack resolves and the turn moves on.
    fn pass(&mut self, d: &Decision) -> Outcome {
        let codes = self.codes(d);
        let at = [class::PASS, class::DONE]
            .iter()
            .find_map(|&k| codes.iter().position(|&c| class_of(c) == k))
            .unwrap_or(0);
        self.apply(d, at as u16)
    }
    fn stack(&self) -> u16 {
        self.g.zones[zone::stack(4) as usize].len
    }
}

fn pool() -> Option<Vec<Lowered>> {
    let Some(dir) = ogram::default_dir() else {
        println!("real_anyof: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    Some(lower::cached(&rel).expect("the faces decode"))
}

/// The caster's life change by a body that only changes life (and draws,
/// and makes opponents lose life); None for any other effect or no change.
fn life_of(effects: &[Effect]) -> Option<i32> {
    let mut sum = 0;
    for e in effects {
        sum += match e {
            Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(n)) => *n,
            Effect::LoseLife(PlayerSet::One(PlayerRef::You), Value::Fixed(n)) => -*n,
            Effect::LoseLife(PlayerSet::Opponents(PlayerRef::You), Value::Fixed(_))
            | Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(_)) => 0,
            _ => return None,
        };
    }
    (sum != 0).then_some(sum)
}

/// The pinned creature with one "this enters" and one "this attacks" trigger
/// of one body that has no target and changes its controller's life, and no
/// other ability but keywords.
fn pinned<'a>(pool: &'a [Lowered], id: &str, castable: bool) -> (&'a Lowered, i32) {
    let me = Filter::SameObject(IrRef::Source);
    let enters = TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: me.clone(),
    };
    let attacks = TriggerEvent::Attacks(me);
    let l = pool
        .iter()
        .find(|l| l.oracle_id == id)
        .unwrap_or_else(|| panic!("pinned card {id} lowers"));
    let mut trig = Vec::new();
    for a in &l.card.abilities {
        match a {
            Ability::Triggered { event, body } => trig.push((event, body)),
            Ability::Keyword(_) => {}
            _ => panic!("pinned card {id} has an unexpected ability"),
        }
    }
    let [(e0, b0), (e1, b1)] = trig.as_slice() else {
        panic!("pinned card {id} does not have two triggers");
    };
    let pair = (**e0 == enters && **e1 == attacks) || (**e0 == attacks && **e1 == enters);
    assert!(
        pair && b0 == b1
            && b0.targets.is_empty()
            && l.card.is(CardType::Creature)
            && (!castable || cheap(l))
            && compile(&l.card, &gx_compile::filter::Subtypes::default()).is_ok(),
        "pinned card {id} compiles with the enters-or-attacks shape"
    );
    (l, life_of(&b0.effects).expect("life change"))
}

/// A cost the ten basic lands (two of each type) pay: no X, no colourless.
fn cheap(l: &Lowered) -> bool {
    l.card.cost.as_ref().is_some_and(|c| {
        c.x == 0 && c.value() <= 10 && c.pips[..5].iter().all(|&p| p <= 2) && c.pips[5] == 0
    })
}

/// The five basic lands (CR 305.6), card ids 3 to 7 after the creature and
/// one spare.
fn basics(pool: &[Lowered]) -> Vec<&Lowered> {
    ["Plains", "Island", "Swamp", "Mountain", "Forest"]
        .iter()
        .map(|n| {
            pool.iter()
                .find(|l| {
                    l.card.is(CardType::Land)
                        && l.card.supertypes == [Supertype::Basic]
                        && l.card.subtypes.as_slice() == [*n]
                })
                .expect("a basic land of each type")
        })
        .collect()
}

fn world(pool: &[Lowered], card: &Lowered) -> W {
    let mut cards = vec![card, card];
    cards.extend(basics(pool));
    W::new(RealBook::of(&cards).expect("the cards compile"))
}

/// CR 603.2c, the enters event: the creature is cast (its own "enters or
/// attacks" ability waits for the enters event) and its trigger resolves
/// once, never twice.
#[test]
fn the_enters_event_triggers_once() {
    let Some(pool) = pool() else { return };
    const CARD: &str = "36415fe3-6bf3-4fec-909c-6c16584c44eb";
    let (card, gain) = pinned(&pool, CARD, true);
    let mut w = world(&pool, card);
    let seat = gx_core::control::step::active(&mut *w.g);
    let life = |w: &W| w.g.seats[usize::from(seat)].life;
    let base = life(&w);
    for id in 3..=7u16 {
        for _ in 0..2 {
            w.put(seat, id, zone::battlefield(4));
        }
    }
    w.put(seat, 1, zone::hand(usize::from(seat)));
    let (mut o, mut most, mut cast) = (w.step(), 0, false);
    for _ in 0..600 {
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        most = most.max(w.stack());
        let codes = w.codes(&d);
        let on_field = w.g.zones[zone::battlefield(4) as usize].len;
        let at = (d.kind == DecisionKind::Priority && !cast)
            .then(|| {
                codes.iter().position(|&c| {
                    class_of(c) == class::CAST
                        && w.g.slots[usize::from(gx_core::control::cast::split(arg_of(c)).0)].card
                            == 1
                })
            })
            .flatten();
        if let Some(i) = at {
            cast = true;
            o = w.apply(&d, i as u16);
            continue;
        }
        if cast && d.kind == DecisionKind::Priority && w.stack() == 0 && on_field > 10 {
            break;
        }
        o = w.pass(&d);
    }
    assert!(cast, "the creature is castable");
    assert_eq!(life(&w) - base, gain, "603.2c: the enters event, once");
    assert!(most <= 2, "the spell, then one trigger, on the stack");
    println!("real_anyof: enters: {gain} once");
}

/// CR 603.2c, the attack event: the creature attacks and its trigger
/// resolves once.
#[test]
fn the_attack_event_triggers_once() {
    let Some(pool) = pool() else { return };
    const CARD: &str = "36415fe3-6bf3-4fec-909c-6c16584c44eb";
    let (card, gain) = pinned(&pool, CARD, false);
    let mut w = world(&pool, card);
    let seat = gx_core::control::step::active(&mut *w.g);
    let life = |w: &W| w.g.seats[usize::from(seat)].life;
    let base = life(&w);
    let r = w.put(seat, 1, zone::battlefield(4));
    let (mut o, mut most) = (w.step(), 0);
    let mut next = None;
    for _ in 0..400 {
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        if d.kind == DecisionKind::DeclareAttackers {
            next = Some(d);
            break;
        }
        o = w.pass(&d);
    }
    let d = next.expect("attackers are declared");
    let codes = w.codes(&d);
    let at = codes
        .iter()
        .position(|&c| class_of(c) == class::ATTACK && (c & 0xFF_FFFF) >> 12 == u32::from(r.slot))
        .expect("the attack is offered");
    let Outcome::Decision(d) = w.apply(&d, at as u16) else {
        panic!("after attack")
    };
    let done = w.codes(&d).len() - 1;
    o = w.apply(&d, done as u16);
    for _ in 0..400 {
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        most = most.max(w.stack());
        if d.kind == DecisionKind::DeclareAttackers {
            break;
        }
        o = w.pass(&d);
    }
    assert_eq!(life(&w) - base, gain, "603.2c: the attack event, once");
    assert!(most <= 1, "one trigger on the stack at a time");
    println!("real_anyof: attacks: {gain} once");
}
