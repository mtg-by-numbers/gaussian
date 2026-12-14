//! "You may do it, but only once each turn" (`Effect::MayOnceEachTurn`, CR
//! 603.2h, 608.2d, 400.7): the trigger row tests `cond::ONCE_NOT_TAKEN` for its
//! ability's index when the event occurs, the routine tests the mark again as it
//! resolves and before it asks (`ONCE_TAKEN`), and records the action as the
//! answer is yes (`ONCE_MARK`), before the steps. The several events of an "or"
//! trigger, one ability each, share the limit; two abilities do not.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value;
use gx_prog::op::{Opcode, d02_ir_program_filters::Op};
use gx_prog::spell::cond;

fn draw() -> Effect {
    Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(1))
}

fn gain(n: i32) -> Effect {
    Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(n))
}

fn on(to: Zone, steps: Vec<Effect>) -> Ability {
    Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body { effects: vec![Effect::MayOnceEachTurn(steps)], ..Default::default() },
    }
}

fn compile(abilities: Vec<Ability>) -> Result<layout::Row, String> {
    let c = Card { types: vec![CardType::Creature], abilities, ..Card::default() };
    layout::compile(&c, &Subtypes::default())
}

fn count(ops: &[Op], code: Opcode) -> usize {
    ops.iter().filter(|o| o.opcode == code as u8).count()
}

fn first(ops: &[Op], code: Opcode) -> usize {
    ops.iter().position(|o| o.opcode == code as u8).expect("the op is there")
}

/// The row tests the mark for the face's ability index; the routine tests, asks,
/// then records, in that order, and never records before the answer.
#[test]
fn the_row_tests_and_the_routine_tests_asks_and_records() {
    let r = compile(vec![on(Zone::Battlefield, vec![draw()])]).expect("compiles");
    let t = &r.triggers[0];
    assert_eq!((t.cond.kind, t.cond.value), (cond::ONCE_NOT_TAKEN, 0));
    let o = &t.ops;
    assert_eq!((count(o, Opcode::OnceTaken), count(o, Opcode::OnceMark)), (1, 1));
    let (test, ask, mark) =
        (first(o, Opcode::OnceTaken), first(o, Opcode::ChooseMay), first(o, Opcode::OnceMark));
    assert!(test < ask && ask < mark, "{test} {ask} {mark}");
    assert!(mark < first(o, Opcode::Draw), "the steps follow the record");
}

/// The mark is the ability's own: a second ability of the face has the next one,
/// and the index is the ability's place in the face, not among its triggers.
#[test]
fn each_ability_has_its_own_index() {
    let r = compile(vec![
        on(Zone::Battlefield, vec![draw()]),
        on(Zone::Graveyard, vec![gain(1)]),
    ])
    .expect("compiles");
    let at: Vec<_> = r.triggers.iter().map(|t| (t.cond.kind, t.cond.value)).collect();
    assert_eq!(at, [(cond::ONCE_NOT_TAKEN, 0), (cond::ONCE_NOT_TAKEN, 1)]);
}

/// One ability on several events is one limit: the events' abilities, the same
/// body one after the other, share the index.
#[test]
fn the_events_of_an_or_trigger_share_the_limit() {
    let r = compile(vec![
        on(Zone::Battlefield, vec![draw()]),
        on(Zone::Battlefield, vec![draw()]),
        on(Zone::Battlefield, vec![gain(1)]),
    ])
    .expect("compiles");
    let at: Vec<_> = r.triggers.iter().map(|t| t.cond.value).collect();
    assert_eq!(at, [0, 0, 2]);
}

/// A body with another step beside the limited action, or a limited action
/// that is not a trigger's, is refused by name.
#[test]
fn other_places_are_refused() {
    let mut a = on(Zone::Battlefield, vec![draw()]);
    if let Ability::Triggered { body, .. } = &mut a {
        body.effects.push(gain(1));
    }
    assert_eq!(compile(vec![a]).err().as_deref(), Some("engine:once each turn beside other steps"));
    let spell = Ability::Spell(Body {
        effects: vec![Effect::MayOnceEachTurn(vec![draw()])],
        ..Default::default()
    });
    assert!(compile(vec![spell]).is_err());
}

/// An action that begins with a payment is taken when the payment is made
/// (CR 118.12, 603.2h): the mark follows the payment and a jump on its result
/// skips it, so a player who cannot pay uses nothing up. The payment asks
/// whether it is made: no yes or no stands before it (CR 608.2d).
#[test]
fn a_payment_first_action_records_after_the_payment() {
    let pay = gx_ir::pay::Pay {
        cost: gx_ir::cost::Cost { parts: vec![gx_ir::cost::CostPart::PayLife(Value::Fixed(1))] },
    };
    let steps = vec![
        Effect::PayMust(Box::new(pay)),
        Effect::If { cond: gx_ir::flow::Cond::Paid(0), then: vec![draw()], otherwise: vec![] },
    ];
    let r = compile(vec![on(Zone::Battlefield, steps)]).expect("compiles");
    let o = &r.triggers[0].ops;
    assert_eq!(count(o, Opcode::OnceMark), 1);
    assert_eq!(count(o, Opcode::ChooseMay), 0);
    let (pay, mark) = (first(o, Opcode::PayCost), first(o, Opcode::OnceMark));
    assert!(pay < mark, "{pay} {mark}");
    assert_eq!(o[mark - 1].opcode, Opcode::JumpIfNot as u8, "the record is skipped when unpaid");
}
