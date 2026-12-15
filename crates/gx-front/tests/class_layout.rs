//! `Layout::class` lowering (CR 717.1, 717.2a): Class layout and per-level
//! cost/ability ranges ride beside the card in `Lowered`.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::{Ability, Step, TriggerEvent};
use gx_front::ir::card::Layout;
use gx_front::ir::cost::ManaCost;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{PlayerRef, PlayerSet};
use gx_front::ir::value::Value as Num;
use gx_front::json::{self, Value};
use gx_front::lower::{self, ClassLevel};
use gx_front::ogram::FaceRec;

/// Minimal schema matching `schema-239.json` for Class faces, triggers,
/// static abilities and costs.
fn mini_schema() -> Value {
    json::parse(
        br#"{
            "schema": {
                "types": {
                    "Ability": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["WithPresentation", {"Named": [
                                    ["label", {"Option": {"Named": "String"}}],
                                    ["reminder", {"Named": "bool"}],
                                    ["ability", {"Named": "Ability"}]
                                ]}],
                                ["Class", {"Named": [
                                    ["levels", {"Vec": {"Named": "ClassLevel"}}]
                                ]}],
                                ["Triggered", {"Named": [
                                    ["event", {"Named": "EventSpec"}],
                                    ["body", {"Named": "Program"}]
                                ]}],
                                ["Keyword", {"Tuple": [{"Named": "Keyword"}]}]
                            ]
                        }
                    },
                    "ClassLevel": {
                        "Struct": {"Named": [
                            ["cost", {"Named": "Cost"}],
                            ["abilities", {"Vec": {"Named": "Ability"}}]
                        ]}
                    },
                    "Cost": {
                        "Struct": {"Named": [["parts", {"Vec": {"Named": "CostPart"}}]]}
                    },
                    "CostPart": {
                        "Enum": {
                            "adjacent": false,
                            "variants": [
                                ["Mana", {"Tuple": [{"Vec": {"Named": "ManaSymbol"}}]}],
                                ["TapSymbol", "Unit"],
                                ["Life", {"Tuple": [{"Named": "Expr"}]}]
                            ]
                        }
                    },
                    "ManaSymbol": {
                        "Enum": {
                            "adjacent": false,
                            "variants": [
                                ["Generic", {"Tuple": [{"Named": "u32"}]}],
                                ["Color", {"Tuple": [{"Named": "ManaColor"}]}]
                            ]
                        }
                    },
                    "Keyword": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [["Flash", "Unit"]]
                        }
                    },
                    "EventSpec": {
                        "Enum": {
                            "adjacent": false,
                            "variants": [
                                ["Turn", {"Named": [
                                    ["point", {"Named": "TurnPoint"}],
                                    ["players", {"Named": "PlayerSet"}]
                                ]}],
                                ["ClassLevel", {"Named": [
                                    ["objects", {"Named": "ObjectFilter"}],
                                    ["level", {"Named": "Expr"}]
                                ]}]
                            ]
                        }
                    },
                    "TurnPoint": {
                        "Enum": {
                            "adjacent": false,
                            "variants": [
                                ["UpkeepBegins", "Unit"],
                                ["EndStepBegins", "Unit"]
                            ]
                        }
                    },
                    "ObjectFilter": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["SameObject", {"Tuple": [{"Named": "ObjectRef"}]}]
                            ]
                        }
                    },
                    "ObjectRef": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [["Source", "Unit"]]
                        }
                    },
                    "PlayerSet": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["One", {"Tuple": [{"Named": "PlayerRef"}]}]
                            ]
                        }
                    },
                    "PlayerRef": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [["AbilityController", "Unit"]]
                        }
                    },
                    "Program": {
                        "Struct": {"Named": [
                            ["instructions", {"Vec": {"Named": "Instruction"}}]
                        ]}
                    },
                    "Instruction": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["Effect", {"Named": [["operation", {"Named": "Operation"}]]}]
                            ]
                        }
                    },
                    "Operation": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["GainLife", {"Named": [
                                    ["players", {"Named": "PlayerSet"}],
                                    ["amount", {"Named": "Expr"}]
                                ]}],
                                ["Draw", {"Named": [
                                    ["players", {"Named": "PlayerSet"}],
                                    ["amount", {"Named": "Expr"}]
                                ]}]
                            ]
                        }
                    },
                    "Expr": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [["Constant", {"Tuple": [{"Named": "i32"}]}]]
                        }
                    }
                }
            }
        }"#,
    )
    .expect("schema parses")
}

fn face(layout: &str, card_json: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000717".into(),
        name: "Stub Class".into(),
        pool: true,
        layout: layout.into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Absent".into(),
        meld: None,
        card: json::parse(card_json.as_bytes()).expect("card json parses"),
    }
}

fn upkeep_gain(n: i32) -> String {
    format!(
        r#"{{
            "kind": "Triggered",
            "args": {{
                "event": {{"Turn": {{
                    "point": "UpkeepBegins",
                    "players": {{"kind": "One", "args": {{"kind": "AbilityController"}}}}
                }}}},
                "body": {{"instructions": [{{
                    "kind": "Effect",
                    "args": {{"operation": {{
                        "kind": "GainLife",
                        "args": {{
                            "players": {{"kind": "One", "args": {{"kind": "AbilityController"}}}},
                            "amount": {{"kind": "Constant", "args": {n}}}
                        }}
                    }}}}
                }}]}}
            }}
        }}"#
    )
}

fn end_step_draw(n: i32) -> String {
    format!(
        r#"{{
            "kind": "Triggered",
            "args": {{
                "event": {{"Turn": {{
                    "point": "EndStepBegins",
                    "players": {{"kind": "One", "args": {{"kind": "AbilityController"}}}}
                }}}},
                "body": {{"instructions": [{{
                    "kind": "Effect",
                    "args": {{"operation": {{
                        "kind": "Draw",
                        "args": {{
                            "players": {{"kind": "One", "args": {{"kind": "AbilityController"}}}},
                            "amount": {{"kind": "Constant", "args": {n}}}
                        }}
                    }}}}
                }}]}}
            }}
        }}"#
    )
}

fn class_card(level1: &str, levels: &str, wrapped: bool) -> String {
    let class_node = format!(r#"{{"kind": "Class", "args": {{"levels": [{levels}]}}}}"#);
    let node = if wrapped {
        format!(
            r#"{{"kind": "WithPresentation", "args": {{"label": null, "reminder": true, "ability": {class_node}}}}}"#
        )
    } else {
        class_node
    };
    format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": ["Class"],
                "mana_cost": [{{"Color": "White"}}]
            }},
            "abilities": [{level1}, {node}]
        }}"#
    )
}

#[test]
fn class_face_flattens_abilities_and_records_level_ranges() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");

    // Level 1: upkeep gain 1 life.
    // Level 2 ({1}{W}): end step draw 1.
    // Level 3 ({3}{W}): upkeep gain 3 life.
    let levels = format!(
        r#"
        {{
            "cost": {{"parts": [{{"Mana": [{{"Generic": 1}}, {{"Color": "White"}}]}}]}},
            "abilities": [{}]
        }},
        {{
            "cost": {{"parts": [{{"Mana": [{{"Generic": 3}}, {{"Color": "White"}}]}}]}},
            "abilities": [{}]
        }}
        "#,
        end_step_draw(1),
        upkeep_gain(3),
    );
    for wrapped in [true, false] {
        let f = face("class", &class_card(&upkeep_gain(1), &levels, wrapped));
        let lowered = lower::judge(&schema, &f).expect("class face lowers");
        assert_eq!(lowered.layout, Layout::Class);
        assert_eq!(
            lowered.levels,
            vec![
                ClassLevel {
                    cost: ManaCost {
                        pips: [1, 0, 0, 0, 0, 0],
                        generic: 1,
                        ..ManaCost::default()
                    },
                    first: 1,
                },
                ClassLevel {
                    cost: ManaCost {
                        pips: [1, 0, 0, 0, 0, 0],
                        generic: 3,
                        ..ManaCost::default()
                    },
                    first: 2,
                },
            ]
        );
        assert_eq!(lowered.card.abilities.len(), 3);
        let you = PlayerSet::One(PlayerRef::You);
        match &lowered.card.abilities[0] {
            Ability::Triggered { event, body, .. } => {
                assert_eq!(
                    event,
                    &TriggerEvent::Step {
                        step: Step::Upkeep,
                        players: you,
                    }
                );
                assert_eq!(body.effects, vec![Effect::GainLife(you, Num::Fixed(1))]);
            }
            other => panic!("level 1 ability: {other:?}"),
        }
        match &lowered.card.abilities[1] {
            Ability::Triggered { event, body, .. } => {
                assert_eq!(
                    event,
                    &TriggerEvent::Step {
                        step: Step::End,
                        players: you,
                    }
                );
                assert_eq!(body.effects, vec![Effect::Draw(you, Num::Fixed(1))]);
            }
            other => panic!("level 2 ability: {other:?}"),
        }
        match &lowered.card.abilities[2] {
            Ability::Triggered { event, body, .. } => {
                assert_eq!(
                    event,
                    &TriggerEvent::Step {
                        step: Step::Upkeep,
                        players: you,
                    }
                );
                assert_eq!(body.effects, vec![Effect::GainLife(you, Num::Fixed(3))]);
            }
            other => panic!("level 3 ability: {other:?}"),
        }
        assert_eq!(lower::lower(&f).expect("lower() matches"), lowered.card);
    }
}

#[test]
fn class_level_trigger_event_lowers_in_its_level() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");

    let on_level_2 = r#"{
        "kind": "Triggered",
        "args": {
            "event": {"ClassLevel": {
                "objects": {"kind": "SameObject", "args": {"kind": "Source"}},
                "level": {"kind": "Constant", "args": 2}
            }},
            "body": {"instructions": [{
                "kind": "Effect",
                "args": {"operation": {
                    "kind": "Draw",
                    "args": {
                        "players": {"kind": "One", "args": {"kind": "AbilityController"}},
                        "amount": {"kind": "Constant", "args": 1}
                    }
                }}
            }]}
        }
    }"#;
    let levels = format!(
        r#"
        {{
            "cost": {{"parts": [{{"Mana": [{{"Generic": 1}}, {{"Color": "Blue"}}]}}]}},
            "abilities": [{on_level_2}]
        }}
        "#
    );
    let f = face("class", &class_card(&upkeep_gain(1), &levels, true));
    let lowered = lower::judge(&schema, &f).expect("a level trigger lowers (CR 717.2a)");
    assert!(matches!(
        &lowered.card.abilities[1],
        Ability::Triggered {
            event: TriggerEvent::ClassLevel { level: 2, .. },
            ..
        }
    ));
    assert_eq!(lower::lower(&f).expect("lower() matches"), lowered.card);

    // Only a constant level 2 or 3 on the Class itself lowers.
    for bad in [
        on_level_2.replace(r#""args": 2"#, r#""args": 4"#),
        on_level_2.replace(r#""kind": "Source""#, r#""kind": "Target""#),
    ] {
        let f = face(
            "class",
            &class_card(&upkeep_gain(1), &levels.replace(on_level_2, &bad), true),
        );
        assert!(
            lower::lower(&f).is_err(),
            "a mis-shaped level trigger refuses"
        );
    }
}

#[test]
fn non_mana_class_level_cost_refuses_with_engine_class_cost() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");

    for bad_cost in [
        r#"{"parts": ["TapSymbol"]}"#,
        r#"{"parts": [{"Mana": [{"Generic": 1}]}, "TapSymbol"]}"#,
        r#"{"parts": [{"Life": {"kind": "Constant", "args": 2}}]}"#,
        r#"{"parts": []}"#,
    ] {
        let levels = format!(
            r#"
            {{
                "cost": {bad_cost},
                "abilities": [{}]
            }}
            "#,
            end_step_draw(1)
        );
        let f = face("class", &class_card(&upkeep_gain(1), &levels, true));
        assert_eq!(
            lower::judge(&schema, &f).unwrap_err(),
            vec!["engine:class cost".to_owned()],
            "bad cost: {bad_cost}"
        );
    }
}

#[test]
fn other_layouts_and_malformed_class_faces_still_refuse() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");

    let plain_enchantment = format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{{"Color": "White"}}]
            }},
            "abilities": [{}]
        }}"#,
        upkeep_gain(1)
    );
    for layout in ["case", "transform", "adventure", "split"] {
        let f = face(layout, &plain_enchantment);
        assert_eq!(
            lower::judge(&schema, &f).unwrap_err(),
            vec![format!("Layout::{layout}")]
        );
    }

    // `layout: "class"` without a Class node refuses as Layout::class.
    let no_class_node = face("class", &plain_enchantment);
    assert_eq!(
        lower::judge(&schema, &no_class_node).unwrap_err(),
        vec!["Layout::class".to_owned()]
    );

    // `layout: "class"` on a non-Enchantment refuses as Layout::class.
    let artifact_class = format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Artifact"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{{"Generic": 2}}]
            }},
            "abilities": [
                {{"kind": "Class", "args": {{"levels": [
                    {{"cost": {{"parts": [{{"Mana": [{{"Generic": 1}}]}}]}}, "abilities": [{}]}}
                ]}}}}
            ]
        }}"#,
        end_step_draw(1)
    );
    assert_eq!(
        lower::judge(&schema, &face("class", &artifact_class)).unwrap_err(),
        vec!["Layout::class".to_owned()]
    );

    // `layout: "class"` with two Class nodes refuses as Layout::class.
    let one_node = format!(
        r#"{{"kind": "Class", "args": {{"levels": [
            {{"cost": {{"parts": [{{"Mana": [{{"Generic": 1}}]}}]}}, "abilities": [{}]}}
        ]}}}}"#,
        end_step_draw(1)
    );
    let two_nodes = format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": ["Class"],
                "mana_cost": [{{"Color": "White"}}]
            }},
            "abilities": [{one_node}, {one_node}]
        }}"#
    );
    assert_eq!(
        lower::judge(&schema, &face("class", &two_nodes)).unwrap_err(),
        vec!["Layout::class".to_owned()]
    );
}

#[test]
fn normal_card_keeps_normal_layout_and_empty_levels() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");

    let normal_json = format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{{"Color": "White"}}]
            }},
            "abilities": [{}]
        }}"#,
        upkeep_gain(1)
    );
    let f = face("normal", &normal_json);
    let lowered = lower::judge(&schema, &f).expect("normal face lowers");
    assert_eq!(lowered.oracle_id, f.oracle_id);
    assert_eq!(lowered.name, f.name);
    assert_eq!(lowered.layout, Layout::Normal);
    assert!(lowered.levels.is_empty());
    assert_eq!(lowered.card, lower::lower(&f).expect("lower"));
    assert_eq!(lowered.card.abilities.len(), 1);
}

#[test]
fn multi_ability_levels_record_exact_ranges_and_normal_layout_refuses_class_node() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");

    // 2 abilities at level 1, 2 at level 2, 1 at level 3 -> first indices 2 and 4.
    let card_json = format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": ["Class"],
                "mana_cost": [{{"Color": "White"}}]
            }},
            "abilities": [
                {},
                {},
                {{"kind": "Class", "args": {{"levels": [
                    {{"cost": {{"parts": [{{"Mana": [{{"Generic": 1}}]}}]}}, "abilities": [{}, {}]}},
                    {{"cost": {{"parts": [{{"Mana": [{{"Generic": 2}}]}}]}}, "abilities": [{}]}}
                ]}}}}
            ]
        }}"#,
        upkeep_gain(1),
        end_step_draw(1),
        upkeep_gain(2),
        end_step_draw(2),
        upkeep_gain(3),
    );
    let f = face("class", &card_json);
    let lowered = lower::judge(&schema, &f).expect("multi-ability class lowers");
    assert_eq!(lowered.layout, Layout::Class);
    assert_eq!(lowered.card.abilities.len(), 5);
    assert_eq!(lowered.levels.len(), 2);
    assert_eq!(lowered.levels[0].first, 2);
    assert_eq!(lowered.levels[1].first, 4);

    // Same JSON with layout "normal" refuses the Class node.
    let normal_with_class = face("normal", &card_json);
    assert_eq!(
        lower::judge(&schema, &normal_with_class).unwrap_err(),
        vec!["Ability::Class".to_owned()]
    );
}

/// A real Class face of the pinned release lowers, and its level trigger sits
/// in its own level's ability list (CR 717.2a, 603.2). Prints counts only.
#[test]
fn real_class_faces_lower_with_level_triggers() {
    let Some(dir) = gx_front::ogram::default_dir() else {
        println!("class_layout: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let rel = gx_front::ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema types");
    let (mut class, mut lowered, mut checked) = (0usize, 0usize, 0usize);
    let mut seen = false;
    rel.faces(|f, _| {
        if f.layout != "class" {
            return;
        }
        class += 1;
        let Ok(l) = lower::judge(&schema, f) else {
            return;
        };
        lowered += 1;
        // Level N's abilities run from `levels[N-2].first` to the next bar.
        let end = |k: usize| {
            l.levels
                .get(k + 1)
                .map_or(l.card.abilities.len(), |b| usize::from(b.first))
        };
        for (k, lv) in l.levels.iter().enumerate() {
            let want = u8::try_from(k + 2).expect("level");
            for ab in &l.card.abilities[usize::from(lv.first)..end(k)] {
                if let Ability::Triggered {
                    event: TriggerEvent::ClassLevel { level, .. },
                    ..
                } = ab
                {
                    assert_eq!(*level, want, "a level trigger sits in its own level");
                    checked += 1;
                    seen = true;
                }
            }
        }
    })
    .expect("the faces decode");
    println!("class_layout: class faces={class} lowered={lowered} level triggers={checked}");
    assert!(
        lowered > 0 && seen,
        "a real Class face with a level trigger lowers"
    );
}
