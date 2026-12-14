//! End-to-end lowering and compilation of look-take, reveal-until and
//! search-reveal chains (`gx_front::lower` -> `gx_compile::layout`, CR 701.20a,
//! 701.20e, 401.4).
//!
//! All samples are hand-written JSON literals in the parser's shape: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{compile, types};
use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::filter::{Candidate, Filter as ProgFilter, FilterCx};

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const HAND: &str = r#"{"OwnersHand":{"counters":[],"states":[]}}"#;
const BF_TAPPED: &str = r#"{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":true},"controller":{"Player":{"kind":"AbilityController"}}}}"#;

fn json(s: &str) -> Value {
    json::parse(s.as_bytes()).expect("sample JSON parses")
}

fn sorcery_face(instructions: &str) -> FaceRec {
    let card = json(&format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{{"Generic": 2}}],
                "color_indicator": []
            }},
            "abilities": [{{
                "kind": "Spell",
                "args": {{
                    "announcement": {{"modes": null, "targets": []}},
                    "body": {{"instructions": [{instructions}]}}
                }}
            }}]
        }}"#
    ));
    FaceRec {
        oracle_id: "test-compile-look".into(),
        face_index: 0,
        name: "Standin Spell".into(),
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        printed_pt: "NotCreature".into(),
        meld: None,
        pool: true,
        card,
    }
}

/// CR 701.20e, 701.20a, 401.4: a lowered `LookTake` chain compiles.
#[test]
fn lowered_look_take_compiles() {
    let ins = format!(
        r#"{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"LookAt","args":{{
            "player":{YOU},
            "objects":{{"kind":"Take","args":{{
                "count":{{"kind":"Constant","args":6}},
                "from":"Top",
                "objects":{{"kind":"Zone","args":{{
                    "filter":{{"kind":"Any"}},
                    "kind":"Card",
                    "scope":{{"Players":{{"players":{{"kind":"One","args":{YOU}}},"zone":"Library"}}}}
                }}}}
            }}}}
        }}}}}}}},
        {{"kind":"Effect","args":{{"result":1,"operation":{{"kind":"ChooseObjects","args":{{
            "player":{YOU},
            "count":{{"UpTo":{{"kind":"Constant","args":1}}}},
            "constraints":[{{"CanMoveTo":{{"destination":{HAND}}}}}],
            "objects":{{"kind":"Matching","args":{{
                "filter":{{"kind":"CardType","args":"Artifact"}},
                "objects":{{"kind":"InZone","args":{{"objects":{{"kind":"Observed","args":0}},"zone":"Library"}}}}
            }}}}
        }}}}}}}},
        {{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Reveal","args":{{
            "objects":{{"kind":"Selected","args":1}}
        }}}}}}}},
        {{"kind":"Effect","args":{{"result":2,"operation":{{"kind":"Move","args":{{
            "destination":{HAND},
            "objects":{{"kind":"Selected","args":1}},
            "qualifiers":[]
        }}}}}}}},
        {{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"ReorderLibrary","args":{{
            "chooser":{YOU},
            "end":"Bottom",
            "library_owner":{YOU},
            "order":"Random",
            "objects":{{"kind":"InZone","args":{{
                "zone":"Library",
                "objects":{{"kind":"Difference","args":{{
                    "objects":{{"kind":"Observed","args":0}},
                    "excluding":{{"kind":"Union","args":[{{"kind":"Transition","args":{{"phase":"Before","result":2}}}}]}}
                }}}}
            }}}}
        }}}}}}}}"#
    );
    let card = lower::lower(&sorcery_face(&ins)).expect("look-take lowers");
    let row = compile(&card, &Subtypes::default()).expect("look-take compiles");
    assert!(!row.ops.is_empty());
}

/// CR 701.20a, 401.4: a lowered `RevealUntil` chain compiles.
#[test]
fn lowered_reveal_until_compiles() {
    let ins = format!(
        r#"{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"RevealUntil","args":{{
            "at_most":null,
            "count":{{"kind":"Constant","args":1}},
            "filter":{{"kind":"CardType","args":"Land"}},
            "library":{YOU}
        }}}}}}}},
        {{"kind":"Effect","args":{{"result":1,"operation":{{"kind":"Move","args":{{
            "destination":{BF_TAPPED},
            "objects":{{"kind":"Matching","args":{{"filter":{{"kind":"CardType","args":"Land"}},"objects":{{"kind":"Observed","args":0}}}}}},
            "qualifiers":[]
        }}}}}}}},
        {{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"ReorderLibrary","args":{{
            "chooser":{YOU},
            "end":"Bottom",
            "library_owner":{YOU},
            "order":"Random",
            "objects":{{"kind":"InZone","args":{{
                "zone":"Library",
                "objects":{{"kind":"Difference","args":{{
                    "objects":{{"kind":"Observed","args":0}},
                    "excluding":{{"kind":"Union","args":[{{"kind":"Transition","args":{{"phase":"Before","result":1}}}}]}}
                }}}}
            }}}}
        }}}}}}}}"#
    );
    let card = lower::lower(&sorcery_face(&ins)).expect("reveal-until lowers");
    let row = compile(&card, &Subtypes::default()).expect("reveal-until compiles");
    assert!(!row.ops.is_empty());
}

/// CR 701.20a, 702.29e: a lowered landcycling `Search` + `RevealFound` chain compiles.
#[test]
fn lowered_landcycling_search_reveal_compiles() {
    let card = json(&format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Scout"],
                "mana_cost": [{{"Generic": 3}}],
                "power_toughness": [2, 2],
                "color_indicator": []
            }},
            "abilities": [{{
                "kind": "Scoped",
                "args": {{
                    "condition": null,
                    "zones": ["Hand"],
                    "ability": {{
                        "kind": "Activated",
                        "args": {{
                            "origin": {{"Cycling": {{"search": {{"kind": "Subtype", "args": "Plains"}}}}}},
                            "cost": {{"parts": [
                                {{"Mana": [{{"Generic": 2}}]}},
                                {{"Discard": {{"count": {{"kind": "Constant", "args": 1}}, "filter": {{"kind": "SameObject", "args": {{"kind": "Source"}}}}, "random": false}}}}
                            ]}},
                            "limits": {{"activators": null, "condition": null, "keyword": null, "modifiers": [], "once": false, "once_each_turn": false, "sorcery": false}},
                            "announcement": {{"modes": null, "targets": []}},
                            "body": {{"instructions": [
                                {{"kind": "Effect", "args": {{"result": 0, "operation": {{"kind": "Search", "args": {{
                                    "also": [],
                                    "choices": [{{"constraints": [], "count": {{"UpTo": {{"kind": "Constant", "args": 1}}}}, "filter": {{"kind": "Subtype", "args": "Plains"}}}}],
                                    "either": false,
                                    "library_owner": {YOU},
                                    "outside": false,
                                    "searcher": {YOU},
                                    "top": null
                                }}}}}}}},
                                {{"kind": "Effect", "args": {{"result": 4294967295, "operation": {{"kind": "Reveal", "args": {{"objects": {{"kind": "Selected", "args": 0}}}}}}}}}},
                                {{"kind": "Effect", "args": {{"result": 4294967294, "operation": {{"kind": "Move", "args": {{"destination": {HAND}, "objects": {{"kind": "Selected", "args": 0}}, "qualifiers": []}}}}}}}},
                                {{"kind": "Effect", "args": {{"result": 4294967293, "operation": {{"kind": "Shuffle", "args": {{"excluding": null, "players": {{"kind": "One", "args": {YOU}}}}}}}}}}}
                            ]}}
                        }}
                    }}
                }}
            }}]
        }}"#
    ));
    let face = FaceRec {
        oracle_id: "test-compile-landcycling".into(),
        face_index: 0,
        name: "Standin Cycler".into(),
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        printed_pt: "Known".into(),
        meld: None,
        pool: true,
        card,
    };
    let card = lower::lower(&face).expect("landcycling lowers");
    let row = compile(&card, &Subtypes::default()).expect("landcycling compiles");
    assert_eq!(row.abilities.len(), 1);
}

/// CR 701.20a: `[GainLife(0), Search(1), Reveal(Selected(1))]` lowers to
/// `RevealFound(0)` and compiles cleanly.
#[test]
fn lowered_gain_life_then_search_reveal_compiles() {
    let ins = format!(
        r#"{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"GainLife","args":{{"players":{{"kind":"One","args":{YOU}}},"amount":{{"kind":"Constant","args":2}}}}}}}}}},
        {{"kind":"Effect","args":{{"result":1,"operation":{{"kind":"Search","args":{{"also":[],"choices":[{{"constraints":[],"count":{{"UpTo":{{"kind":"Constant","args":1}}}},"filter":{{"kind":"Subtype","args":"Plains"}}}}],"either":false,"library_owner":{YOU},"outside":false,"searcher":{YOU},"top":null}}}}}}}},
        {{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Reveal","args":{{"objects":{{"kind":"Selected","args":1}}}}}}}}}}"#
    );
    let card = lower::lower(&sorcery_face(&ins)).expect("gain + search + reveal lowers");
    let row = compile(&card, &Subtypes::default()).expect("gain + search + reveal compiles");
    assert!(!row.ops.is_empty());
}

/// CR 304.4, 307.4, 110.4a: `LookTake` with `CanMoveTo(Battlefield)` and a
/// non-type filter (`ManaValue <= 3`) compiles cleanly and its decoded filter
/// rejects instant and sorcery cards while accepting permanent cards.
#[test]
fn lowered_look_take_can_move_battlefield_rejects_instants_and_sorceries() {
    let ins = format!(
        r#"{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"LookAt","args":{{
            "player":{YOU},
            "objects":{{"kind":"Take","args":{{
                "count":{{"kind":"Constant","args":4}},
                "from":"Top",
                "objects":{{"kind":"Zone","args":{{
                    "filter":{{"kind":"Any"}},
                    "kind":"Card",
                    "scope":{{"Players":{{"players":{{"kind":"One","args":{YOU}}},"zone":"Library"}}}}
                }}}}
            }}}}
        }}}}}}}},
        {{"kind":"Effect","args":{{"result":1,"operation":{{"kind":"ChooseObjects","args":{{
            "player":{YOU},
            "count":{{"UpTo":{{"kind":"Constant","args":1}}}},
            "constraints":[{{"CanMoveTo":{{"destination":{BF_TAPPED}}}}}],
            "objects":{{"kind":"Matching","args":{{
                "filter":{{"kind":"Property","args":{{"property":"ManaValue","test":{{"kind":"Compare","args":{{"comparison":"LessOrEqual","value":{{"kind":"Constant","args":3}}}}}}}}}},
                "objects":{{"kind":"InZone","args":{{"objects":{{"kind":"Observed","args":0}},"zone":"Library"}}}}
            }}}}
        }}}}}}}},
        {{"kind":"Effect","args":{{"result":2,"operation":{{"kind":"Move","args":{{
            "destination":{BF_TAPPED},
            "objects":{{"kind":"Selected","args":1}},
            "qualifiers":[]
        }}}}}}}},
        {{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"ReorderLibrary","args":{{
            "chooser":{YOU},
            "end":"Bottom",
            "library_owner":{YOU},
            "order":"Random",
            "objects":{{"kind":"InZone","args":{{
                "zone":"Library",
                "objects":{{"kind":"Difference","args":{{
                    "objects":{{"kind":"Observed","args":0}},
                    "excluding":{{"kind":"Union","args":[{{"kind":"Transition","args":{{"phase":"Before","result":2}}}}]}}
                }}}}
            }}}}
        }}}}}}}}"#
    );
    let card = lower::lower(&sorcery_face(&ins)).expect("can-move bf lowers");
    let row = compile(&card, &Subtypes::default()).expect("can-move bf compiles");
    let pf = ProgFilter::decode(&row.words).expect("compiled look filter decodes");
    let cx = FilterCx::default();
    let cand = |ty: u16, mv: u8| Candidate {
        sig: u128::from(ty),
        mana_value: mv,
        ..Candidate::default()
    };
    for perm in [
        types::ARTIFACT,
        types::BATTLE,
        types::CREATURE,
        types::ENCHANTMENT,
        types::LAND,
        types::PLANESWALKER,
    ] {
        assert!(
            gx_prog::filter::test(&pf, &cand(perm, 2), &cx),
            "permanent type {perm:#x} with mv 2 should match"
        );
    }
    assert!(!gx_prog::filter::test(&pf, &cand(types::CREATURE, 4), &cx));
    assert!(!gx_prog::filter::test(&pf, &cand(types::INSTANT, 2), &cx));
    assert!(!gx_prog::filter::test(&pf, &cand(types::SORCERY, 2), &cx));
}
