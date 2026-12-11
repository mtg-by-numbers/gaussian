//! Compiled triggers that read both `ObjSet::EventGroup` and
//! `PlayerRef::EventSubject` (`ctx.event_a`) in one body (CR 303.4, 503.1a,
//! 603.2, 603.10a, 608.2h):
//! - Attached-creature dies trigger: reads the dying creature's LKI toughness
//!   from its one-member event group AND its last-known controller from
//!   `ctx.event_a` (even when controlled by another seat and after SBA 704.5m
//!   or simultaneous sweep).
//! - Aura upkeep trigger (`seat::HOST_CONTROLLER`): reads the enchanted
//!   creature's controller from `ctx.event_a` (payment and damage) AND the
//!   enchanted creature from its event group (tap).
//!
//! Synthetic oracle-grammar ASTs only: no card names. Every run is armed: zero
//! allocations.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row, types};
use gx_core::act::act;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_front::json;
use gx_front::lower::ability as front_ability;
use gx_ir::card::Card;
use gx_ir::filter::CardType;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Pips, Spell, Timing, Trigger};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Filter as PartFilter, Op as PartOp, Part, Program, Static, layer};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const CARD_BEAR: u16 = 1;
const CARD_DIES_AURA: u16 = 2;
const CARD_UPKEEP_AURA: u16 = 3;
const CARD_CTRL_AURA: u16 = 4;

const RT_DIES: u16 = 40;
const RT_UPKEEP: u16 = 41;
const RT_CTRL: u16 = 42;
const CTRL_STATICS: [Static; 1] = [Static {
    routine: RT_CTRL,
    parts: 1,
    zones: gx_view::ce::part::zone_bit::BATTLEFIELD,
}];
const DECK: [u16; 20] = [CARD_BEAR; 20];

/// "When enchanted creature dies, this Aura deals damage equal to that
/// creature's toughness to that creature's controller."
const DIES_TRIGGER_JSON: &str = r#"{
  "kind": "Triggered",
  "args": {
    "announcement": {"modes": null, "targets": []},
    "event": {"ZoneChange": {"from": "Battlefield", "to": "Graveyard",
      "objects": {"kind": "SameObject", "args": {"kind": "AttachedTo", "args": {"kind": "Source"}}}}},
    "intervening_if": null, "limits": {"per_turn": null, "total": null},
    "body": {"instructions": [{"kind": "Effect", "args": {"result": 4294967295, "operation": {
      "kind": "DealDamage", "args": {
        "additional": [], "preventable": true, "rider": null, "source": {"kind": "Source"},
        "amount": {"kind": "ObjectProperty", "args": {
          "information": "CurrentOrLastKnown", "object": {"kind": "EventSubject"}, "property": "Toughness"}},
        "recipients": {"kind": "Players", "args": {"kind": "One", "args": {
          "kind": "ControllerOf", "args": {"kind": "EventSubject"}}}}
      }}}}]}
  }
}"#;

/// "At the beginning of the upkeep of enchanted creature's controller, that
/// player may pay {3}. If they don't, this Aura deals 2 damage to that player
/// and you tap that creature."
const UPKEEP_TRIGGER_JSON: &str = r#"{
  "kind": "Triggered",
  "args": {
    "announcement": {"modes": null, "targets": []},
    "event": {"Turn": {"point": "UpkeepBegins", "players": {"kind": "One", "args": {
      "kind": "ControllerOf", "args": {"kind": "AttachedTo", "args": {"kind": "Source"}}}}}},
    "intervening_if": null, "limits": {"per_turn": null, "total": null},
    "body": {"instructions": [
      {"kind": "Effect", "args": {"result": 0, "operation": {"kind": "PayCost", "args": {
        "cost": {"parts": [{"Mana": [{"Generic": 3}]}]}, "optional": true,
        "player": {"kind": "EventSubject"}}}}},
      {"kind": "If", "args": {
        "condition": {"kind": "Not", "args": {"kind": "PaymentChosen", "args": 0}},
        "otherwise": {"instructions": []},
        "then": {"instructions": [
          {"kind": "Effect", "args": {"result": 4294967295, "operation": {"kind": "DealDamage", "args": {
            "additional": [], "amount": {"kind": "Constant", "args": 2}, "preventable": true,
            "recipients": {"kind": "Players", "args": {"kind": "One", "args": {"kind": "EventSubject"}}},
            "rider": null, "source": {"kind": "Source"}}}}},
          {"kind": "Effect", "args": {"result": 4294967294, "operation": {"kind": "SetTapped", "args": {
            "objects": {"kind": "One", "args": {"kind": "EventSubject"}}, "tapped": true}}}}
        ]}}}
    ]}
  }
}"#;

fn generic(n: u8) -> Pips {
    let mut p = [0u8; 8];
    p[GENERIC] = n;
    p
}

fn compile_aura(ab_json: &str) -> Row {
    let val = json::parse(ab_json.as_bytes()).expect("valid json");
    let ab = front_ability::ability(&val).expect("ability lowers");
    let card = Card {
        types: vec![CardType::Enchantment],
        subtypes: vec!["Aura".to_owned()],
        abilities: vec![ab],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).expect("aura compiles")
}

struct Book {
    dies: Row,
    upkeep: Row,
    ret: [Op; 2],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).expect("ret");
        Self {
            dies: compile_aura(DIES_TRIGGER_JSON),
            upkeep: compile_aura(UPKEEP_TRIGGER_JSON),
            ret,
        }
    }

    fn compiled_trigger<'a>(c: &'a Row, routine: u16) -> Trigger<'a> {
        let t = &c.triggers[0];
        Trigger {
            on: t.on,
            seat: t.seat,
            this: t.this,
            filter: t.filter,
            effect: Spell {
                cost: [0; 8],
                additional: [0; 8],
                targets: &t.targets,
                ops: &t.ops,
                consts: &t.words,
                regs: t.regs,
                timing: Timing::Instant,
                routine,
                modes: t.modes,
                x: 0,
                divide: 0,
                gift: false,
            },
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            CARD_BEAR => Face {
                types: types::CREATURE,
                power: 2,
                toughness: 2,
                ..Face::default()
            },
            CARD_DIES_AURA | CARD_UPKEEP_AURA | CARD_CTRL_AURA => Face {
                types: types::ENCHANTMENT,
                attach: gx_view::ce::part::attach::AURA,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn part(&self, part: u16, _: u8) -> Option<Part> {
        (part == RT_CTRL).then_some(Part {
            ext: 0,
            layer: layer::L2,
            op: PartOp::Control,
            arg: Part::EFFECT_CONTROLLER,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: PartFilter {
                attached: true,
                ..PartFilter::default()
            },
        })
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == CARD_CTRL_AURA {
            &CTRL_STATICS
        } else {
            &[]
        }
    }

    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }

    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        (i == 0).then_some(())?;
        match card {
            CARD_DIES_AURA => Some(Self::compiled_trigger(&self.dies, RT_DIES)),
            CARD_UPKEEP_AURA => Some(Self::compiled_trigger(&self.upkeep, RT_UPKEEP)),
            _ => None,
        }
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        match routine {
            RT_DIES => Some(Self::compiled_trigger(&self.dies, RT_DIES)),
            RT_UPKEEP => Some(Self::compiled_trigger(&self.upkeep, RT_UPKEEP)),
            _ => None,
        }
    }

    fn cost_ability(&self, key: u16) -> Option<Ability<'_>> {
        (key == RT_UPKEEP).then_some(Ability {
            any_player: false,
            cost: generic(3),
            tap: false,
            mana: false,
            effect: Spell {
                ops: &self.ret,
                timing: Timing::Instant,
                regs: 1,
                routine: key,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(seed: u64) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(seed));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: false }).expect("start");
        });
        let _ = w.priority();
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
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).expect("step")
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
            .expect("apply")
    }

    fn priority(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("unexpected outcome: {o:?}");
            };
            if d.kind == DecisionKind::Priority {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no priority");
    }

    fn spawn_bf(&mut self, seat: u8, card: u16) -> ObjRef {
        let slot = self
            .g
            .free
            .iter()
            .enumerate()
            .find_map(|(w, &x)| (x != 0).then(|| 32 * w + x.trailing_zeros() as usize))
            .expect("free slot");
        let dest = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
        let ev = Event::zone_move(0, slot as u32, dest, Cause::Create)
            .with_b(u32::from(card) | (u32::from(seat) << 24));
        let o = emit::<J, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("spawn");
        self.g.slots[o.slot as usize].set_controller(seat);
        o
    }

    fn attach(&mut self, aura: ObjRef, host: ObjRef) {
        let ev = Event::new(K::Attach, 0)
            .with_a(aura.to_u32())
            .with_b(host.to_u32());
        emit::<J, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("attach");
    }

    fn add_plus_one(&mut self, obj: ObjRef, n: u8) {
        let ev = Event::new(K::AddCounters, 0)
            .with_a(obj.to_u32())
            .with_c(1 | (u32::from(n) << 8));
        emit::<J, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("counter");
    }

    fn add_generic_mana(&mut self, seat: u8, n: u8) {
        let ev = Event::new(K::AddMana, 0)
            .with_seat(seat)
            .with_c(mana::word(mana::key(0, 5, mana::GENERIC), n));
        emit::<J, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("mana");
    }

    fn destroy(&mut self, objs: &[ObjRef]) {
        let mut evs = [Event::ZERO; 4];
        for (dst, &o) in evs.iter_mut().zip(objs) {
            let own = self.g.slots[usize::from(o.slot)].owner() as usize;
            let dest = pack_dest(zone::graveyard(own), Pos::Bottom);
            *dst = Event::zone_move(0, o.to_u32(), dest, Cause::Destroy);
        }
        let n = objs.len();
        self.with(|cx| {
            let _ = act::<J, (), St>(cx.g, cx.d, cx.log, &mut cx.env.derive, &evs[..n], &[], &[])
                .expect("destroy");
        });
    }

    fn stack_empty(&mut self) -> bool {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty()
    }

    fn pending_empty(&self) -> bool {
        (0..self.g.pending.len()).all(|i| zone::bit(&self.g.pending_free, i))
    }

    fn drive_with_choice(&mut self, choose_opt: Option<u16>) -> (bool, u8) {
        let (mut saw_choice, mut choice_seat) = (false, u8::MAX);
        let mut o = self.step();
        for _ in 0..256 {
            let Outcome::Decision(dec) = o else { break };
            match dec.kind {
                DecisionKind::Priority => {
                    if self.pending_empty() && self.stack_empty() {
                        break;
                    }
                    o = self.apply(&dec, 0);
                }
                DecisionKind::Choose => {
                    (saw_choice, choice_seat) = (true, dec.seat);
                    o = self.apply(&dec, choose_opt.expect("unexpected choice"));
                }
                other => panic!("unexpected decision: {other:?}"),
            }
        }
        (saw_choice, choice_seat)
    }

    fn advance_to_upkeep_trigger(&mut self, target_seat: u8) -> Decision {
        let mut o = self.step();
        for _ in 0..512 {
            let Outcome::Decision(dec) = o else {
                panic!("unexpected outcome: {o:?}");
            };
            if dec.kind == DecisionKind::Priority
                && self.g.turn_plan.active == target_seat
                && !self.stack_empty()
            {
                return dec;
            }
            o = self.apply(&dec, 0);
        }
        panic!("did not reach upkeep trigger for seat {target_seat}");
    }
}

/// CR 303.4, 603.10a, 608.2h: Aura's dies trigger reads the dying creature's
/// LKI toughness (2 base + 1 counter = 3) from its event group and deals that
/// damage to the dying creature's last-known controller (seat 1 via control
/// Aura, not owner seat 0), even after the Aura leaves via SBA 704.5m.
#[test]
fn attached_dies_deals_lki_toughness_to_last_controller() {
    let mut w = World::new(1);
    let bear = w.spawn_bf(0, CARD_BEAR);
    w.add_plus_one(bear, 1);
    let ctrl = w.spawn_bf(1, CARD_CTRL_AURA);
    w.attach(ctrl, bear);
    let bond = w.spawn_bf(0, CARD_DIES_AURA);
    w.attach(bond, bear);

    let armed = gx_alloc::check::arm();
    w.destroy(&[bear]);
    w.drive_with_choice(None);
    assert_eq!(armed.disarm(), 0);
    assert_eq!((w.g.seats[0].life, w.g.seats[1].life), (20, 17));
}

/// CR 603.10a, 608.2h: when both the enchanted creature and the Aura are
/// destroyed in one simultaneous batch, the Aura's dies trigger still deals
/// LKI-toughness damage to the creature's last-known controller.
#[test]
fn attached_dies_simultaneous_sweep_uses_lki_toughness_and_controller() {
    let mut w = World::new(2);
    let bear = w.spawn_bf(0, CARD_BEAR);
    w.add_plus_one(bear, 1);
    let ctrl = w.spawn_bf(1, CARD_CTRL_AURA);
    w.attach(ctrl, bear);
    let bond = w.spawn_bf(0, CARD_DIES_AURA);
    w.attach(bond, bear);

    let armed = gx_alloc::check::arm();
    w.destroy(&[bear, bond]);
    w.drive_with_choice(None);
    assert_eq!(armed.disarm(), 0);
    assert_eq!((w.g.seats[0].life, w.g.seats[1].life), (20, 17));
}

/// CR 303.4, 503.1a, 603.2: Aura upkeep trigger asks enchanted creature's
/// controller (seat 1) to pay {3}; declining deals 2 damage to seat 1 (not the
/// enchanted creature) and taps the creature, leaving both on the battlefield.
#[test]
fn aura_upkeep_decline_damages_controller_and_taps_enchanted_creature() {
    let mut w = World::new(3);
    let bear = w.spawn_bf(1, CARD_BEAR);
    let yoke = w.spawn_bf(0, CARD_UPKEEP_AURA);
    w.attach(yoke, bear);

    let _ = w.advance_to_upkeep_trigger(1);
    w.add_generic_mana(1, 3);

    let armed = gx_alloc::check::arm();
    let (saw_choice, choice_seat) = w.drive_with_choice(Some(0));
    assert_eq!(armed.disarm(), 0);

    assert!(saw_choice && choice_seat == 1);
    assert_eq!((w.g.seats[0].life, w.g.seats[1].life), (20, 18));
    let bf = zone::battlefield(n4::N);
    let bs = w.g.slots[usize::from(bear.slot)];
    assert_eq!((bs.zone, bs.damage, bs.status & status::TAPPED != 0), (bf, 0, true));
    assert_eq!(w.g.slots[usize::from(yoke.slot)].zone, bf);
}

/// CR 303.4, 503.1a, 603.2: paying {3} on the Aura's upkeep trigger prevents
/// both the 2 damage to seat 1 and tapping the enchanted creature.
#[test]
fn aura_upkeep_pay_prevents_damage_and_tap() {
    let mut w = World::new(4);
    let bear = w.spawn_bf(1, CARD_BEAR);
    let yoke = w.spawn_bf(0, CARD_UPKEEP_AURA);
    w.attach(yoke, bear);

    let _ = w.advance_to_upkeep_trigger(1);
    w.add_generic_mana(1, 3);

    let armed = gx_alloc::check::arm();
    let (saw_choice, choice_seat) = w.drive_with_choice(Some(1));
    assert_eq!(armed.disarm(), 0);

    assert!(saw_choice && choice_seat == 1);
    assert_eq!((w.g.seats[0].life, w.g.seats[1].life), (20, 20));
    let bf = zone::battlefield(n4::N);
    let bs = w.g.slots[usize::from(bear.slot)];
    assert_eq!((bs.zone, bs.status & status::TAPPED), (bf, 0));
    assert_eq!(w.g.slots[usize::from(yoke.slot)].zone, bf);
}
