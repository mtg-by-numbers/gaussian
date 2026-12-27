//! Lowering Boast activated abilities (`ActivatedKeyword::Boast`, CR 702.142a,
//! 602.5b) onto `ActCond::Boast` + `once_each_turn: true`, refusing any
//! non-standard Boast limit shape, and verifying the 15 real pool faces that
//! were refused solely by `ActivatedKeyword::Boast`. Hand-built JSON and
//! Oracle ids only: no card text.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, ActCond};
use gx_front::json::{Value as J, parse};
use gx_front::lower::ability;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};

fn json(s: &str) -> J {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const BODY: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"GainLife","args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"amount":{"kind":"Constant","args":1}}}}}]}"#;

fn boast_ability(limits: &str) -> Result<Ability, String> {
    let a = json(&format!(
        r#"{{"kind":"Activated","args":{{"origin":"Ordinary",
            "cost":{{"parts":[{{"Mana":[{{"Generic":1}}]}}]}},
            "limits":{limits},
            "announcement":{{"modes":null,"targets":[]}},
            "body":{BODY}}}}}"#
    ));
    ability::ability(&a)
}

/// The 13 pool faces unblocked by `ActivatedKeyword::Boast` in the pinned
/// release (CR 702.142a).
const REAL_BOAST_FACES: [&str; 13] = [
    "06b7987d-c876-4369-9c2d-ce1d35a01097",
    "36dda03b-a3c1-4ef4-ae62-da318028a39e",
    "61295adf-9a58-479a-b6e5-403aa0876c22",
    "9cbc8765-1735-48ca-bbc2-411aa7da2ed3",
    "a6eb06dc-a62d-4fdb-b336-e304d8d68c92",
    "b0b93253-6432-401e-9a01-94c41fb72c10",
    "b9227f38-7db7-4ea1-9482-94e5de3984fe",
    "c19aaf86-b098-4e7d-af50-9e02ae3cda55",
    "d0d4ab83-8b9b-49cd-86b8-720abd0550f4",
    "e0610ab1-88d3-4502-84b7-3a08d0170167",
    "e0c00a74-bdf8-4fee-8042-42c5878e9e3c",
    "f854ea0d-aae3-4b6a-9767-6ac1788f2190",
    "f8e8cdc6-5685-4986-a14b-20bb9e31d9cf",
];

#[test]
fn boast_standard_limits_lower_and_variants_refuse() {
    let ok = boast_ability(
        r#"{"activators":null,"condition":null,"keyword":"Boast","modifiers":[],"once":false,"once_each_turn":true,"sorcery":false}"#,
    );
    let Ok(Ability::Activated { limits, .. }) = ok else {
        panic!("boast with standard limits should lower, got {ok:?}");
    };
    assert!(limits.once_each_turn && !limits.once && !limits.sorcery && !limits.any_player);
    assert_eq!(limits.cond, Some(ActCond::Boast));

    for bad in [
        r#"{"activators":null,"condition":null,"keyword":"Boast","modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}"#,
        r#"{"activators":null,"condition":null,"keyword":"Boast","modifiers":[],"once":true,"once_each_turn":true,"sorcery":false}"#,
        r#"{"activators":null,"condition":null,"keyword":"Boast","modifiers":[],"once":false,"once_each_turn":true,"sorcery":true}"#,
        r#"{"activators":{"kind":"All"},"condition":null,"keyword":"Boast","modifiers":[],"once":false,"once_each_turn":true,"sorcery":false}"#,
        r#"{"activators":null,"condition":{"kind":"PlayerIsActive","args":{"kind":"AbilityController"}},"keyword":"Boast","modifiers":[],"once":false,"once_each_turn":true,"sorcery":false}"#,
    ] {
        assert_eq!(
            boast_ability(bad),
            Err("shape:activation limits".to_owned()),
            "unexpected accept for {bad}"
        );
    }
}

/// CR 702.193a: a power-up ability is only once ever, and says that it is one; without its
/// "once", or with a condition of its own, it refuses.
#[test]
fn power_up_limits_lower_and_variants_refuse() {
    let limits = |once: bool, condition: &str| {
        boast_ability(&format!(
            r#"{{"activators":null,"condition":{condition},"keyword":"PowerUp","modifiers":[],"once":{once},"once_each_turn":false,"sorcery":false}}"#
        ))
    };
    let Ok(Ability::Activated { limits: ok, .. }) = limits(true, "null") else {
        panic!("a power-up ability lowers");
    };
    assert!(ok.once && !ok.once_each_turn && !ok.sorcery && !ok.any_player);
    assert_eq!(ok.cond, Some(ActCond::PowerUp));
    assert!(limits(false, "null").is_err());
    let mine = r#"{"kind":"PlayerIsActive","args":{"kind":"AbilityController"}}"#;
    assert!(limits(true, mine).is_err());
}

#[test]
fn real_boast_pool_faces_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("boast: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let idx = Index::open(&rel).expect("index opens");
    for id in REAL_BOAST_FACES {
        let lowered = idx
            .lower_one(id)
            .expect("oracle lookup ok")
            .unwrap_or_else(|| panic!("real boast face {id} failed to lower"));
        assert!(
            lowered.card.abilities.iter().any(|a| matches!(
                a,
                Ability::Activated { limits, .. }
                    if limits.once_each_turn && limits.cond == Some(ActCond::Boast)
            )),
            "{id} missing lowered Boast activated ability"
        );
    }
}

/// A static ability that lowers a boast cost by one for each Dragon its
/// controller has: `Change::BoastCostLess` with the filter (CR 702.142a,
/// 601.2f, 118.7). A first-each-turn limit or another keyword refuses.
const REDUCTION: &str = r#"{"kind":"Static","args":{"kind":"Ordinary","affected":{"Players":{"kind":"One","args":{"kind":"AbilityController"}}},"changes":[{"kind":"PlayerRule","args":{"KeywordCost":{"cards":{"kind":"Any"},"change":{"Reduce":{"kind":"List","args":[{"kind":"Term","args":{"family":"CostReductionSymbol","form":"CostReduceGeneric","operands":[{"kind":"Integer","args":1}]}}]}},"first_each_turn":FET,"keyword":"KW","per":{"kind":"CountObjects","args":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[{"kind":"Subtype","args":"Dragon"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}}}}}}]}}"#;

fn boast_reduction(keyword: &str, first_each_turn: bool) -> Result<Ability, String> {
    let a = json(
        &REDUCTION
            .replace("KW", keyword)
            .replace("FET", &first_each_turn.to_string()),
    );
    ability::ability(&a)
}

#[test]
fn a_boast_cost_reduction_per_dragon_lowers() {
    let got = boast_reduction("Boast", false).expect("lowers");
    let Ability::Static(s) = got else {
        panic!("a static ability");
    };
    assert!(matches!(
        s.changes.as_slice(),
        [gx_front::ir::change::Change::BoastCostLess { generic: 1, each: Some(_) }]
    ));
}

#[test]
fn another_keyword_or_a_first_each_turn_limit_refuses() {
    assert!(boast_reduction("Cycling", false).is_err());
    assert!(boast_reduction("Boast", true).is_err());
}
