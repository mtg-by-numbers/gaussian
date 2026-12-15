//! "Attacks each combat if able" compiles to `Op::Rule(8)` (CR 508.1d,
//! 613.11): both as a static ability on the source or on a scoped creature set
//! and as a continuous effect.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::rule::{self, MUST_ATTACK};
use gx_compile::statics::Op;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::rule::Rule;

fn face_rec(card_json: &str) -> FaceRec {
    let v = json::parse(card_json.as_bytes()).expect("valid json");
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: v,
    }
}

const MUST_ATTACK_CHANGE: &str = r#"{"kind":"Rule","args":{"RequireCombat":{"action":{"Attack":"Any"},"amount":{"AtLeast":{"kind":"Constant","args":1}}}}}"#;

/// CR 508.1d: a static "attacks each combat if able" on self compiles to
/// `Op::Rule(8)` (`ch_flag::MUST_ATTACK >> 4`).
#[test]
fn static_must_attack_compiles_to_rule_bit_8() {
    let f = face_rec(&format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Artifact", "Creature"],
                "supertypes": [],
                "subtypes": ["Construct"],
                "mana_cost": [{{"Generic": 4}}],
                "power_toughness": [5, 3]
            }},
            "abilities": [{{
                "kind": "Static",
                "args": {{
                    "kind": "Ordinary",
                    "affected": {{"Objects": {{"kind": "One", "args": {{"kind": "Source"}}}}}},
                    "changes": [{MUST_ATTACK_CHANGE}]
                }}
            }}]
        }}"#
    ));
    let card = lower::lower(&f).expect("must-attack static lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("must-attack static compiles");
    assert_eq!(MUST_ATTACK, 8);
    assert_eq!(rule::bits(&Rule::MustAttack), Some(8));
    assert_eq!(rule::op(&Rule::MustAttack), Some(Op::Rule(8)));
    assert_eq!(row.statics.len(), 1);
    assert_eq!(row.statics[0].parts.len(), 1);
    assert_eq!(row.statics[0].parts[0].op, Op::Rule(MUST_ATTACK));
    assert!(row.statics[0].parts[0].scope.self_only);
    assert!(row.combat.is_empty());
}

/// CR 508.1d: a scoped static giving creatures of a subtype you control
/// "attacks each combat if able" compiles to `Op::Rule(8)` with controller
/// scope `Rel::You`.
#[test]
fn scoped_must_attack_compiles_to_rule_bit_8() {
    let f = face_rec(&format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Artifact", "Creature"],
                "supertypes": [],
                "subtypes": ["Construct"],
                "mana_cost": [{{"Generic": 6}}],
                "power_toughness": [7, 5]
            }},
            "abilities": [{{
                "kind": "Static",
                "args": {{
                    "kind": "Ordinary",
                    "affected": {{"Objects": {{"kind": "Zone", "args": {{
                        "kind": "Permanent",
                        "scope": {{"Shared": "Battlefield"}},
                        "filter": {{"kind": "AllOf", "args": [
                            {{"kind": "Subtype", "args": "Construct"}},
                            {{"kind": "ControlledBy", "args": {{"kind": "One", "args": {{"kind": "AbilityController"}}}}}}
                        ]}}
                    }}}}}},
                    "changes": [{MUST_ATTACK_CHANGE}]
                }}
            }}]
        }}"#
    ));
    let card = lower::lower(&f).expect("scoped must-attack lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("scoped must-attack compiles");
    assert_eq!(row.statics.len(), 1);
    assert_eq!(row.statics[0].parts.len(), 1);
    assert_eq!(row.statics[0].parts[0].op, Op::Rule(8));
    assert!(!row.statics[0].parts[0].scope.self_only);
    assert!(row.statics[0].parts[0].scope.prog.is_some());
}

/// CR 508.1d, 611.2a: a continuous effect granting "attacks each combat if
/// able" compiles to `Op::Rule(8)` in the spell's effect table.
#[test]
fn continuous_must_attack_compiles_to_rule_bit_8() {
    let f = face_rec(&format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Instant"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{{"Color": "Red"}}]
            }},
            "abilities": [{{
                "kind": "Spell",
                "args": {{
                    "announcement": {{
                        "modes": null,
                        "targets": [{{
                            "slot": 0,
                            "count": {{"Exactly": {{"kind": "Constant", "args": 1}}}},
                            "kind": {{"Object": {{"kind": "Permanent", "zones": ["Battlefield"]}}}},
                            "filter": {{"kind": "CardType", "args": "Creature"}},
                            "chooser": null,
                            "constraints": [],
                            "distribute": null,
                            "players": null
                        }}]
                    }},
                    "body": {{
                        "instructions": [{{
                            "kind": "Effect",
                            "args": {{
                                "operation": {{
                                    "kind": "CreateContinuousEffect",
                                    "args": {{
                                        "source": {{"kind": "Source"}},
                                        "duration": "EndOfTurn",
                                        "evaluation": "Snapshot",
                                        "affected": {{"Objects": {{"kind": "Targets", "args": 0}}}},
                                        "changes": [{MUST_ATTACK_CHANGE}]
                                    }}
                                }}
                            }}
                        }}]
                    }}
                }}
            }}]
        }}"#
    ));
    let card = lower::lower(&f).expect("continuous must-attack lowers");
    let row =
        layout::compile(&card, &Subtypes::default()).expect("continuous must-attack compiles");
    assert_eq!(row.effects.spell.len(), 1);
    assert_eq!(row.effects.spell[0].len(), 1);
    assert_eq!(row.effects.spell[0][0].op, Op::Rule(8));
}

/// A goad is one effect's part (CR 701.15a): the rule's goad bit, until the
/// ability's controller's next turn. A static one is a combat check whose goader
/// is the controller of its source now (CR 701.15b).
#[test]
fn a_goad_effect_compiles_to_the_goad_part_and_a_static_one_to_a_check() {
    use gx_ir::ability::Ability;
    use gx_ir::card::Card;
    use gx_ir::change::Change;
    use gx_ir::continuous::{Continuous, Duration};
    use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
    use gx_ir::filter::{CardType, Filter, Zone};
    use gx_ir::statics::{Scope, StaticAbility};
    use gx_prog::op::Opcode;

    assert_eq!(rule::GOAD, 1 << 15);
    assert_eq!(rule::bits(&Rule::Goad), None);
    assert_eq!(rule::effect_op(&Rule::Goad), Some(Op::Rule(rule::GOAD)));
    let change = || Change::Rule(Box::new(Rule::Goad));
    let spell = Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Type(CardType::Creature),
                players: Players::All,
            }],
            effects: vec![Effect::Continuous(Continuous {
                duration: Duration::UntilYourNextTurn,
                changes: vec![change()],
                on: Recipient::Target(0),
            })],
            ..Default::default()
        })],
        ..Card::default()
    };
    let row = layout::compile(&spell, &Subtypes::default()).expect("a goad compiles");
    let parts = &row.effects.spell[0];
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].op, Op::Rule(rule::GOAD));
    let add = row
        .ops
        .iter()
        .find(|o| o.is(Opcode::AddEffect))
        .expect("an ADD_EFFECT");
    assert_eq!(add.c, 5, "until your next turn");

    let stat = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Static(StaticAbility {
            scope: Scope::This,
            changes: vec![change()],
            cond: None,
        })],
        ..Card::default()
    };
    // A static "is goaded" (CR 701.15b) is a combat check of its own beside the
    // requirement; it never uses the effect's goad marker.
    let row = layout::compile(&stat, &Subtypes::default()).expect("a static goad compiles");
    assert_eq!(row.combat.len(), 1);
    assert_eq!(row.combat[0].kind, gx_prog::combat::Kind::GoadedBySource);
}
