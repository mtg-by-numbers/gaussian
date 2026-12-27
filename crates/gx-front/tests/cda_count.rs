//! Counted P/T characteristic-defining abilities lowered from the parser's
//! `CharacteristicDefining` static (CR 604.3, 604.3a, 613.4a): a creature
//! whose printed P/T is `*` gets a 0/0 base until the ability applies
//! (CR 208.2a), and the ability lowers to one `CdaChange::SetBasePtCount` of
//! the counted set. The front end carries the count; the compiler narrows it
//! to the shapes the layer walk reads. Invented JSON literals only.

gx_alloc::install!();

use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::cda::{Cda, CdaChange};
use gx_ir::change::Change;
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::Value as Num;

/// A printed `*` with no offset, not subtracted: a counted base (CR 208.2a).
const STAR_0: &str = r#"{"Star":{"offset":0,"subtract":false}}"#;
/// A printed `*` with an offset: not a bare count.
const STAR_1: &str = r#"{"Star":{"offset":1,"subtract":false}}"#;

fn parse(s: &str) -> Value {
    json::parse(s.as_bytes()).expect("sample JSON parses")
}

/// The set of permanents you control on the battlefield that match one
/// filter atom (CR 604.3a).
fn battlefield_set(atom: &str) -> String {
    format!(
        r#"{{"kind":"Zone","args":{{"kind":"Permanent",
        "scope":{{"Shared":"Battlefield"}},"filter":{{"kind":"AllOf","args":[{atom},
        {{"kind":"ControlledBy","args":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}]}}}}}}"#
    )
}

/// A count of that set.
fn battlefield(atom: &str) -> String {
    format!(
        r#"{{"kind":"CountObjects","args":{}}}"#,
        battlefield_set(atom)
    )
}

/// Counts the cards in your hand (CR 402.1).
const HAND: &str = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{"kind":"Card",
    "filter":{"kind":"Any"},"scope":{"Players":{"players":{"kind":"One",
    "args":{"kind":"AbilityController"}},"zone":"Hand"}}}}}"#;

/// The sum of a battlefield count and a count of every graveyard (CR 107.1a):
/// two sets, so the compiled count has no single zone.
fn sum() -> String {
    format!(
        r#"{{"kind":"CountObjects","args":{{"kind":"Union","args":[{},
        {{"kind":"Zone","args":{{"kind":"Card","scope":{{"Shared":"Graveyard"}},
        "filter":{{"kind":"Any"}}}}}}]}}}}"#,
        battlefield_set(r#"{"kind":"CardType","args":"Artifact"}"#)
    )
}

/// The subject "this object" (CR 604.3: a CDA's object is its own source).
const SELF: &str = r#"{"Objects":{"kind":"One","args":{"kind":"Source"}}}"#;
/// Another subject: the creatures you control.
const OTHERS: &str = r#"{"Objects":{"kind":"Zone","args":{"scope":{"Shared":"Battlefield"},
    "kind":"Permanent","filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},
    {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}}}"#;

fn card_type(t: &str) -> String {
    format!(r#"{{"kind":"CardType","args":"{t}"}}"#)
}

fn subtype(s: &str) -> String {
    format!(r#"{{"kind":"Subtype","args":"{s}"}}"#)
}

/// The `CharacteristicDefining` static whose only change is a base size with
/// `size` on both sides (the release's shape, structure only).
fn cda_static(size: &str) -> String {
    format!(
        r#"{{"kind":"Static","args":{{
            "kind":{{"CharacteristicDefining":{{"contributes_to_color_identity":true,"keyword":null}}}},
            "affected":{SELF},
            "changes":[{{"kind":"SetBasePowerToughness","args":{{"power":{size},"toughness":{size}}}}}]}}}}"#
    )
}

/// [`cda_static`] with one extra member `extra` in its arguments.
fn cda_static_extra(size: &str, extra: &str) -> String {
    cda_static(size).replace(r#""changes":["#, &format!(r#"{extra},"changes":["#))
}

/// An invented creature face with `star` on both printed P/T sides, the
/// printed kind `printed`, and `abilities`.
fn face(printed: &str, star: &str, abilities: &[String]) -> FaceRec {
    face_release(printed, &format!("[{star},{star}]"), abilities)
}

/// [`face`] with the reading's `power_toughness` written verbatim, as the
/// release spells it (the fixed part as integers).
fn face_release(printed: &str, sides: &str, abilities: &[String]) -> FaceRec {
    let card = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":[],
            "color_indicator":[],"mana_cost":[{{"Generic":2}}],
            "power_toughness":{sides}}},
            "abilities":[{}]}}"#,
        abilities.join(",")
    );
    FaceRec {
        oracle_id: "00000000-0000-4000-8000-000000000000".into(),
        name: "Stub Counted Creature".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: printed.into(),
        meld: None,
        card: parse(&card),
    }
}

/// The one `Ability::Static` change of a lowered face, as a `Cda`.
fn lowered_cda(f: &FaceRec) -> Cda {
    let card = lower::lower(f).expect("the face lowers");
    assert_eq!(
        card.pt,
        Some((0, 0)),
        "CR 208.2a: the printed `*` base is 0/0"
    );
    let statics: Vec<&StaticAbility> = card
        .abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Static(s) => Some(s),
            _ => None,
        })
        .collect();
    let [s] = statics.as_slice() else {
        panic!("expected one static ability, got {}", statics.len());
    };
    assert_eq!(s.scope, Scope::This);
    assert_eq!(s.cond, None);
    let [Change::Cda(c)] = s.changes.as_slice() else {
        panic!("expected one Cda change, got {:?}", s.changes);
    };
    assert!(
        c.cda,
        "CR 604.3: a counted base size is characteristic-defining"
    );
    (**c).clone()
}

fn zone_count(set: ObjSet) -> CdaChange {
    CdaChange::SetBasePtCount(Num::Count(Box::new(set)))
}

#[test]
fn a_counted_base_size_of_a_card_type_lowers() {
    let f = face(
        "Variable",
        STAR_0,
        &[cda_static(&battlefield(&card_type("Artifact")))],
    );
    assert_eq!(
        lowered_cda(&f).change,
        zone_count(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![
                Filter::Permanent,
                Filter::AllOf(vec![
                    Filter::Type(CardType::Artifact),
                    Filter::Controller(Relation::You),
                ]),
            ]),
        })
    );
}

#[test]
fn a_counted_base_size_of_a_subtype_lowers() {
    let f = face(
        "Variable",
        STAR_0,
        &[cda_static(&battlefield(&subtype("Stub")))],
    );
    assert_eq!(
        lowered_cda(&f).change,
        zone_count(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![
                Filter::Permanent,
                Filter::AllOf(vec![
                    Filter::Subtype("Stub".into()),
                    Filter::Controller(Relation::You),
                ]),
            ]),
        })
    );
}

#[test]
fn a_hand_size_base_size_lowers() {
    let f = face("Variable", STAR_0, &[cda_static(HAND)]);
    assert_eq!(
        lowered_cda(&f).change,
        zone_count(ObjSet::Zone {
            zone: Zone::Hand,
            players: Some(PlayerSet::One(PlayerRef::You)),
            filter: Filter::Card,
        })
    );
}

#[test]
fn a_size_by_an_amount_of_players_lowers_and_another_players_refuses() {
    // CR 604.3a, 119.1, 402.1: your life total, 20 less the greatest one, the fullest hand among
    // your opponents.
    let life = |who: &str| {
        format!(r#"{{"kind":"PlayerNumber","args":{{"number":"Life","player":{{"kind":"{who}"}}}}}}"#)
    };
    let among = |agg: &str, number: &str, players: &str| {
        format!(
            r#"{{"kind":"AmongPlayers","args":{{"aggregation":"{agg}","number":"{number}","players":{players}}}}}"#
        )
    };
    let all = r#"{"kind":"All"}"#;
    let opponents = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
    let less = |x: &str| {
        format!(r#"{{"kind":"Subtract","args":[{{"kind":"Constant","args":20}},{x}]}}"#)
    };
    let lowers = |size: &str| lower::lower(&face("Variable", STAR_0, &[cda_static(size)])).is_ok();
    assert!(lowers(&life("AbilityController")));
    assert!(!lowers(&life("ActivePlayer")));
    assert!(lowers(&less(&among("Maximum", "Life", all))));
    assert!(!lowers(&less(&among("Minimum", "Life", all))));
    assert!(!lowers(&among("Maximum", "Life", all)));
    assert!(lowers(&among("Maximum", "CardsInHand", opponents)));
    assert!(!lowers(&among("Maximum", "CardsInHand", all)));
}

#[test]
fn a_sum_of_two_counts_is_carried_as_an_expression() {
    // CR 107.1a: two counts add. The front end carries the sum; the compiler
    // refuses it (`engine:cda count`), so the card still refuses there.
    let f = face("Variable", STAR_0, &[cda_static(&sum())]);
    let CdaChange::SetBasePtCount(Num::Expr(e)) = lowered_cda(&f).change else {
        panic!("expected a carried sum");
    };
    assert!(matches!(*e, Expr::Add(..)), "a sum of two counts: {e:?}");
}

#[test]
fn a_star_with_an_offset_keeps_the_variable_refusal() {
    let f = face(
        "Variable",
        STAR_1,
        &[cda_static(&battlefield(&card_type("Artifact")))],
    );
    assert_eq!(
        lower::lower(&f),
        Err("PrintedPowerToughness::Variable".to_owned())
    );
}

#[test]
fn a_star_without_a_counted_cda_keeps_the_variable_refusal() {
    // A printed `*` with no CDA counting it has no base the engine can read.
    let f = face("Variable", STAR_0, &[]);
    assert_eq!(
        lower::lower(&f),
        Err("PrintedPowerToughness::Variable".to_owned())
    );
}

/// TC1-I363, CR 604.3: an unread key on a counted CDA refuses instead of
/// being silently dropped (a condition or a zone set would otherwise lower
/// as an unconditional all-zone count).
#[test]
fn an_unread_key_on_a_counted_cda_refuses() {
    let size = battlefield(&card_type("Artifact"));
    for (extra, key) in [
        (r#""condition":{"kind":"OnceEachTurn"}"#, "condition"),
        (r#""zones":["Graveyard"]"#, "zones"),
    ] {
        let f = face("Variable", STAR_0, &[cda_static_extra(&size, extra)]);
        assert_eq!(
            lower::lower(&f),
            Err(format!("shape:static with an unread key: {key}")),
            "{extra}"
        );
    }
}

#[test]
fn another_static_shape_keeps_the_static_kind_refusal() {
    // The release's `CharacteristicDefining` node that is not a counted size of
    // its own source keeps its kind refusal, so the census still sizes it.
    let other = cda_static(&battlefield(&card_type("Artifact"))).replace(SELF, OTHERS);
    assert_eq!(
        lower::lower(&face("Known", "2", &[other])),
        Err("StaticKind::CharacteristicDefining".to_owned())
    );
    let constant = r#"{"kind":"Constant","args":2}"#;
    assert_eq!(
        lower::lower(&face("Known", "2", &[cda_static(constant)])),
        Err("StaticKind::CharacteristicDefining".to_owned())
    );
}

#[test]
fn two_counted_sizes_order_by_what_they_count() {
    // The static key orders a `Cda` by `Cda::code` (02 "static key"): two
    // different counts must not share one, or a set of statics drops one.
    let ones = |change| Cda { change, cda: true };
    let artifact = ones(zone_count(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Artifact),
    }));
    let hand = ones(zone_count(ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Card,
    }));
    assert_ne!(artifact.code(), hand.code());
    assert_eq!(artifact.code(), artifact.clone().code());
    assert_ne!(
        artifact.code(),
        Cda {
            change: CdaChange::LoseAllAbilities,
            cda: true
        }
        .code()
    );
}

const ARTIFACT_CDA: fn() -> String = || cda_static(&battlefield(&card_type("Artifact")));

#[test]
fn a_release_shaped_star_size_lowers() {
    // CR 208.2a, 604.3a: the release reads a plain `*/*` as `[0, 0]`.
    let f = face_release("Variable", "[0,0]", &[ARTIFACT_CDA()]);
    let g = face("Variable", STAR_0, &[ARTIFACT_CDA()]);
    assert_eq!(lowered_cda(&f), lowered_cda(&g));
}

#[test]
fn a_release_shaped_offset_keeps_the_variable_refusal() {
    let f = face_release("Variable", "[1,1]", &[ARTIFACT_CDA()]);
    assert_eq!(
        lower::lower(&f),
        Err("PrintedPowerToughness::Variable".to_owned())
    );
}

#[test]
fn a_release_shaped_fixed_toughness_keeps_the_variable_refusal() {
    let f = face_release("Variable", "[0,4]", &[ARTIFACT_CDA()]);
    assert_eq!(
        lower::lower(&f),
        Err("PrintedPowerToughness::Variable".to_owned())
    );
}

/// CR 604.3a (#6229): an equal counted size's toughness is the power's count
/// member for member, so lowering the power is lowering it: the census names
/// none of the toughness's members unread.
#[test]
fn an_equal_counted_toughness_is_read_with_its_power() {
    let f = face(
        "Variable",
        STAR_0,
        &[cda_static(&battlefield(&card_type("Land")))],
    );
    let s = parse(r#"{"schema":{"types":{}}}"#);
    let schema = gx_front::census::Schema::new(&s).expect("schema");
    let (verdict, tally) =
        gx_front::fields::tallied(|| lower::judge(&schema, &f).map(|_| ()));
    verdict.expect("the face lowers");
    let unread = &tally[&(f.oracle_id.clone(), 0)];
    assert!(unread.iter().all(|p| !p.contains("toughness")), "{unread:?}");
}
