//! Umbra armor replacement in `gx-core::replace` (CR 702.89a, 702.89b, 614.1a,
//! 616.1, 702.12b): removes all damage from the enchanted permanent and
//! destroys the Aura instead (without tapping or removing from combat),
//! handles simultaneous destruction of both permanent and Aura, handles an
//! indestructible Aura, and poses a CR 616.1 choice against a regeneration shield.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, types};
use gx_compile::replace as c;
use gx_core::act::{self, Acted};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Env, Outcome, StoreRng, replace as rframe, step};
use gx_ir::ability::{Ability, Repl};
use gx_ir::card::Card;
use gx_ir::filter::CardType;
use gx_state::event::emit::{NO_REGEN, SHIELD_WORDS, combat_role, shield_flag};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, d07_replacement::Shield, n4};
use gx_state::zone::{self, Cause, Pos, ZoneClass, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::chars::kw;
use gx_view::derive::PullCx;
use gx_view::repl_index::{ReplDef, filter, qual, routine};

type St = n4::Store;
type Dv = n4::Derived;

const _: () = assert!(c::routine::UMBRA_ARMOR == routine::UMBRA_ARMOR);
const _: () = assert!(c::qual::DESTROYED == qual::DESTROYED);
const _: () = assert!(c::filter::HOST == filter::HOST);
const _: () = assert!(c::DIE == 1 << ZoneClass::Die as u16);
const _: () = assert!(c::ENTER == 1 << ZoneClass::Enter as u16);

const BEAR: u16 = 1;
const UMBRA: u16 = 2;
const INDESTRUCTIBLE_UMBRA: u16 = 3;
const DECK: [u16; 8] = [1, 1, 1, 1, 1, 1, 1, 1];

fn umbra_def() -> ReplDef {
    let card = Card {
        types: vec![CardType::Enchantment],
        subtypes: vec!["Aura".to_owned()],
        abilities: vec![Ability::Replacement(Repl::UmbraArmor)],
        ..Card::default()
    };
    let row = layout::compile(&card, &Subtypes::default()).expect("umbra card compiles");
    let [d] = row.repl.as_slice() else {
        panic!("one replacement definition");
    };
    ReplDef {
        kind: K::ZoneMove,
        zq: d.zq,
        qualifier: d.qualifier,
        class: d.class,
        flags: d.flags,
        routine: d.routine,
        affected: d.affected,
        source: d.source,
    }
}

struct Cards {
    umbra: [ReplDef; 1],
}

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            BEAR => Face {
                types: types::CREATURE,
                power: 3,
                toughness: 3,
                name: 1,
                ..Face::default()
            },
            UMBRA => Face {
                types: types::ENCHANTMENT,
                name: 2,
                ..Face::default()
            },
            INDESTRUCTIBLE_UMBRA => Face {
                types: types::ENCHANTMENT,
                keywords: kw::INDESTRUCTIBLE,
                name: 3,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _routine: u16, _part: u8) -> Option<Part> {
        None
    }
    fn has_repl_defs(&self) -> bool {
        true
    }
    fn repl_defs(&self, card: u16, _face: u8) -> &[ReplDef] {
        match card {
            UMBRA | INDESTRUCTIBLE_UMBRA => &self.umbra,
            _ => &[],
        }
    }
}

struct Log;
impl FullLog for Log {
    fn append(&mut self, _ev: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct W {
    prog: Cards,
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    next: u16,
}

impl W {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(7));
        let mut w = Self {
            prog: Cards {
                umbra: [umbra_def()],
            },
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            next: 100,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.prog, &mut *w.x);
        let mut log = Log;
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .expect("game starts");
        w
    }

    fn put_bf(&mut self, seat: u8, card: u16) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let mut log = Log;
        let bf = zone::battlefield(4);
        let ev = Event::new(K::ZoneMove, 0)
            .with_a(
                ObjRef {
                    slot,
                    incarnation: 0,
                }
                .to_u32(),
            )
            .with_b((u32::from(seat) << 24) | u32::from(card))
            .with_c(pack_dest(bf, Pos::Top))
            .with_cause(Cause::Create as u8);
        let res = emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut log, &ev, &[])
            .expect("put_bf emits");
        self.g.slots[usize::from(res.slot)].set_controller(seat);
        res
    }

    fn attach(&mut self, aura: ObjRef, host: ObjRef) {
        let mut log = Log;
        let ev = Event::new(K::Attach, 0)
            .with_a(aura.to_u32())
            .with_b(host.to_u32());
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut log, &ev, &[]).expect("attach emits");
    }

    fn mark_damage(&mut self, obj: ObjRef, n: u32) {
        let mut log = Log;
        let ev = Event::new(K::MarkDamage, 0).with_a(obj.to_u32()).with_c(n);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut log, &ev, &[])
            .expect("mark_damage emits");
    }

    fn act(&mut self, evs: &[Event]) -> Acted {
        let mut log = Log;
        let mut pcx = PullCx::new(&self.prog, &mut *self.x);
        act::act::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut log, &mut pcx, evs, &[], &[])
            .expect("act succeeds")
    }

    fn destroy_ev(obj: ObjRef, owner: usize, flags: u8) -> Event {
        Event::zone_move(
            0,
            obj.to_u32(),
            pack_dest(zone::graveyard(owner), Pos::Top),
            Cause::Destroy,
        )
        .with_flags(flags)
    }
}

/// CR 702.89a: umbra armor removes all damage and destroys the Aura instead;
/// it does not tap the permanent, does not remove an attacker from combat, and
/// still applies to a "can't be regenerated" destruction.
#[test]
fn umbra_armor_clears_damage_keeps_untapped_and_in_combat_and_ignores_no_regen() {
    let mut w = W::new();
    let bear = w.put_bf(0, BEAR);
    let aura = w.put_bf(1, UMBRA);
    w.attach(aura, bear);
    w.mark_damage(bear, 2);
    // Register bear as an attacking combatant (CR 508.1): regeneration would
    // remove it from combat, umbra armor must not.
    {
        let r = w.g.regions();
        r.combat[0] = 1;
        r.combatants[0].obj = bear.to_u32();
        r.combatants[0].flags = combat_role::ATTACKER;
    }

    let acted = w.act(&[W::destroy_ev(bear, 0, NO_REGEN)]);
    assert!(matches!(acted, Acted::Done { .. }));

    let r = w.g.regions();
    let bs = r.slots[bear.slot as usize];
    assert_eq!(bs.zone, zone::battlefield(4));
    assert_eq!(bs.damage, 0);
    assert_eq!(bs.status & status::TAPPED, 0);
    assert_eq!(r.combatants[0].obj, bear.to_u32());
    // Aura went to its own owner's (seat 1) graveyard.
    let as_ = r.slots[aura.slot as usize];
    assert_eq!(as_.zone, zone::graveyard(1));
    assert_ne!(as_.incarnation, aura.incarnation);
}

/// CR 702.89a + CR 702.12b: an indestructible Aura with umbra armor still
/// saves the enchanted permanent and clears its damage, while staying on the
/// battlefield because it cannot be destroyed.
#[test]
fn indestructible_umbra_aura_saves_host_and_survives() {
    let mut w = W::new();
    let bear = w.put_bf(0, BEAR);
    let aura = w.put_bf(0, INDESTRUCTIBLE_UMBRA);
    w.attach(aura, bear);
    w.mark_damage(bear, 2);

    let acted = w.act(&[W::destroy_ev(bear, 0, 0)]);
    assert!(matches!(acted, Acted::Done { .. }));

    let r = w.g.regions();
    assert_eq!(r.slots[bear.slot as usize].zone, zone::battlefield(4));
    assert_eq!(r.slots[bear.slot as usize].damage, 0);
    assert_eq!(r.slots[aura.slot as usize].zone, zone::battlefield(4));
    assert_eq!(r.slots[aura.slot as usize].incarnation, aura.incarnation);
}

/// CR 702.89b: simultaneous destruction of both the enchanted permanent and
/// the umbra Aura saves the permanent and destroys the Aura once, in either
/// batch order, without a stale-object error.
#[test]
fn simultaneous_destroy_of_host_and_aura_in_both_orders() {
    for host_first in [true, false] {
        let mut w = W::new();
        let bear = w.put_bf(0, BEAR);
        let aura = w.put_bf(0, UMBRA);
        w.attach(aura, bear);
        w.mark_damage(bear, 2);

        let d_bear = W::destroy_ev(bear, 0, 0);
        let d_aura = W::destroy_ev(aura, 0, 0);
        let batch = if host_first {
            [d_bear, d_aura]
        } else {
            [d_aura, d_bear]
        };
        let acted = w.act(&batch);
        assert!(
            matches!(acted, Acted::Done { .. }),
            "host_first={host_first}"
        );

        let r = w.g.regions();
        assert_eq!(r.slots[bear.slot as usize].zone, zone::battlefield(4));
        assert_eq!(r.slots[bear.slot as usize].damage, 0);
        assert_eq!(r.slots[aura.slot as usize].zone, zone::graveyard(0));
    }
}

/// CR 616.1: the host's controller picks umbra armor or a regeneration shield.
#[test]
fn umbra_armor_against_regeneration_shield_both_choices() {
    let (mut w, mut lg, mut rng) = (W::new(), Log, StoreRng);
    let (bear, aura) = (w.put_bf(0, BEAR), w.put_bf(1, UMBRA));
    w.attach(aura, bear);
    w.mark_damage(bear, 2);
    let atk = Event::new(K::DeclareAttacker, 0).with_a(bear.to_u32());
    emit::<Full, dyn FullLog, St>(&mut w.g, &mut w.d, &mut lg, &atk.with_b(1), &[]).unwrap();
    let mut sh = Shield::ZERO;
    (sh.recipient, sh.remaining) = (bear.to_u32(), 1);
    sh.flags = shield_flag::REGENERATION | shield_flag::ONCE;
    let mut words = [0u16; SHIELD_WORDS];
    let add = gx_core::replace::add_event(&*w.g, &sh, &mut words, 0, 0).unwrap();
    let mut pcx = PullCx::new(&w.prog, &mut *w.x);
    act::act::<Full, dyn FullLog, St>(&mut w.g, &mut w.d, &mut lg, &mut pcx, &[add], &[], &words).unwrap();
    w.act(&[W::destroy_ev(bear, 0, 0)]);
    let mut env = Env::new(&mut rng, &w.prog, &mut *w.x);
    let o = step::<Full, dyn FullLog, St, StoreRng>(&mut w.g, &mut w.d, &mut lg, &mut env).unwrap();
    assert!(matches!(o, Outcome::Decision(d) if (d.seat, d.answerer) == (0, 0)));
    let mut got = vec![];
    for e in 0..64 {
        let (mut g, mut d) = (Box::new(*w.g), Box::new(*w.d));
        let a = rframe::answer::<Full, dyn FullLog, St, StoreRng>(&mut g, &mut d, &mut lg, &mut env, e);
        let Ok(Acted::Done { .. }) = a else { continue };
        let free = g.shields_free[usize::from(add.c() as u16 / 32)] & 1 << (add.c() % 32) != 0;
        let (b, au) = (g.slots[bear.slot as usize], g.slots[aura.slot as usize]);
        let t = |m| b.status & m != 0;
        let (gone, tp, at) = (
            au.zone == zone::graveyard(1),
            t(status::TAPPED),
            t(status::ATTACKING),
        );
        got.push([gone, tp, at, free, b.damage == 0]);
    }
    got.sort();
    assert_eq!(
        got,
        [
            [false, true, false, true, true],
            [true, false, true, false, true]
        ]
    );
}
