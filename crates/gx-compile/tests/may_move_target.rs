//! "You may [move] target [object]. If you do, [effect]" (CR 601.2c, 608.2c,
//! 608.2d): a move of an announced target inside an optional effect compiles,
//! where the same move as a payment's cost part refuses, since a cost never
//! targets (CR 601.2c). Invented cards only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Destination, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::pay::Pay;
use gx_ir::value::Value;

fn one_target() -> ObjSet {
    ObjSet::One(ObjRef::Target(0))
}

fn enters(effects: Vec<Effect>) -> Card {
    Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::ZoneChange {
                from: None,
                to: Zone::Battlefield,
                objects: Filter::SameObject(ObjRef::Source),
            },
            body: Body {
                targets: vec![Target {
                    kind: TargetKind::Object(Zone::Graveyard),
                    filter: Filter::Type(CardType::Creature),
                    players: Players::All,
                }],
                effects,
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

fn gain() -> Effect {
    Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(2))
}

/// CR 608.2d: the optional move of the target and the life it gates compile.
#[test]
fn a_may_move_of_the_target_compiles() {
    let card = enters(vec![Effect::May(vec![
        Effect::Move(one_target(), Destination::Exile),
        gain(),
    ])]);
    layout::compile(&card, &Subtypes::default()).expect("the optional move of a target compiles");
}

/// CR 601.2c: the same move as a payment's cost part names a target and
/// refuses.
#[test]
fn the_move_as_a_payment_names_a_target() {
    let pay = Effect::Pay(Box::new(Pay {
        cost: Cost {
            parts: vec![CostPart::Move {
                set: one_target(),
                count: 1,
                to: Destination::Exile,
            }],
        },
    }));
    let err = layout::compile(&enters(vec![pay]), &Subtypes::default())
        .expect_err("a payment never targets");
    assert_eq!(err, "engine:cost names a target");
}

/// CR 608.2d: "you may have this get +1/+1" isn't asked once the creature has left; with "and gain 2 life",
/// which doesn't need the creature, the form is refused by name, since the life would be lost with it.
#[test]
fn a_choice_to_change_what_may_have_left_holds_nothing_else() {
    let pump = || {
        Effect::Continuous(Continuous {
            on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
            changes: vec![Change::Pump {
                power: Amount::Fixed(1),
                toughness: Amount::Fixed(1),
            }],
            duration: Duration::EndOfTurn,
        })
    };
    let of = |steps: Vec<Effect>| {
        let card = enters(vec![Effect::May(steps)]);
        layout::compile(&card, &Subtypes::default()).map(|_| ())
    };
    of(vec![pump()]).expect("one change compiles");
    of(vec![pump(), pump()]).expect("two changes of one object compile");
    let err = of(vec![pump(), gain()]).expect_err("a gain beside it doesn't");
    assert_eq!(err, "compile:may change what has left, and more");
}

/// CR 608.2b, 608.2d (#8067): one recursive rule over all steps and arms:
/// - e08: a step that hangs on an earlier step ("if you do") never keeps `CHOOSE_MAY` alive;
/// - b1: `MayElse` / `MayOnceEachTurn` with an independent draw beside a targeted step keeps asking;
/// - b2: `ChooseOne` whose arm has an independent draw beside a targeted step keeps asking;
/// - b3: `GainControlThen` with an independent draw beside it keeps asking (with `Reflexive` guards);
/// - b4: `PutAttached` guards the card target, not the host target (CR 301.5c Equipment enters unattached);
/// - b5: `MayByElse` does not guard the deciding target player when the else arm does not need them.
#[test]
fn multi_target_may_one_recursive_rule_over_steps_and_arms() {
    use gx_ir::arith::Expr;
    use gx_ir::effect::AttachHost;
    use gx_ir::filter::Prop;
    use gx_ir::flow::Cond;
    use gx_ir::value::Cmp;

    let target_creature = || Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    };
    let target_player = || Target {
        kind: TargetKind::Player,
        filter: Filter::Any,
        players: Players::All,
    };
    let compile_ops = |targets: Vec<Target>, effects: Vec<Effect>| {
        let body = Body {
            targets,
            effects,
            ..Body::default()
        };
        let compiled = gx_compile::routine::compile(&body, &Subtypes::default()).expect("compiles");
        let mut text = String::new();
        gx_prog::op::disassemble(&compiled.ops, &mut text).unwrap();
        text
    };
    let guards = |text: &str, r: u8| {
        let Some((before, _)) = text.split_once("CHOOSE_MAY") else {
            return false;
        };
        let self_eq = format!(", r{r}, r{r}");
        let min_r = format!(", r{r}\n");
        before.contains(&self_eq) || before.contains(&min_r)
    };
    let pump_t0 = Effect::Continuous(Continuous {
        on: Recipient::Objects(ObjSet::One(ObjRef::Target(0))),
        changes: vec![Change::Pump {
            power: Amount::Fixed(1),
            toughness: Amount::Fixed(1),
        }],
        duration: Duration::EndOfTurn,
    });
    let draw = Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(1));

    // Positive: Continuous and Damage guard r0; multi-step all on r0 guards r0.
    let t = compile_ops(
        vec![target_creature(), target_creature()],
        vec![Effect::May(vec![pump_t0.clone()])],
    );
    assert!(guards(&t, 0), "Continuous must guard r0:\n{t}");

    let t = compile_ops(
        vec![target_creature(), target_creature()],
        vec![Effect::May(vec![Effect::Damage {
            to: Recipient::Target(0),
            amount: Value::Fixed(2),
        }])],
    );
    assert!(guards(&t, 0), "Damage must guard r0:\n{t}");

    // a (e08): "you may move target 0; if you do, deal damage equal to its power to target 1".
    let if_you_do = Effect::If {
        cond: Cond::Compare(
            Value::Count(Box::new(ObjSet::Moved(0))),
            Cmp::Ge,
            Value::Fixed(1),
        ),
        then: vec![Effect::Damage {
            to: Recipient::Target(1),
            amount: Value::Expr(Box::new(Expr::Sum(
                Prop::Power,
                ObjSet::MovedBefore(0, Box::new(Filter::Any)),
            ))),
        }],
        otherwise: Vec::new(),
    };
    let t = compile_ops(
        vec![target_creature(), target_creature()],
        vec![Effect::May(vec![
            Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile),
            if_you_do,
        ])],
    );
    assert!(guards(&t, 0), "e08 If-you-do must guard r0:\n{t}");
    assert!(!guards(&t, 1), "e08 must not require r1:\n{t}");

    // e08 direct lowering form (2a4b77f0): Move(T0) followed by Damage(T1, Of(Power, T0)).
    let t = compile_ops(
        vec![target_creature(), target_creature()],
        vec![Effect::May(vec![
            Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile),
            Effect::Damage {
                to: Recipient::Target(1),
                amount: Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Target(0)))),
            },
        ])],
    );
    assert!(guards(&t, 0), "e08 direct form must guard r0:\n{t}");
    assert!(!guards(&t, 1), "e08 direct form must not require r1:\n{t}");

    // b1: MayElse and MayOnceEachTurn with an independent draw beside a targeted step keep asking.
    let t = compile_ops(
        vec![target_creature(), target_creature()],
        vec![Effect::MayElse(Box::new([
            vec![pump_t0.clone(), draw.clone()],
            vec![gain()],
        ]))],
    );
    assert!(!guards(&t, 0), "b1 MayElse with draw must not guard r0:\n{t}");
    let trig_card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::ZoneChange {
                from: None,
                to: Zone::Battlefield,
                objects: Filter::SameObject(ObjRef::Source),
            },
            body: Body {
                targets: vec![target_creature(), target_creature()],
                effects: vec![Effect::MayOnceEachTurn(vec![pump_t0.clone(), draw.clone()])],
                ..Body::default()
            },
        }],
        ..Card::default()
    };
    let row = layout::compile(&trig_card, &Subtypes::default()).expect("trigger compiles");
    let mut t = String::new();
    gx_prog::op::disassemble(&row.triggers[0].ops, &mut t).unwrap();
    assert!(
        !guards(&t, 0),
        "b1 MayOnceEachTurn with draw must not guard r0:\n{t}"
    );

    // b2: ChooseOne arm with an independent draw beside a targeted step keeps asking.
    let t = compile_ops(
        vec![target_creature(), target_creature()],
        vec![Effect::May(vec![Effect::ChooseOne(Box::new([
            vec![pump_t0.clone(), draw.clone()],
            vec![Effect::Damage {
                to: Recipient::Target(0),
                amount: Value::Fixed(1),
            }],
        ]))])],
    );
    assert!(
        !guards(&t, 0),
        "b2 ChooseOne with draw in arm 0 must not guard r0:\n{t}"
    );

    // b3: GainControlThen with an independent draw beside it keeps asking; with Reflexive guards.
    let gift = Effect::GainControlThen(PlayerRef::Target(0), ObjRef::Target(1), Vec::new());
    let t = compile_ops(
        vec![target_player(), target_creature()],
        vec![Effect::May(vec![gift.clone(), draw.clone()])],
    );
    assert!(
        !guards(&t, 0) && !guards(&t, 1),
        "b3 GainControlThen + independent draw must not guard r0/r1:\n{t}"
    );
    let t = compile_ops(
        vec![target_player(), target_creature()],
        vec![Effect::May(vec![Effect::GainControlThen(
            PlayerRef::Target(0),
            ObjRef::Target(1),
            vec![gain()],
        )])],
    );
    assert!(
        guards(&t, 0) && guards(&t, 1),
        "b3 GainControlThen alone must guard r0 and r1:\n{t}"
    );

    // b4: PutAttached guards the put card (r0), not the host (r1) (CR 301.5c Equipment).
    let target_yard_eq = Target {
        kind: TargetKind::Object(Zone::Graveyard),
        filter: Filter::Any,
        players: Players::All,
    };
    let t = compile_ops(
        vec![target_yard_eq, target_creature()],
        vec![Effect::May(vec![Effect::PutAttached {
            set: ObjSet::One(ObjRef::Target(0)),
            controller: PlayerRef::You,
            host: AttachHost::Object(ObjRef::Target(1)),
        }])],
    );
    assert!(guards(&t, 0), "b4 PutAttached must guard card r0:\n{t}");
    assert!(
        !guards(&t, 1),
        "b4 PutAttached must not guard host r1 (Equipment enters unattached):\n{t}"
    );

    // b5: MayByElse does not guard deciding target player r0 when else arm does not need them.
    let t = compile_ops(
        vec![target_player(), target_creature()],
        vec![Effect::May(vec![Effect::MayByElse(
            PlayerRef::Target(0),
            Box::new([
                vec![Effect::GainLife(
                    PlayerSet::One(PlayerRef::Target(0)),
                    Value::Fixed(1),
                )],
                vec![draw],
            ]),
        )])],
    );
    assert!(
        !guards(&t, 0),
        "b5 MayByElse with independent else arm must not guard r0:\n{t}"
    );
}
