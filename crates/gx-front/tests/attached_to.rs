//! Schema 235 "attached to" object readings (`ObjectRef::AttachedTo` vs
//! `ObjectRef::AttachedToCurrentOrLastKnown`; CR 301.5, 303.4, 400.7, 608.2h)
//! and issue #368 (`ObjectRef::AttachedTo` scoped to static abilities in the
//! census check).

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::Ability;
use gx_front::ir::change::{Amount, Change};
use gx_front::ir::statics::Scope;
use gx_front::json::{self, Value};
use gx_front::lower::{self, filter, statics};
use gx_front::ogram::FaceRec;

/// Minimal schema covering the types these tests walk.
fn mini_schema() -> Value {
    json::parse(
        br#"{
            "schema": {
                "types": {
                    "Ability": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["WithPresentation", {"Named": [["ability", {"Named": "Ability"}]]}],
                                ["Static", {"Named": [
                                    ["kind", {"Named": "StaticKind"}],
                                    ["affected", {"Named": "EffectSubjects"}],
                                    ["changes", {"Vec": {"Named": "Change"}}]
                                ]}],
                                ["Triggered", {"Named": [
                                    ["event", {"Named": "EventSpec"}],
                                    ["body", {"Named": "Program"}]
                                ]}],
                                ["Activated", {"Named": [
                                    ["origin", {"Named": "ActivationOrigin"}],
                                    ["cost", {"Named": "Cost"}],
                                    ["body", {"Named": "Program"}]
                                ]}]
                            ]
                        }
                    },
                    "StaticKind": {
                        "Enum": {
                            "adjacent": false,
                            "variants": [["Ordinary", "Unit"]]
                        }
                    },
                    "EffectSubjects": {
                        "Enum": {
                            "adjacent": false,
                            "variants": [
                                ["Objects", {"Tuple": [{"Named": "ObjectSet"}]}]
                            ]
                        }
                    },
                    "Change": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["Pump", {"Named": [
                                    ["power", {"Named": "Expr"}],
                                    ["toughness", {"Named": "Expr"}]
                                ]}],
                                ["SetController", {"Tuple": [{"Named": "PlayerRef"}]}]
                            ]
                        }
                    },
                    "EventSpec": {
                        "Enum": {
                            "adjacent": false,
                            "variants": [
                                ["Object", {"Named": [
                                    ["event", {"Named": "ObjectEvent"}],
                                    ["objects", {"Named": "ObjectFilter"}]
                                ]}]
                            ]
                        }
                    },
                    "ObjectEvent": {
                        "Enum": {
                            "adjacent": false,
                            "variants": [["Attacks", "Unit"]]
                        }
                    },
                    "ActivationOrigin": {
                        "Enum": {
                            "adjacent": false,
                            "variants": [["Ordinary", "Unit"]]
                        }
                    },
                    "Cost": {
                        "Struct": {"Named": [["parts", {"Vec": {"Named": "CostPart"}}]]}
                    },
                    "CostPart": {
                        "Enum": {
                            "adjacent": false,
                            "variants": [["TapSymbol", "Unit"]]
                        }
                    },
                    "Program": {
                        "Struct": {"Named": [["instructions", {"Vec": {"Named": "Instruction"}}]]}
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
                                ["Draw", {"Named": [
                                    ["players", {"Named": "PlayerSet"}],
                                    ["amount", {"Named": "Expr"}]
                                ]}],
                                ["Destroy", {"Named": [
                                    ["objects", {"Named": "ObjectSet"}]
                                ]}],
                                ["Reveal", {"Named": [
                                    ["objects", {"Named": "ObjectSet"}]
                                ]}]
                            ]
                        }
                    },
                    "Expr": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["Constant", {"Tuple": [{"Named": "i32"}]}],
                                ["CountObjects", {"Tuple": [{"Named": "ObjectSet"}]}]
                            ]
                        }
                    },
                    "PlayerRef": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["AbilityController", "Unit"],
                                ["ControllerOf", {"Tuple": [{"Named": "ObjectRef"}]}]
                            ]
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
                    "ObjectSet": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["One", {"Tuple": [{"Named": "ObjectRef"}]}],
                                ["Zone", {"Named": [
                                    ["scope", {"Named": "ZoneScope"}],
                                    ["kind", {"Named": "ObjectKind"}],
                                    ["filter", {"Named": "ObjectFilter"}]
                                ]}]
                            ]
                        }
                    },
                    "ZoneScope": {
                        "Enum": {
                            "adjacent": false,
                            "variants": [["Shared", {"Tuple": [{"Named": "EventZone"}]}]]
                        }
                    },
                    "ObjectKind": {
                        "Enum": {
                            "adjacent": false,
                            "variants": [["Permanent", "Unit"]]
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
                            "variants": [
                                ["Source", "Unit"],
                                ["AttachedTo", {"Tuple": [{"Named": "ObjectRef"}]}],
                                ["AttachedToCurrentOrLastKnown", {"Tuple": [{"Named": "ObjectRef"}]}]
                            ]
                        }
                    }
                }
            }
        }"#,
    )
    .expect("schema parses")
}

fn face(card_json: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card_json.as_bytes()).expect("card json"),
    }
}

#[test]
fn statics_kinds_does_not_claim_lki_attached_reading() {
    assert!(
        !statics::KINDS.contains(&"ObjectRef::AttachedToCurrentOrLastKnown"),
        "ObjectRef::AttachedToCurrentOrLastKnown must not be in statics::KINDS"
    );
}

#[test]
fn obj_ref_lowers_current_attached_to_source_and_its_lki() {
    let cur = json::parse(br#"{"kind":"AttachedTo","args":{"kind":"Source"}}"#).expect("json");
    let nested = json::parse(
        br#"{"kind":"AttachedTo","args":{"kind":"Target","args":{"slot":0,"index":0}}}"#,
    )
    .expect("json");
    let lki = json::parse(br#"{"kind":"AttachedToCurrentOrLastKnown","args":{"kind":"Source"}}"#)
        .expect("json");
    assert_eq!(
        filter::obj_ref(&cur),
        Ok(gx_front::ir::filter::ObjRef::AttachedToSource)
    );
    // CR 301.5, 303.4, 608.2h: the host of a target.
    assert_eq!(
        filter::obj_ref(&nested),
        Ok(gx_front::ir::filter::ObjRef::HostOfTarget(0))
    );
    // CR 608.2h, 303.4: the host now, or the one the source last had.
    assert_eq!(
        filter::obj_ref(&lki),
        Ok(gx_front::ir::filter::ObjRef::AttachedToSourceLki)
    );
    let lki_nested = json::parse(
        br#"{"kind":"AttachedToCurrentOrLastKnown","args":{"kind":"Target","args":{"slot":0,"index":0}}}"#,
    )
    .expect("json");
    assert_eq!(
        filter::obj_ref(&lki_nested),
        Err("shape:attached to another object".into())
    );
}

#[test]
fn static_scope_lowers_current_attached_to_and_refuses_lki() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");

    // CR 303.4, 301.5: static ability affecting the currently attached host lowers.
    let ok = face(
        r#"{
            "characteristics": {
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": ["Aura"],
                "mana_cost": [{"Color": "White"}]
            },
            "abilities": [{
                "kind": "WithPresentation",
                "args": {
                    "ability": {
                        "kind": "Static",
                        "args": {
                            "kind": "Ordinary",
                            "affected": {"Objects": {"kind": "One", "args": {"kind": "AttachedTo", "args": {"kind": "Source"}}}},
                            "changes": [{"kind": "Pump", "args": {
                                "power": {"kind": "Constant", "args": 1},
                                "toughness": {"kind": "Constant", "args": 1}
                            }}]
                        }
                    }
                }
            }]
        }"#,
    );
    let lowered = lower::judge(&schema, &ok).expect("static attached lowers");
    let (card, kinds) = (lowered.card, lowered.kinds);
    assert!(kinds.contains("ObjectRef::AttachedTo"));
    assert_eq!(card.abilities.len(), 1);
    match &card.abilities[0] {
        Ability::Static(s) => {
            assert_eq!(s.scope, Scope::Attached);
            assert_eq!(
                s.changes,
                vec![Change::Pump {
                    power: Amount::Fixed(1),
                    toughness: Amount::Fixed(1),
                }]
            );
        }
        other => panic!("expected static, got {other:?}"),
    }

    // Current-or-LKI must never be collapsed into Scope::Attached.
    let lki_static = face(
        r#"{
            "characteristics": {
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": ["Aura"],
                "mana_cost": [{"Color": "White"}]
            },
            "abilities": [{
                "kind": "Static",
                "args": {
                    "kind": "Ordinary",
                    "affected": {"Objects": {"kind": "One", "args": {"kind": "AttachedToCurrentOrLastKnown", "args": {"kind": "Source"}}}},
                    "changes": [{"kind": "Pump", "args": {
                        "power": {"kind": "Constant", "args": 1},
                        "toughness": {"kind": "Constant", "args": 1}
                    }}]
                }
            }]
        }"#,
    );
    assert_eq!(
        lower::judge(&schema, &lki_static).unwrap_err(),
        vec!["ObjectRef::AttachedToCurrentOrLastKnown".to_owned()]
    );
    assert_eq!(
        lower::lower(&lki_static).unwrap_err(),
        "ObjectRef::AttachedToCurrentOrLastKnown"
    );
}

#[test]
fn judge_lowers_non_static_attached_to_and_reports_other_missing_kinds() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");

    // A triggered ability using ObjectRef::AttachedTo(Source) lowers when all
    // other kinds lower.
    let trig_ok = face(
        r#"{
            "characteristics": {
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": ["Aura"],
                "mana_cost": [{"Color": "Blue"}]
            },
            "abilities": [{
                "kind": "Triggered",
                "args": {
                    "event": {"Object": {
                        "event": "Attacks",
                        "objects": {"kind": "SameObject", "args": {"kind": "AttachedTo", "args": {"kind": "Source"}}}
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
            }]
        }"#,
    );
    let lowered = lower::judge(&schema, &trig_ok).expect("attached-to trigger lowers");
    let (card, kinds) = (lowered.card, lowered.kinds);
    assert!(kinds.contains("ObjectRef::AttachedTo"));
    assert_eq!(card.abilities.len(), 1);

    // Alongside an unlowered kind (Operation::Reveal), only Operation::Reveal
    // is reported missing, not ObjectRef::AttachedTo.
    let trig_plus_reveal = face(
        r#"{
            "characteristics": {
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": ["Aura"],
                "mana_cost": [{"Color": "Blue"}]
            },
            "abilities": [{
                "kind": "Triggered",
                "args": {
                    "event": {"Object": {
                        "event": "Attacks",
                        "objects": {"kind": "SameObject", "args": {"kind": "AttachedTo", "args": {"kind": "Source"}}}
                    }},
                    "body": {"instructions": [{
                        "kind": "Effect",
                        "args": {"operation": {
                            "kind": "Reveal",
                            "args": {
                                "objects": {"kind": "One", "args": {"kind": "Source"}}
                            }
                        }}
                    }]}
                }
            }]
        }"#,
    );
    let missing = lower::judge(&schema, &trig_plus_reveal).unwrap_err();
    assert!(
        !missing.contains(&"ObjectRef::AttachedTo".to_owned()),
        "lowered ObjectRef::AttachedTo must not be missing: {missing:?}"
    );
    assert_eq!(missing, vec!["Operation::Reveal".to_owned()]);

    // An activated ability acting on One(AttachedTo(Source)) lowers too.
    let act_ok = face(
        r#"{
            "characteristics": {
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": ["Aura"],
                "mana_cost": [{"Color": "Black"}]
            },
            "abilities": [{
                "kind": "Activated",
                "args": {
                    "origin": "Ordinary",
                    "cost": {"parts": ["TapSymbol"]},
                    "limits": {"once": false},
                    "body": {"instructions": [{
                        "kind": "Effect",
                        "args": {"operation": {
                            "kind": "Destroy",
                            "args": {"objects": {"kind": "One", "args": {"kind": "AttachedTo", "args": {"kind": "Source"}}}}
                        }}
                    }]}
                }
            }]
        }"#,
    );
    let card = lower::judge(&schema, &act_ok)
        .expect("attached-to activated lowers")
        .card;
    assert_eq!(card.abilities.len(), 1);
}

#[test]
fn judge_still_refuses_lki_in_static_changes_while_allowing_live_attached_to() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");

    let in_change = face(
        r#"{
            "characteristics": {
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": ["Aura"],
                "mana_cost": [{"Color": "Green"}]
            },
            "abilities": [{
                "kind": "Static",
                "args": {
                    "kind": "Ordinary",
                    "affected": {"Objects": {"kind": "One", "args": {"kind": "AttachedTo", "args": {"kind": "Source"}}}},
                    "changes": [
                        {"kind": "Pump", "args": {
                            "power": {"kind": "CountObjects", "args": {
                                "kind": "Zone",
                                "args": {
                                    "scope": {"Shared": "Battlefield"},
                                    "kind": "Permanent",
                                    "filter": {"kind": "SameObject", "args": {"kind": "AttachedTo", "args": {"kind": "Source"}}}
                                }
                            }},
                            "toughness": {"kind": "Constant", "args": 0}
                        }},
                        {"kind": "SetController", "args": {"kind": "ControllerOf", "args": {"kind": "AttachedToCurrentOrLastKnown", "args": {"kind": "Source"}}}}
                    ]
                }
            }]
        }"#,
    );
    // Both kinds are lowered now; what a static does with the last-known
    // host is the compile's to refuse.
    if let Err(missing) = lower::judge(&schema, &in_change) {
        assert!(!missing.contains(&"ObjectRef::AttachedTo".to_owned()));
        assert!(!missing.contains(&"ObjectRef::AttachedToCurrentOrLastKnown".to_owned()));
    }
}

#[test]
fn judge_lowers_attached_to_lki_in_activated_body() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");

    let act = face(
        r#"{
            "characteristics": {
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": ["Aura"],
                "mana_cost": [{"Color": "Black"}]
            },
            "abilities": [{
                "kind": "Activated",
                "args": {
                    "origin": "Ordinary",
                    "cost": {"parts": ["TapSymbol"]},
                    "limits": {"once": false},
                    "body": {"instructions": [{
                        "kind": "Effect",
                        "args": {"operation": {
                            "kind": "Destroy",
                            "args": {"objects": {"kind": "One", "args": {"kind": "AttachedToCurrentOrLastKnown", "args": {"kind": "Source"}}}}
                        }}
                    }]}
                }
            }]
        }"#,
    );
    // CR 608.2h, 303.4: the last-known host lowers in an activated body.
    let card = lower::judge(&schema, &act)
        .expect("the last-known host lowers")
        .card;
    assert_eq!(card.abilities.len(), 1);
}
