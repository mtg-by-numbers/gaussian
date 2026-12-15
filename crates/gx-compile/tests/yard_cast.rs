//! A card whose own static grants a cast from its owner's graveyard while
//! they control a permanent with a subtype (CR 601.3, 113.6) lowers to
//! `Ability::Casting(Casting::FromGraveyardWhileControl(<subtype>))` and
//! compiles to one casting record at the subtype's program id + 1, which the
//! engine reads as a graveyard permission (`Casting::yard`). The sample is
//! hand-written JSON in the parser's shape: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;

/// The subtype the permission names: invented, never a card's own.
const SUB: &str = "Snark";

fn json(s: &str) -> Value {
    json::parse(s.as_bytes()).expect("sample JSON parses")
}

fn face() -> FaceRec {
    let card = json(&format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{{"Generic": 1}}],
                "power_toughness": [2, 1],
                "color_indicator": []
            }},
            "abilities": [{{
                "kind": "Scoped",
                "args": {{
                    "zones": ["Graveyard"],
                    "condition": {{"kind": "Compare", "args": {{
                        "left": {{"kind": "CountObjects", "args": {{"kind": "Zone", "args": {{
                            "scope": {{"Players": {{
                                "zone": "Battlefield",
                                "players": {{"kind": "One", "args": {{"kind": "AbilityController"}}}}
                            }}}},
                            "kind": "Permanent",
                            "filter": {{"kind": "Subtype", "args": "{SUB}"}}
                        }}}}}},
                        "test": {{"kind": "Compare", "args": {{
                            "comparison": "GreaterOrEqual",
                            "value": {{"kind": "Constant", "args": 1}}
                        }}}}
                    }}}},
                    "ability": {{"kind": "Static", "args": {{
                        "kind": "Ordinary",
                        "affected": {{"Players": {{"kind": "One", "args": {{"kind": "AbilityController"}}}}}},
                        "changes": [{{"kind": "PlayerRule", "args": {{"PlayPermission": {{
                            "action": "CastSpell",
                            "cards": {{"kind": "One", "args": {{"kind": "Source"}}}},
                            "filter": {{"kind": "Any"}},
                            "origins": ["Graveyard"]
                        }}}}}}]
                    }}}}
                }}
            }}]
        }}"#
    ));
    FaceRec {
        oracle_id: "test-compile-yard-cast".into(),
        face_index: 0,
        name: "Standin Revenant".into(),
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        printed_pt: "Known".into(),
        meld: None,
        pool: true,
        card,
    }
}

/// CR 601.3, 113.6: the lowered card compiles to one record whose
/// `yard_subtype` is the subtype's id + 1, so 0 keeps naming no permission.
#[test]
fn the_graveyard_permission_is_one_record_naming_its_subtype() {
    let card = lower::lower(&face()).expect("the permission lowers");
    let st = Subtypes::default();
    let row = compile(&card, &st).expect("the permission compiles");
    assert_eq!(row.casting.records.len(), 1);
    let record = row.casting.records[0];
    assert!(record.yard(), "not a graveyard permission: {record:?}");
    assert_eq!(
        record.yard_subtype,
        st.id(SUB).expect("the subtype has an id") + 1
    );
    assert!(
        !record.flashback(),
        "it is not exiled when it leaves: {record:?}"
    );
}
