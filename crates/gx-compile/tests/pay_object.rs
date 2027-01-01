//! "Unless that player sacrifices it" in a resolving payment (CR 118.12,
//! 608.2d, 701.21a): a sacrifice of the one object the ability names (a target
//! or the event's object) is a pick the payer makes, not a cost-only frame's
//! leg, which holds neither the targets nor the event. Hand-built IR only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::pay::{Pay, PayBy};
use gx_ir::value::Value;

fn sacrifice(set: ObjSet) -> Pay {
    Pay {
        cost: Cost {
            parts: vec![CostPart::Sacrifice { set, count: 1 }],
        },
    }
}

fn then_damage(to: PlayerRef) -> Vec<Effect> {
    vec![Effect::If {
        cond: Cond::Not(Box::new(Cond::Paid(0))),
        then: vec![Effect::Damage {
            to: Recipient::Players(PlayerSet::One(to)),
            amount: Value::Fixed(2),
        }],
        otherwise: Vec::new(),
    }]
}

fn compile(pay: Effect, then: Vec<Effect>) -> Result<Vec<u32>, String> {
    let mut effects = vec![pay];
    effects.extend(then);
    let body = Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    };
    routine::compile(&body, &Subtypes::default()).map(|c| c.words)
}

fn by(payer: PlayerRef, set: ObjSet) -> Effect {
    Effect::PayBy(Box::new(PayBy {
        payer,
        pay: sacrifice(set),
        must: false,
    }))
}

/// CR 118.12, 701.21a: the target's controller picks the target or declines, and
/// "unless" reads whether it moved, with no cost-only frame (no `PAY_COST` op).
#[test]
fn a_target_the_payer_may_sacrifice_is_a_pick() {
    let target = ObjSet::One(ObjRef::Target(0));
    let payer = PlayerRef::ControllerOf(ObjRef::Target(0));
    let w = compile(by(payer, target), then_damage(PlayerRef::ControllerOf(ObjRef::Target(0))));
    assert!(w.is_ok(), "{w:?}");
}

/// The event's one object (an `EventGroup` of one, CR 603.2) is named the same way.
#[test]
fn the_events_object_the_controller_may_sacrifice_is_a_pick() {
    let w = compile(
        Effect::Pay(Box::new(sacrifice(ObjSet::EventGroup))),
        then_damage(PlayerRef::You),
    );
    assert!(w.is_ok(), "{w:?}");
}

/// A mandatory payment keeps its refusal: nothing is asked, and the pick may decline.
#[test]
fn a_mandatory_sacrifice_of_a_target_stays_refused() {
    let w = compile(
        Effect::PayBy(Box::new(PayBy {
            payer: PlayerRef::ControllerOf(ObjRef::Target(0)),
            pay: sacrifice(ObjSet::One(ObjRef::Target(0))),
            must: true,
        })),
        Vec::new(),
    );
    assert_eq!(w, Err("engine:cost sacrifice target".to_owned()));
}

/// After another player's payment, damage to the source's controller is "that
/// player" read as the wrong player, so the payment is not compiled.
#[test]
fn damage_to_the_source_controller_after_the_payer_stays_refused() {
    let w = compile(
        by(
            PlayerRef::ControllerOf(ObjRef::Target(0)),
            ObjSet::One(ObjRef::Target(0)),
        ),
        then_damage(PlayerRef::ControllerOf(ObjRef::Source)),
    );
    assert_eq!(
        w,
        Err("engine:pay consequence hits the source's controller".to_owned())
    );
}

/// CR 118.12, 608.2d: a fixed-object payment whose decline triggers a
/// consequence (`Not(Paid(0))`) upgrades its `CHOOSE_OBJS` word from `PAY_MAY`
/// to `PAY_UNLESS`; an optional "if you do" keeps `PAY_MAY`.
#[test]
fn fixed_object_payment_marks_unless_only_when_decline_has_consequence() {
    use gx_prog::op::choose_objs;
    let target = ObjSet::One(ObjRef::Target(0));
    let payer = PlayerRef::ControllerOf(ObjRef::Target(0));
    let unless_words =
        compile(by(payer, target.clone()), then_damage(payer)).expect("unless compiles");
    assert!(
        unless_words.contains(&choose_objs::pack(0, 1, choose_objs::PAY_UNLESS)),
        "expected PAY_UNLESS in {unless_words:#x?}"
    );
    let may_words = compile(
        by(payer, target),
        vec![Effect::If {
            cond: Cond::Paid(0),
            then: vec![Effect::GainLife(PlayerSet::One(payer), Value::Fixed(2))],
            otherwise: Vec::new(),
        }],
    )
    .expect("may compiles");
    assert!(
        may_words.contains(&choose_objs::pack(0, 1, choose_objs::PAY_MAY)),
        "expected PAY_MAY in {may_words:#x?}"
    );
}

/// "When this dies, you may exile it. If you do": an act on the card it became, in whichever
/// graveyard that is (CR 400.7e, 404.1), and no cost paid from the player's own. Mandatory, or for
/// a card that is not in a graveyard, it stays refused.
#[test]
fn exiling_the_card_the_source_became_is_an_act_and_no_cost() {
    use gx_ir::{effect::Destination, filter::Zone};
    let pay = || Pay {
        cost: Cost {
            parts: vec![CostPart::Move {
                set: ObjSet::One(ObjRef::SourceBecame),
                count: 1,
                to: Destination::Exile,
            }],
        },
    };
    let compile = |e: Effect, zone| {
        let body = Body {
            effects: vec![
                e,
                Effect::If {
                    cond: Cond::Paid(0),
                    then: vec![Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(1))],
                    otherwise: Vec::new(),
                },
            ],
            ..Default::default()
        };
        routine::compile_trigger(&body, &Subtypes::default(), zone)
    };
    let c = compile(Effect::Pay(Box::new(pay())), Zone::Graveyard).expect("compiles");
    let has = |op| c.ops.iter().any(|o| o.opcode == op as u8);
    use gx_prog::op::Opcode;
    assert!(has(Opcode::ChooseMay) && has(Opcode::MoveSet) && !has(Opcode::PayCost));
    let refused = Err("engine:cost move set".to_owned());
    for (e, zone) in [
        (Effect::PayMust(Box::new(pay())), Zone::Graveyard),
        (Effect::Pay(Box::new(pay())), Zone::Exile),
    ] {
        assert_eq!(compile(e, zone).map(|_| ()), refused);
    }
}
