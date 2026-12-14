//! A `*/N` card whose characteristic-defining ability sets its power alone to
//! a count (CR 208.2a, 604.3): the printed toughness N is the base, power
//! starts at 0, and the ability lowers to one `CdaChange::SetPowerCount` of the
//! counted set. A `*/*` card with only that ability, or a power CDA that is
//! not a count, keeps the printed-size refusal. Invented JSON literals only.

gx_alloc::install!();

use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::cda::CdaChange;
use gx_ir::change::Change;
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value as Num;

const YARD_SPELLS: &str = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{"kind":"Card",
    "filter":{"kind":"AnyOf","args":[{"kind":"CardType","args":"Instant"},{"kind":"CardType","args":"Sorcery"}]},
    "scope":{"Players":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Graveyard"}}}}}"#;

fn power_static(change: &str) -> String {
    format!(
        r#"{{"kind":"Static","args":{{
            "kind":{{"CharacteristicDefining":{{"contributes_to_color_identity":true,"keyword":null}}}},
            "affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},
            "changes":[{change}]}}}}"#
    )
}

fn face(sides: &str, ability: &str) -> FaceRec {
    let card = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":[],
            "color_indicator":[],"mana_cost":[{{"Generic":2}}],"power_toughness":{sides}}},
            "abilities":[{ability}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-4000-8000-000000000001".into(),
        name: "Stub Counted Drake".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Variable".into(),
        meld: None,
        card: json::parse(card.as_bytes()).expect("sample JSON parses"),
    }
}

fn yard_spells() -> Num {
    Num::Count(Box::new(ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::AllOf(vec![
            Filter::Card,
            Filter::AnyOf(vec![
                Filter::Type(CardType::Instant),
                Filter::Type(CardType::Sorcery),
            ]),
        ]),
    }))
}

fn lowered_power(f: &FaceRec) -> (Option<(i16, i16)>, CdaChange) {
    let card = lower::lower(f).expect("the face lowers");
    let changes: Vec<&Change> = card
        .abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Static(s) => Some(&s.changes),
            _ => None,
        })
        .flatten()
        .collect();
    let [Change::Cda(c)] = changes.as_slice() else {
        panic!("expected one Cda change, got {changes:?}");
    };
    assert!(
        c.cda,
        "CR 604.3: the counted power is characteristic-defining"
    );
    (card.pt, c.change.clone())
}

#[test]
fn a_counted_power_keeps_the_printed_toughness() {
    let set_power = format!(r#"{{"kind":"SetPower","args":{YARD_SPELLS}}}"#);
    let f = face("[0,4]", &power_static(&set_power));
    assert_eq!(
        lowered_power(&f),
        (Some((0, 4)), CdaChange::SetPowerCount(yard_spells())),
        "CR 208.2a: power is the count and the printed toughness stays"
    );
}

#[test]
fn a_counted_power_in_the_base_size_shape_lowers_the_same() {
    let base = format!(
        r#"{{"kind":"SetBasePowerToughness","args":{{"power":{YARD_SPELLS},"toughness":null}}}}"#
    );
    let f = face("[0,4]", &power_static(&base));
    assert_eq!(
        lowered_power(&f),
        (Some((0, 4)), CdaChange::SetPowerCount(yard_spells()))
    );
}

#[test]
fn a_star_toughness_with_only_a_power_cda_still_refuses() {
    let set_power = format!(r#"{{"kind":"SetPower","args":{YARD_SPELLS}}}"#);
    let star = r#"{"Star":{"offset":0,"subtract":false}}"#;
    let f = face(&format!("[{star},{star}]"), &power_static(&set_power));
    let err = lower::lower(&f)
        .map(|_| ())
        .expect_err("toughness undefined");
    assert_eq!(err, "PrintedPowerToughness::Variable");
}

#[test]
fn a_constant_power_cda_keeps_its_refusal() {
    let set_power = r#"{"kind":"SetPower","args":{"kind":"Constant","args":3}}"#;
    let f = face("[0,4]", &power_static(set_power));
    assert!(
        lower::lower(&f).is_err(),
        "not a counted power: no `*/N` base"
    );
}

/// The card types among all graveyards, as the release reads "the number of
/// card types among cards in all graveyards".
const YARD_TYPES: &str = r#"{"kind":"CountDistinct","args":{"objects":{"kind":"Zone","args":{
    "kind":"Card","filter":{"kind":"Any"},"scope":{"Players":{"players":{"kind":"All"},"zone":"Graveyard"}}}},
    "property":"CardTypes"}}"#;

fn plus(count: &str, k: i64) -> String {
    format!(r#"{{"kind":"Add","args":[{count},{{"kind":"Constant","args":{k}}}]}}"#)
}

fn sized(power: &str, toughness: &str) -> String {
    power_static(&format!(
        r#"{{"kind":"SetBasePowerToughness","args":{{"power":{power},"toughness":{toughness}}}}}"#
    ))
}

fn lowered_changes(f: &FaceRec) -> (Option<(i16, i16)>, Vec<CdaChange>) {
    let card = lower::lower(f).expect("the face lowers");
    let mut out = Vec::new();
    for a in &card.abilities {
        if let Ability::Static(s) = a {
            for c in &s.changes {
                let Change::Cda(c) = c else { panic!("{c:?}") };
                assert!(c.cda);
                out.push(c.change.clone());
            }
        }
    }
    (card.pt, out)
}

/// CR 208.2a, 604.3a, 613.4a: `*/*+1` over a count: each side adds its count
/// to the printed fixed part; the base is the release's `[0,1]`.
#[test]
fn a_star_with_a_fixed_toughness_part_adds_the_count_to_it() {
    let n = YARD_SPELLS;
    let f = face("[0,1]", &sized(n, &plus(n, 1)));
    let (pt, ch) = lowered_changes(&f);
    assert_eq!(pt, Some((0, 1)));
    assert_eq!(
        ch,
        [
            CdaChange::SetPowerCount(yard_spells()),
            CdaChange::SetToughnessCount(yard_spells())
        ]
    );
    // The fixed part the ability adds must be the one printed.
    assert!(lower::lower(&face("[0,2]", &sized(n, &plus(n, 1)))).is_err());
}

/// CR 208.2a: `*+1/3` and `2/*` define one side, the other keeps its number.
#[test]
fn one_counted_side_keeps_the_other_printed_side() {
    let (pt, ch) = lowered_changes(&face("[1,3]", &sized(&plus(YARD_TYPES, 1), "null")));
    assert_eq!(pt, Some((1, 3)));
    assert!(matches!(ch.as_slice(), [CdaChange::SetPowerCount(Num::Expr(_))]));
    let (pt, ch) = lowered_changes(&face("[2,0]", &sized("null", YARD_SPELLS)));
    assert_eq!(pt, Some((2, 0)));
    assert_eq!(ch, [CdaChange::SetToughnessCount(yard_spells())]);
}
