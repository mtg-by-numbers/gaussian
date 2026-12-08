//! Landwalk variants and granted landwalk (CR 702.14a, 702.14b, 613.1f):
//! printed non-basic landwalk forms (nonbasic, legendary, snow, desert, snow
//! forest, snow swamp, artifact) and layer-6 grants (static and effect) lower
//! to `Keyword::Landwalk`; dynamic/chosen landwalk still refuses
//! `engine:landwalk variant`.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::change::Change;
use gx_front::ir::effect::Effect;
use gx_front::ir::keyword::Keyword;
use gx_front::json::{Value, parse};
use gx_front::lower::{self, index::Index, mech};
use gx_front::ogram;

const STATIC_ISLANDWALK_LORD: &str = "cc7f290f-ca00-4285-9bdb-4b4402444f30";
const EFFECT_FORESTWALK_GRANT: &str = "0bb860c5-41af-494e-9b0f-d05d6fa8255c";
const EFFECT_ISLANDWALK_SELF: &str = "b301b371-e99e-43cc-af7f-dbd7b2abe5f8";
const PRINTED_NONBASIC_LANDWALK: &str = "7cf59255-0ad7-4ca8-bc95-f3a8cc2643d5";
const PRINTED_LEGENDARY_LANDWALK: &str = "12acd466-deb9-4e68-b75b-aed86680b917";
const PRINTED_SNOW_FORESTWALK: &str = "0464176d-75d2-403a-aa9d-40e85f106d01";
const PRINTED_SNOW_SWAMPWALK: &str = "70b69803-1870-4441-954b-dba5b433fcb2";
const STATIC_ARTIFACT_LANDWALK: &str = "41074ef0-8686-41b5-9b99-7103192da915";
const STATIC_NONBASIC_LANDWALK: &str = "634d5009-cbf3-44cb-8c15-7057f501a210";

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn nonbasic_and_granted_landwalk_real_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("landwalk_variants: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    for id in [
        STATIC_ISLANDWALK_LORD,
        EFFECT_FORESTWALK_GRANT,
        EFFECT_ISLANDWALK_SELF,
        PRINTED_NONBASIC_LANDWALK,
        PRINTED_LEGENDARY_LANDWALK,
        PRINTED_SNOW_FORESTWALK,
        PRINTED_SNOW_SWAMPWALK,
        STATIC_ARTIFACT_LANDWALK,
        STATIC_NONBASIC_LANDWALK,
    ] {
        assert!(
            ix.lower_one(id).expect("index lookup").is_some(),
            "card {id} should lower"
        );
    }
}

#[test]
fn printed_landwalk_variants_lower_to_expected_codes() {
    let cases = [
        (r#"{"kind":"Subtype","args":"Plains"}"#, 1u8 << 0),
        (r#"{"kind":"Subtype","args":"Island"}"#, 1u8 << 1),
        (r#"{"kind":"Subtype","args":"Swamp"}"#, 1u8 << 2),
        (r#"{"kind":"Subtype","args":"Mountain"}"#, 1u8 << 3),
        (r#"{"kind":"Subtype","args":"Forest"}"#, 1u8 << 4),
        (
            r#"{"kind":"Not","args":{"kind":"Supertype","args":"Basic"}}"#,
            1u8 << 5,
        ),
        (r#"{"kind":"Supertype","args":"Legendary"}"#, 2u8 << 5),
        (r#"{"kind":"Supertype","args":"Snow"}"#, 3u8 << 5),
        (r#"{"kind":"Subtype","args":"Desert"}"#, 4u8 << 5),
        (
            r#"{"kind":"AllOf","args":[{"kind":"Subtype","args":"Forest"},{"kind":"Supertype","args":"Snow"}]}"#,
            5u8 << 5,
        ),
        (
            r#"{"kind":"AllOf","args":[{"kind":"Supertype","args":"Snow"},{"kind":"Subtype","args":"Forest"}]}"#,
            5u8 << 5,
        ),
        (
            r#"{"kind":"AllOf","args":[{"kind":"Supertype","args":"Snow"},{"kind":"Subtype","args":"Swamp"}]}"#,
            6u8 << 5,
        ),
        (r#"{"kind":"CardType","args":"Artifact"}"#, 7u8 << 5),
    ];
    for (filter_json, expected) in cases {
        let node = json(&format!(
            r#"{{"kind":"Keyword","args":{{"kind":"Landwalk","args":{filter_json}}}}}"#
        ));
        assert_eq!(
            mech::ability(&node),
            Some(Ok(Ability::Keyword(Keyword::Landwalk(expected)))),
            "filter {filter_json}"
        );
    }
    let chosen = json(
        r#"{"kind":"Keyword","args":{"kind":"Landwalk","args":{"kind":"Chosen","args":"LandType"}}}"#,
    );
    assert_eq!(
        mech::ability(&chosen),
        Some(Err("engine:landwalk variant".to_owned()))
    );
}

#[test]
fn static_and_effect_granted_landwalk_lower() {
    let static_ab = json(
        r#"{"kind":"Static","args":{
            "affected":{"Objects":{"kind":"Zone","args":{"filter":{"kind":"CardType","args":"Creature"},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}},
            "changes":[{"kind":"GrantKeyword","args":{"kind":"Landwalk","args":{"kind":"Subtype","args":"Island"}}}],
            "kind":"Ordinary"
        }}"#,
    );
    let lowered = lower::ability::ability(&static_ab).expect("static grant lowers");
    assert!(
        matches!(
            lowered,
            Ability::Static(ref s) if s.changes == [Change::GrantKeyword(Keyword::Landwalk(1 << 1))]
        ),
        "got {lowered:?}"
    );

    let effect_ab = json(
        r#"{"kind":"Spell","args":{
            "announcement":{"modes":null,"targets":[]},
            "body":{"instructions":[{"kind":"Effect","args":{"result":4294967295,"operation":{
                "kind":"CreateContinuousEffect","args":{
                    "affected":{"Objects":{"kind":"One","args":{"kind":"Source"}}},
                    "changes":[{"kind":"GrantKeyword","args":{"kind":"Landwalk","args":{"kind":"Subtype","args":"Forest"}}}],
                    "duration":"EndOfTurn","evaluation":"Snapshot","source":{"kind":"Source"}
                }
            }}}]}
        }}"#,
    );
    let lowered = lower::ability::ability(&effect_ab).expect("effect grant lowers");
    assert!(
        matches!(
            lowered,
            Ability::Spell(ref b)
                if matches!(
                    b.effects.as_slice(),
                    [Effect::Continuous(c)] if c.changes == [Change::GrantKeyword(Keyword::Landwalk(1 << 4))]
                )
        ),
        "got {lowered:?}"
    );
}
