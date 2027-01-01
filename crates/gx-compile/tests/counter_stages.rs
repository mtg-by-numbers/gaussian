//! A counter band (CR 722.2a, 722.2b, 611.3a): `CounterStages` lowers to one
//! static per band ability, each gated on the source's own counters, and the
//! rows compile. Invented faces only (no card text, no card names).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::{Ability, ActCond};
use gx_ir::change::Change;
use gx_ir::cost::CostPart;
use gx_ir::effect::{Counter, Effect};
use gx_ir::filter::{Filter, KeywordFamily, ObjRef};
use gx_ir::flow::Cond;
use gx_ir::keyword::Keyword;
use gx_ir::statics::StaticCond;

fn face(abilities: &str) -> FaceRec {
    let src = format!(
        r#"{{"characteristics":{{"card_types":["Artifact"],"supertypes":[],"subtypes":["Vessel"],
        "mana_cost":[{{"Generic":3}}],"power_toughness":null}},"abilities":[{abilities}]}}"#
    );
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
        card: json::parse(src.as_bytes()).expect("valid json"),
    }
}

fn stages(level_up: &str, stage: &str) -> String {
    format!(
        r#"{{"kind":"CounterStages","args":{{"counter":{{"Named":"ChargeCounter"}},"level_up":{level_up},"stages":[{stage}]}}}}"#
    )
}

fn stage(minimum: &str, maximum: &str, animates: bool, pt: &str, abilities: &str) -> String {
    format!(
        r#"{{"abilities":[{abilities}],"animates":{animates},"maximum":{maximum},"minimum":{minimum},"power_toughness":{pt}}}"#
    )
}

const FLYING: &str = r#"{"args":{"kind":"Flying"},"kind":"Keyword"}"#;
const FIRST_STRIKE: &str = r#"{"args":{"kind":"FirstStrike"},"kind":"Keyword"}"#;

/// CR 722.2a, 722.2b: the band is one animation static and one static per
/// keyword, all gated on "at least nine charge counters".
#[test]
fn a_band_is_gated_statics() {
    let band = stages("null", &stage("9", "null", true, "[3,4]", &format!("{FLYING},{FIRST_STRIKE}")));
    let card = lower::lower(&face(&band)).expect("lowers");
    let [animate, fly, first] = &card.abilities[..] else {
        panic!("three statics, got {:?}", card.abilities);
    };
    for a in [animate, fly, first] {
        let Ability::Static(s) = a else { panic!("a static, got {a:?}") };
        let Some(StaticCond::SourceMatches(f)) = &s.cond else {
            panic!("gated on the source, got {:?}", s.cond)
        };
        assert!(matches!(**f, Filter::Counters { .. }));
    }
    let Ability::Static(fly) = fly else { unreachable!() };
    assert_eq!(fly.changes, vec![Change::GrantKeyword(Keyword::Flying)]);
    let Ability::Static(animate) = animate else { unreachable!() };
    assert_eq!(animate.changes.len(), 2);
    let row = layout::compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(row.statics.len(), 3);
}

/// A band the front end does not read refuses by name, never drops a part.
#[test]
fn what_is_not_read_refuses_by_name() {
    let refused = |band: String| lower::lower(&face(&band)).unwrap_err();
    assert_eq!(
        refused(stages("null", &stage("3", "5", false, "null", FLYING))),
        "shape:counter stages maximum"
    );
    assert_eq!(
        refused(stages("null", &stage("3", "null", true, "null", FLYING))),
        "shape:counter stages animation"
    );
    assert_eq!(
        refused(stages("null", &format!("{0},{0}", stage("3", "null", false, "null", FLYING)))),
        "shape:counter stages count"
    );
    assert_eq!(
        refused(stages("{}", &stage("3", "null", false, "null", FLYING))),
        "shape:counter stages level up"
    );
}

const STATION: &str = r#"{"kind":"Mechanic","args":{"amount":null,"cost":null,"filter":null,"mechanic":"Station"}}"#;

/// CR 702.184a: Station is a sorcery-speed activated ability whose cost taps
/// another untapped creature and whose counters are that creature's power.
#[test]
fn the_station_ability_taps_another_creature_for_its_power() {
    let card = lower::lower(&face(STATION)).expect("lowers");
    let [Ability::Activated { cost, limits, body }] = &card.abilities[..] else {
        panic!("one activated ability, got {:?}", card.abilities);
    };
    assert!(limits.sorcery);
    assert!(matches!(cost.parts[..], [CostPart::TapUntapped { count: 1, .. }]));
    assert!(matches!(
        body.effects[..],
        [Effect::AddCounters { counter: Counter::Charge, .. }]
    ));
    layout::compile(&card, &Subtypes::default()).expect("compiles");
}

const ATTACKS: &str = r#"{"kind":"Triggered","args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Draw"},"result":4294967295},"kind":"Effect"}]},"event":{"Object":{"event":"Attacks","objects":{"args":{"kind":"Source"},"kind":"SameObject"}}},"intervening_if":null,"limits":{"per_turn":null,"total":null}}}"#;
const TAPPED: &str = r#"{"kind":"Activated","args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Draw"},"result":4294967295},"kind":"Effect"}]},"cost":{"parts":["TapSymbol"]},"limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false},"origin":"Ordinary"}}"#;

/// A triggered or activated ability of a band carries the band's gate on its
/// own row (CR 603.2, 602.5b): an event-time condition on the source for a
/// trigger, an activation limit for an activated ability.
#[test]
fn a_bands_triggered_and_activated_abilities_carry_the_gate() {
    let band = stages("null", &stage("3", "null", false, "null", &format!("{ATTACKS},{TAPPED}")));
    let card = lower::lower(&face(&band)).expect("lowers");
    let [Ability::Triggered { body, .. }, Ability::Activated { limits, .. }] = &card.abilities[..]
    else {
        panic!("a trigger and an activated ability, got {:?}", card.abilities);
    };
    let Some(Effect::Intervening(Cond::OnEvent(c))) = body.effects.first() else {
        panic!("a leading event condition, got {:?}", body.effects);
    };
    assert!(matches!(**c, Cond::Is(ObjRef::Source, Filter::Counters { .. })));
    assert!(matches!(&limits.cond, Some(ActCond::SourceMatches(Filter::Counters { .. }))));
    layout::compile(&card, &Subtypes::default()).expect("compiles");
}

fn leveler(level_up: &str, stages: &str) -> String {
    format!(
        r#"{{"kind":"CounterStages","args":{{"counter":{{"Named":"LevelCounter"}},"level_up":{level_up},"stages":[{stages}]}}}}"#
    )
}

const COST: &str = r#"{"parts":[{"Mana":[{"Generic":2}]}]}"#;

/// CR 702.87a, 711.2a, 711.2b: level up, then one size static and one keyword
/// static for each band, the first with both ends and the last open.
#[test]
fn a_leveler_is_level_up_and_its_gated_bands() {
    let bands = format!(
        "{},{}",
        stage("2", "4", false, "[3,3]", FLYING),
        stage("5", "null", false, "[5,5]", FIRST_STRIKE)
    );
    let card = lower::lower(&face(&leveler(COST, &bands))).expect("lowers");
    // The last says that the card has level up, for whoever asks (CR 702.87a, 113.10).
    let [
        Ability::Activated { limits, body, .. },
        size1,
        fly,
        size2,
        first,
        Ability::Keyword(Keyword::Word(KeywordFamily::LevelUp)),
    ] = &card.abilities[..]
    else {
        panic!("level up, four statics and its word, got {:?}", card.abilities);
    };
    assert!(limits.sorcery);
    assert!(matches!(
        body.effects[..],
        [Effect::AddCounters { counter: Counter::Level, .. }]
    ));
    let gate = |a: &Ability| match a {
        Ability::Static(s) => match &s.cond {
            Some(StaticCond::SourceMatches(f)) => (**f).clone(),
            c => panic!("gated on the source, got {c:?}"),
        },
        a => panic!("a static, got {a:?}"),
    };
    assert!(matches!(gate(size1), Filter::AllOf(v) if v.len() == 2));
    assert_eq!(gate(size1), gate(fly));
    assert!(matches!(gate(size2), Filter::Counters { .. }));
    assert_eq!(gate(size2), gate(first));
    layout::compile(&card, &Subtypes::default()).expect("compiles");
}

/// A level band that is not read refuses by name.
#[test]
fn a_leveler_that_is_not_read_refuses_by_name() {
    let refused = |level_up: &str, band: String| lower::lower(&face(&leveler(level_up, &band))).unwrap_err();
    assert_eq!(
        refused("null", stage("1", "null", false, "null", FLYING)),
        "shape:counter stages level up"
    );
    assert_eq!(
        refused(COST, stage("3", "2", false, "null", FLYING)),
        "shape:counter stages maximum"
    );
    assert_eq!(
        refused(COST, stage("1", "null", true, "[1,1]", FLYING)),
        "shape:counter stages animation"
    );
}
