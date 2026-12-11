//! Regression tests for `Effect::TapAnyNumber` with `Filter::Controller(Relation::You)`
//! (CR 109.5, 110.2, 608.2d, 609.3, 701.26a):
//! - When only an opponent controls an untapped creature, attacking skips
//!   `DecisionKind::Choose` and proceeds directly to `DecisionKind::DeclareBlockers`.
//! - When both seats control untapped creatures, `DecisionKind::Choose` offers
//!   only the attacking player's untapped creature (plus `DONE`), never the
//!   opponent's creature.
//!
//! Stand-in IR cards only; no card names. Every engine call runs armed.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, TriggerRow, types::CREATURE};
use gx_core::control::combat;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, arg_of, class, class_of, operand};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::value::Value;
use gx_prog::spell::{Spell, Trigger};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, next_batch};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as StoreObj, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program};
use gx_view::chars::kw;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const BEAR: u16 = 1;
const ATTACKER: u16 = 2;
const RT_ATTACK: u16 = 0x3100;
const DECK: [u16; 20] = [BEAR; 20];

fn compile_attack_tap_any() -> TriggerRow {
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
            Filter::Not(Box::new(Filter::Tapped)),
        ]),
    };
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((2, 1)),
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)),
            body: Body {
                targets: Vec::new(),
                effects: vec![
                    Effect::TapAnyNumber { set, bind: 1 },
                    Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Bound(1)),
                ],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let mut row = layout::compile(&card, &Subtypes::default()).expect("stand-in attacker compiles");
    row.triggers.remove(0)
}

struct Book {
    trig: TriggerRow,
}

impl Book {
    fn new() -> Self {
        Self {
            trig: compile_attack_tap_any(),
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let mut f = Face {
            types: CREATURE,
            name: u32::from(card),
            keywords: kw::HASTE,
            ..Default::default()
        };
        (f.power, f.toughness) = if card == ATTACKER { (2, 1) } else { (2, 2) };
        f
    }

    fn has_triggers(&self) -> bool {
        true
    }

    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }

    fn trigger(&self, card: u16, _face: u8, i: u8) -> Option<Trigger<'_>> {
        (card == ATTACKER && i == 0).then_some(Trigger {
            on: self.trig.on,
            seat: self.trig.seat,
            this: self.trig.this,
            filter: self.trig.filter,
            effect: Spell {
                ops: &self.trig.ops,
                consts: &self.trig.words,
                regs: self.trig.regs,
                routine: RT_ATTACK,
                ..Spell::EMPTY
            },
        })
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        (routine == RT_ATTACK).then(|| self.trigger(ATTACKER, 0, 0))?
    }
}

struct NoLog;

impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    log: NoLog,
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            log: NoLog,
        };
        w.g.set_rng(&Xoshiro256::from_seed(0x5441_5041_4E59_3901));
        let decks: [&[u16]; 2] = [&DECK; 2];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let mut cx =
            Ctx::<J, NoLog, St, StoreRng>::new(&mut *w.g, &mut *w.d, &mut w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        w
    }

    fn bf(&mut self) -> u8 {
        zone::battlefield(self.g.regions().n)
    }

    fn put_bf(&mut self, seat: u8, card: u16) -> StoreObj {
        let bf = self.bf();
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap() as u16;
        let ev = Event::new(K::ZoneMove, 0)
            .with_a(u32::from(slot))
            .with_b(u32::from(card) | (u32::from(seat) << 24))
            .with_c(pack_dest(bf, Pos::Top))
            .with_cause(Cause::Create as u8);
        emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut self.log, &ev, &[]).unwrap()
    }

    fn tap(&mut self, obj: StoreObj) {
        let b = next_batch(&mut *self.g).unwrap();
        let ev = Event::new(K::Tap, b).with_a(obj.to_u32());
        emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut self.log, &ev, &[]).unwrap();
    }

    fn is_tapped(&self, obj: StoreObj) -> bool {
        self.g.slots[usize::from(obj.slot)].status & status::TAPPED != 0
    }

    fn step(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match step::<J, NoLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env)
            .unwrap()
        {
            Outcome::Decision(dec) => dec,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn apply_idx(&mut self, dec: &Decision, idx: u16) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match apply::<J, NoLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            dec.tag,
            idx,
        )
        .unwrap()
        {
            Outcome::Decision(next) => next,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn actions(&mut self, dec: &Decision) -> Vec<u32> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<J, NoLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut self.log, &mut env);
        let f = cx.frame(dec.frame).unwrap();
        let n = legal::fill(&mut cx, f, dec.kind) as usize;
        (0..n)
            .map(|i| legal::nth(&mut cx, f, dec.kind, i as u32).unwrap())
            .collect()
    }

    fn pass_to_begin_combat(&mut self, mut dec: Decision, seat: u8) -> Decision {
        use gx_core::control::step::id::BEGIN_COMBAT;
        for _ in 0..200 {
            if dec.kind == DecisionKind::Priority
                && dec.seat == seat
                && self.g.turn_plan.active == seat
                && self.g.turn_plan.cursor == BEGIN_COMBAT
            {
                return dec;
            }
            dec = self.apply_idx(&dec, 0);
        }
        panic!("never reached BEGIN_COMBAT for seat {seat}");
    }

    fn pass_to_declare_attackers(&mut self, mut dec: Decision, seat: u8) -> Decision {
        for _ in 0..200 {
            if dec.kind == DecisionKind::DeclareAttackers && dec.seat == seat {
                return dec;
            }
            dec = self.apply_idx(&dec, 0);
        }
        panic!("never reached DeclareAttackers for seat {seat}");
    }

    fn declare_one_attacker(
        &mut self,
        mut dec: Decision,
        obj: StoreObj,
        target_seat: u32,
    ) -> Decision {
        assert_eq!(dec.kind, DecisionKind::DeclareAttackers);
        let want = combat::operand(obj.slot, target_seat);
        let idx = self
            .actions(&dec)
            .iter()
            .position(|&a| class_of(a) == class::ATTACK && arg_of(a) == want)
            .expect("attack option offered") as u16;
        dec = self.apply_idx(&dec, idx);
        if dec.kind == DecisionKind::DeclareAttackers {
            let done = self
                .actions(&dec)
                .iter()
                .position(|&a| class_of(a) == class::DONE)
                .expect("DONE offered") as u16;
            dec = self.apply_idx(&dec, done);
        }
        dec
    }
}

/// CR 109.5, 110.2, 609.3: when seat 0 attacks with no other untapped creature
/// of its own and seat 1 controls an untapped creature, `Effect::TapAnyNumber`
/// with `Filter::Controller(Relation::You)` skips `Choose` and proceeds straight
/// to `DeclareBlockers`.
#[test]
fn tap_any_number_skips_choose_when_only_opponent_controls_untapped_creature() {
    let mut w = World::new();
    let dec = w.step();
    let dec = w.pass_to_begin_combat(dec, 0);
    let attacker = w.put_bf(0, ATTACKER);
    let opp_creature = w.put_bf(1, BEAR);

    let dec = w.pass_to_declare_attackers(dec, 0);
    let mut dec = w.declare_one_attacker(dec, attacker, 1);

    // Pass priority until DeclareBlockers; Choose must never be posed.
    for _ in 0..40 {
        assert_ne!(
            dec.kind,
            DecisionKind::Choose,
            "Choose must not be posed when only the opponent controls an untapped creature"
        );
        if dec.kind == DecisionKind::DeclareBlockers {
            break;
        }
        assert_eq!(dec.kind, DecisionKind::Priority);
        dec = w.apply_idx(&dec, 0);
    }
    assert_eq!(dec.kind, DecisionKind::DeclareBlockers);
    assert_eq!(dec.seat, 1);
    assert!(!w.is_tapped(opp_creature));
    assert_eq!(w.g.seats[0].life, 20);
}

/// CR 109.5, 110.2, 608.2d: when seat 0 also controls an untapped creature,
/// `Choose` offers only seat 0's untapped creature plus `DONE`, never seat 1's
/// untapped creature or seat 0's already-tapped creatures.
#[test]
fn tap_any_number_offers_only_controllers_untapped_creatures() {
    let mut w = World::new();
    let dec = w.step();
    let dec = w.pass_to_begin_combat(dec, 0);
    let attacker = w.put_bf(0, ATTACKER);
    let own_untapped = w.put_bf(0, BEAR);
    let own_tapped = w.put_bf(0, BEAR);
    w.tap(own_tapped);
    let opp_untapped = w.put_bf(1, BEAR);

    let dec = w.pass_to_declare_attackers(dec, 0);
    let mut dec = w.declare_one_attacker(dec, attacker, 1);

    for _ in 0..20 {
        if dec.kind == DecisionKind::Choose {
            break;
        }
        assert_eq!(dec.kind, DecisionKind::Priority);
        dec = w.apply_idx(&dec, 0);
    }
    assert_eq!(dec.kind, DecisionKind::Choose);
    assert_eq!(dec.seat, 0);

    let acts = w.actions(&dec);
    let picks: Vec<u32> = acts
        .iter()
        .copied()
        .filter(|&a| class_of(a) == class::CHOOSE)
        .map(|a| arg_of(a) - operand::CHOOSE_BASE)
        .collect();
    assert_eq!(
        picks,
        vec![u32::from(own_untapped.slot)],
        "only seat 0's untapped creature may be offered (opp={}, tapped={})",
        opp_untapped.slot,
        own_tapped.slot
    );

    let want = operand::CHOOSE_BASE + u32::from(own_untapped.slot);
    let pick_idx = acts
        .iter()
        .position(|&a| class_of(a) == class::CHOOSE && arg_of(a) == want)
        .unwrap() as u16;
    dec = w.apply_idx(&dec, pick_idx);
    // With no more untapped creatures remaining, the choice finishes automatically
    // (or offers DONE if another step remains).
    if dec.kind == DecisionKind::Choose {
        let done = w
            .actions(&dec)
            .iter()
            .position(|&a| class_of(a) == class::DONE)
            .unwrap() as u16;
        dec = w.apply_idx(&dec, done);
    }
    assert!(w.is_tapped(own_untapped));
    assert!(!w.is_tapped(opp_untapped));
    assert_eq!(w.g.seats[0].life, 21);
    for _ in 0..20 {
        if dec.kind == DecisionKind::DeclareBlockers {
            break;
        }
        dec = w.apply_idx(&dec, 0);
    }
    assert_eq!(dec.kind, DecisionKind::DeclareBlockers);
}
