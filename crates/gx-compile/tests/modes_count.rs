//! Compiling `Effect::ModalPick` and modal triggered abilities
//! (`gx_compile::layout`, `gx_compile::routine::modal`; CR 700.2, 702.120a,
//! 603.3c).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, compile};
use gx_ir::ability::{Ability, Limits, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::modal::{Modal, ModalPick};
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};
use gx_prog::spell::ModePick;

fn gain(n: i32) -> Effect {
    Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(n))
}

fn draw(n: i32) -> Effect {
    Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(n))
}

fn destroy_target(i: u8) -> Effect {
    Effect::Destroy(ObjSet::One(ObjRef::Target(i)))
}

fn artifact_target() -> Target {
    Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Artifact),
        players: Players::All,
    }
}

fn opcodes(ops: &[gx_prog::op::d02_ir_program_filters::Op]) -> Vec<Opcode> {
    ops.iter()
        .map(|&op| Instr::decode(op).expect("valid op").op)
        .collect()
}

/// CR 700.2, 700.2a: `Effect::ModalPick` sets `Row::mode_pick`, `Row::modes`,
/// `Row::mode_targets`, and compiles its modes with mask-bit tests.
#[test]
fn choose_two_pick_compiles_with_mode_pick_and_mask_tests() {
    let modal = Modal {
        modes: vec![
            (0, vec![gain(2)]),
            (0, vec![draw(1)]),
            (0, vec![destroy_target(0)]),
            (1, vec![gain(3)]),
        ],
    };
    let card = Card {
        types: vec![CardType::Sorcery],
        cost: Some(ManaCost {
            generic: 4,
            pips: [2, 0, 0, 0, 0, 0],
            ..ManaCost::default()
        }),
        abilities: vec![Ability::Spell(Body {
            targets: vec![artifact_target()],
            effects: vec![Effect::ModalPick(Box::new(ModalPick {
                modal,
                min: 2,
                max: 2,
                by: Default::default(),
                surcharge: ManaCost::default(),
when: None,
}))],
            ..Default::default()
        })],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("choose-two compiles");
    assert_eq!(row.modes, 4);
    assert_eq!(row.mode_targets, [0, 0, 0, 1, 1]);
    assert_eq!(
        row.mode_pick,
        ModePick {
            min: 2,
            max: 2,
            by: Default::default(),
            surcharge: [0; 8],
            budget: 0,
        }
    );
    let ops = opcodes(&row.ops);
    assert!(ops.contains(&Opcode::Mode));
    assert!(ops.contains(&Opcode::Div));
    assert!(ops.contains(&Opcode::Mul));
    assert!(ops.contains(&Opcode::Ne));
    assert!(ops.contains(&Opcode::JumpIfNot));
}

/// CR 702.120a, 903.4: escalate surcharge populates `Row::mode_pick.surcharge`
/// and contributes its coloured pips to colour identity.
#[test]
fn escalate_surcharge_compiles_into_mode_pick_and_identity() {
    let green = ManaCost {
        pips: [0, 0, 0, 0, 1, 0],
        ..ManaCost::default()
    };
    let modal = Modal {
        modes: vec![
            (0, vec![destroy_target(0)]),
            (1, vec![gain(3)]),
            (1, vec![draw(1)]),
        ],
    };
    let card = Card {
        types: vec![CardType::Instant],
        cost: Some(ManaCost {
            generic: 1,
            ..ManaCost::default()
        }),
        abilities: vec![Ability::Spell(Body {
            targets: vec![artifact_target()],
            effects: vec![Effect::ModalPick(Box::new(ModalPick {
                modal,
                min: 1,
                max: 3,
                by: Default::default(),
                surcharge: green,
when: None,
}))],
            ..Default::default()
        })],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("escalate compiles");
    assert_eq!(row.modes, 3);
    assert_eq!(row.mode_targets, [0, 1, 1, 1]);
    assert_eq!(
        row.mode_pick,
        ModePick {
            min: 1,
            max: 3,
            by: Default::default(),
            surcharge: [0, 0, 0, 0, 1, 0, 0, 0],
            budget: 0,
        }
    );
    // Green bit (bit 4) is included in colour identity from the surcharge.
    assert_eq!(layout::identity(&card), 1 << 4);
}

/// CR 603.3c, 700.2a: a triggered ability with `Effect::Modal` compiles with
/// the mode ops and carries `modes` and `mode_targets` on `TriggerRow`.
#[test]
fn modal_trigger_carries_modes_and_compiles_mode_ops() {
    let modal = Modal {
        modes: vec![
            (0, vec![gain(3)]),
            (0, vec![draw(1)]),
            (0, vec![destroy_target(0)]),
        ],
    };
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((5, 5)),
        cost: Some(ManaCost {
            generic: 4,
            pips: [0, 0, 0, 0, 2, 0],
            ..ManaCost::default()
        }),
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)),
            body: Body {
                targets: vec![artifact_target()],
                effects: vec![Effect::Modal(Box::new(modal))],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("modal trigger compiles");
    assert_eq!(row.triggers.len(), 1);
    let trig = &row.triggers[0];
    assert_eq!(trig.modes, 3);
    assert_eq!(trig.mode_targets, [0, 0, 0, 1]);
    assert!(opcodes(&trig.ops).contains(&Opcode::Mode));
}

/// `Effect::ModalPick` is the whole body of a spell or of a triggered ability
/// (CR 603.3c, 700.2d); anywhere else it refuses `engine:modes pick`.
#[test]
fn modal_pick_of_a_trigger_is_its_rows_and_refuses_elsewhere() {
    let pick = || {
        Effect::ModalPick(Box::new(ModalPick {
            modal: Modal {
                modes: vec![(0, vec![gain(1)]), (0, vec![draw(1)])],
            },
            min: 1,
            max: 2,
            by: Default::default(),
            surcharge: ManaCost::default(),
when: None,
}))
    };

    // Triggered ability.
    let trig_card = Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)),
            body: Body {
                targets: Vec::new(),
                effects: vec![pick()],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let row = compile(&trig_card, &Subtypes::default()).expect("the trigger compiles");
    let t = &row.triggers[0];
    assert_eq!((t.modes, t.mode_pick.min, t.mode_pick.max), (2, 1, 2));

    // Activated ability.
    let act_card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects: vec![pick()],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    assert_eq!(
        compile(&act_card, &Subtypes::default()).err().as_deref(),
        Some("engine:modes pick")
    );

    // Nested inside a spell's `If`.
    let nested_card = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: vec![Effect::If {
                cond: Cond::All(Vec::new()),
                then: vec![pick()],
                otherwise: Vec::new(),
            }],
            ..Default::default()
        })],
        ..Card::default()
    };
    assert_eq!(
        compile(&nested_card, &Subtypes::default()).err().as_deref(),
        Some("engine:modes pick")
    );
}

/// CR 700.2: `Effect::ModalPick` with fewer than 2 modes refuses `engine:modes`.
#[test]
fn modal_pick_fewer_than_two_modes_refuses() {
    for modes in [vec![(0, vec![gain(1)])], Vec::new()] {
        let card = Card {
            types: vec![CardType::Sorcery],
            abilities: vec![Ability::Spell(Body {
                targets: Vec::new(),
                effects: vec![Effect::ModalPick(Box::new(ModalPick {
                    modal: Modal { modes },
                    min: 1,
                    max: 1,
                    by: Default::default(),
                    surcharge: ManaCost::default(),
when: None,
}))],
                ..Default::default()
            })],
            ..Card::default()
        };
        assert_eq!(
            compile(&card, &Subtypes::default()).err().as_deref(),
            Some("engine:modes")
        );
    }
}

/// CR 702.120a: nonzero escalate surcharge is only valid when `min == 1 && max > 1`;
/// other bounds refuse `engine:modes surcharge`.
#[test]
fn modal_pick_surcharge_on_non_escalate_bounds_refuses() {
    let one_generic = ManaCost {
        generic: 1,
        ..ManaCost::default()
    };
    let green = ManaCost {
        pips: [0, 0, 0, 0, 1, 0],
        ..ManaCost::default()
    };
    for (min, max, surcharge) in [(2, 2, one_generic), (1, 1, green), (2, 3, one_generic)] {
        let card = Card {
            types: vec![CardType::Sorcery],
            abilities: vec![Ability::Spell(Body {
                targets: Vec::new(),
                effects: vec![Effect::ModalPick(Box::new(ModalPick {
                    modal: Modal {
                        modes: vec![(0, vec![gain(1)]), (0, vec![draw(1)]), (0, vec![gain(2)])],
                    },
                    min,
                    max,
                    by: Default::default(),
                    surcharge,
when: None,
}))],
                ..Default::default()
            })],
            ..Card::default()
        };
        assert_eq!(
            compile(&card, &Subtypes::default()).err().as_deref(),
            Some("engine:modes surcharge"),
            "min={min} max={max} with nonzero surcharge should refuse"
        );
    }
}
