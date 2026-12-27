//! "Whenever this deals combat damage to a player, draw a card" on a real card chosen
//! by shape (never by name), played in a four-seat game, every engine step under the
//! armed checking allocator (zero allocations): the lowered card holds one damage
//! trigger (`gx_front::lower::dmgtrig`, `gx_compile::dmgtrig`); sent to attack an
//! opponent with no blockers it triggers once for the damage it deals (CR 603.2,
//! 510.2), and the draw resolves once. Also the compiled row's bits for each shape
//! of damage event. Prints counts only. Skips, saying so, when the release is absent.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_compile::layout::compile;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::dmgtrig::{DamageKind, Recipients, Subject};
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{CardType, Filter, ObjRef as IrRef, PlayerRef, PlayerSet, Supertype};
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
        println!("real_dmgtrig: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    Some(lower::cached(&rel).expect("the faces decode"))
}

/// "Whenever this deals combat damage to a player": the event of the common shape.
fn is_raider(e: &TriggerEvent) -> bool {
    matches!(e, TriggerEvent::Damage(d)
        if d.kind == DamageKind::Combat
            && d.sources == Filter::SameObject(IrRef::Source)
            && d.recipients == Recipients::Players(PlayerSet::All)
            && d.subject == Subject::Source)
}

/// The pinned creature with one such trigger whose body is only "draw n cards"
/// with no target, and no other ability but keywords, that compiles.
fn pinned<'a>(pool: &'a [Lowered], id: &str) -> (&'a Lowered, i32) {
    let l = pool
        .iter()
        .find(|l| l.oracle_id == id)
        .unwrap_or_else(|| panic!("pinned card {id} lowers"));
    let mut trig = Vec::new();
    for a in &l.card.abilities {
        match a {
            Ability::Triggered { event, body } => trig.push((event, body)),
            Ability::Keyword(_) => {}
            _ => panic!("pinned card {id} has unexpected ability"),
        }
    }
    let [(e, b)] = trig.as_slice() else {
        panic!("pinned card {id} does not have one trigger");
    };
    let [Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(n))] = b.effects.as_slice()
    else {
        panic!("pinned card {id} draw effect");
    };
    assert!(
        is_raider(e)
            && b.targets.is_empty()
            && l.card.is(CardType::Creature)
            && compile(&l.card, &gx_compile::filter::Subtypes::default()).is_ok(),
        "pinned card {id} compiles with the combat-damage-draw shape"
    );
    (l, *n)
}

/// The five basic lands (CR 305.6).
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

fn hand(w: &W, s: u8) -> u16 {
    w.g.zones[zone::hand(usize::from(s)) as usize].len
}

/// CR 603.2, 510.2: the creature attacks an opponent who cannot block; the damage it
/// deals triggers it once and the draw resolves once, never twice.
#[test]
fn combat_damage_to_a_player_draws_once() {
    let Some(pool) = pool() else { return };
    const CARD: &str = "51f4eb1f-abf2-425a-b78e-cafac177da89";
    let (card, n) = pinned(&pool, CARD);
    let mut cards = vec![card];
    cards.extend(basics(&pool));
    let mut w = W::new(RealBook::of(&cards).expect("the cards compile"));
    let seat = gx_core::control::step::active(&mut *w.g);
    let r = w.put(seat, 1, zone::battlefield(4));
    let (mut o, mut next) = (w.step(), None);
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
    let at = w
        .codes(&d)
        .iter()
        .position(|&c| class_of(c) == class::ATTACK && (c & 0xFF_FFFF) >> 12 == u32::from(r.slot))
        .expect("the attack is offered");
    let base_hand = hand(&w, seat);
    let life: Vec<i32> = (0..4).map(|s| w.g.seats[s].life).collect();
    let Outcome::Decision(d) = w.apply(&d, at as u16) else {
        panic!("after attack")
    };
    let done = w.codes(&d).len() - 1;
    o = w.apply(&d, done as u16);
    let (mut most, mut hit) = (0, false);
    for _ in 0..400 {
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        most = most.max(w.stack());
        hit |= (0..4).any(|s| w.g.seats[s].life < life[s]);
        if hit && d.kind == DecisionKind::Priority && w.stack() == 0 {
            break;
        }
        o = w.pass(&d);
    }
    assert!(hit, "the attacker dealt combat damage to a player");
    assert_eq!(
        i32::from(hand(&w, seat)) - i32::from(base_hand),
        n,
        "603.2: one trigger, one draw"
    );
    assert!(most <= 1, "one trigger on the stack at a time");
    println!("real_dmgtrig: draws {n}, once");
}

/// The compiled row's bits (`gx_compile::dmgtrig::bits`) for each shape of the event.
#[test]
fn the_row_bits_for_each_shape() {
    use gx_compile::dmgtrig::{bits, recipient_beside, row, this_bits};
    use gx_front::ir::dmgtrig::{DamageEvent, Per};
    use gx_prog::spell::{On, seat, this};
    let me = Filter::SameObject(IrRef::Source);
    let ev = |sources: Filter, recipients, kind| DamageEvent {
        sources,
        recipients,
        kind,
        subject: Subject::Source,
        per: Per::SourceRecipient,
    };
    let e = ev(
        me.clone(),
        Recipients::Players(PlayerSet::All),
        DamageKind::Combat,
    );
    let (on, s, f) = row(&e).unwrap();
    assert_eq!(
        (on, s),
        (On::Damage, bits::PLAYER | bits::COMBAT | seat::ANY)
    );
    assert_eq!(*f, me);
    let opp = Recipients::Players(PlayerSet::Opponents(PlayerRef::You));
    let (_, s, _) = row(&ev(Filter::Any, opp, DamageKind::Any)).unwrap();
    assert_eq!(s, bits::PLAYER | seat::OPPONENT);
    // "this is dealt damage": the row's tests are about the recipient.
    let e = ev(
        Filter::Any,
        Recipients::Objects(me.clone()),
        DamageKind::Any,
    );
    let (_, s, f) = row(&e).unwrap();
    assert_eq!(s, bits::OBJECT | bits::ON_RECIPIENT);
    assert_eq!(*f, me);
    // "this deals combat damage to a creature": the source is the row's, the filter the recipient's.
    let cr = Filter::Type(CardType::Creature);
    let e = ev(
        me.clone(),
        Recipients::Objects(cr.clone()),
        DamageKind::Combat,
    );
    let (_, s, f) = row(&e).unwrap();
    assert_eq!(
        s,
        bits::OBJECT | bits::ON_RECIPIENT | bits::SRC_SELF | bits::COMBAT
    );
    assert_eq!(*f, cr);
    let (_, s, _) = row(&ev(cr.clone(), Recipients::Either, DamageKind::Any)).unwrap();
    assert_eq!(s, bits::EITHER);
    assert_eq!(this::SOURCE, 1);
    // Tests on both ends: the row is about the source, the recipient's test is its condition's;
    // grouped damage refuses by name.
    let both = ev(cr.clone(), Recipients::Objects(cr.clone()), DamageKind::Any);
    let (_, s, f) = row(&both).unwrap();
    assert_eq!((s, f), (bits::OBJECT, &cr));
    assert_eq!(recipient_beside(&both), Some(&cr));
    let mut many = both;
    many.per = Per::Recipient;
    assert_eq!(
        row(&many).err(),
        Some("engine:damage object tests".to_owned())
    );
    // Damage grouped by recipient: the same `seat` byte, and the row's `this` bit
    // (CR 603.2, 510.2).
    let mut g = ev(me, Recipients::Either, DamageKind::Any);
    assert_eq!(this_bits(&g), 0);
    g.per = Per::Recipient;
    assert_eq!(row(&g).map(|(_, s, _)| s), Ok(bits::EITHER));
    assert_eq!(this_bits(&g), this::PER_RECIPIENT);
}
