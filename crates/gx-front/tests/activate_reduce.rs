//! Lowering an activated ability's "this ability costs {1} less to activate
//! for each ..." (`limits.modifiers`, CR 601.2f, 118.7) onto
//! `gx_ir::cost::CostPart::ReduceGenericEach`, through `lower::judge` (the
//! census path) over the pinned release's schema. The face JSON has the
//! release's shape for such a card; no card text.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::Ability;
use gx_front::ir::cost::{CostPart, ManaCost};
use gx_front::ir::effect::{Counter, Effect};
use gx_front::ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, Supertype};
use gx_front::ir::keyword::Keyword;
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The amount: each artifact the activator controls other than the source.
const ARTIFACT: &str = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{
    "filter":{"kind":"AllOf","args":[
        {"kind":"CardType","args":"Artifact"},
        {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}},
        {"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}}
    ]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}}"#;

/// The same amount counted for an opponent.
const OPPONENT: &str = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{
    "filter":{"kind":"AllOf","args":[
        {"kind":"CardType","args":"Artifact"},
        {"kind":"ControlledBy","args":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}
    ]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}}"#;

const MULTIPLY: &str = r#"{"kind":"Multiply","args":[{"kind":"Constant","args":2},{"kind":"CountObjects","args":{"kind":"Zone","args":{
    "filter":{"kind":"AllOf","args":[
        {"kind":"CardType","args":"Artifact"},
        {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}
    ]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}}]}"#;

/// One modifier, with `amount` and `color`, and one or two reductions.
fn modifiers(amount: &str, color: &str, condition: &str, twice: bool) -> String {
    let one = format!(r#"{{"amount":{amount},"color":{color}}}"#);
    let reductions = if twice {
        format!("[{one},{one}]")
    } else {
        format!("[{one}]")
    };
    format!(
        r#"[{{"kind":"ActivationRule","args":{{"Cost":{{"condition":{condition},
            "modifier":{{"Reduce":{{"reductions":{reductions},"spill_into_generic":true}}}}}}}}}}]"#
    )
}

/// The `{5}{U},{T}: gain 1 life` face whose limits carry `mods`.
fn face(mods: &str) -> FaceRec {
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
        card: json(&format!(
            r#"{{"characteristics":{{"card_types":["Artifact"],"color_indicator":[],"defense":null,"loyalty":null,
                "mana_cost":[{{"Generic":2}},{{"Color":"Blue"}}],"power_toughness":null,"subtypes":[],"supertypes":[]}},
              "name":"Test","schema_version":235,
              "abilities":[{{"kind":"Activated","args":{{"origin":"Ordinary",
                "announcement":{{"modes":null,"targets":[]}},
                "cost":{{"parts":[{{"Mana":[{{"Generic":5}},{{"Color":"Blue"}}]}},"TapSymbol"]}},
                "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":{mods},"once":false,"once_each_turn":false,"sorcery":false}},
                "body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"GainLife","args":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},"amount":{{"kind":"Constant","args":1}}}}}},"result":4294967295}}}}]}}}}}}]}}"#
        )),
    }
}

/// What `judge` says about the face: its cost parts, or the refusal names;
/// `None` (a printed SKIP) with no release, as `default_dir` allows (it panics
/// instead when CI requires one).
fn judged(mods: &str) -> Option<Result<Vec<CostPart>, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("activate_reduce: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(
        lower::judge(&schema, &face(mods)).map(|l| match &l.card.abilities[..] {
            [Ability::Activated { cost, .. }] => cost.parts.clone(),
            other => panic!("expected one activated ability, got {other:?}"),
        }),
    )
}

/// The release's modifier lowers to one `ReduceGenericEach` part, pushed after
/// the printed parts, with the controller leaf removed.
#[test]
fn a_reduction_modifier_lowers_to_a_reduce_generic_each_part() {
    let Some(got) = judged(&modifiers(ARTIFACT, "null", "null", false)) else {
        return;
    };
    let got = got.expect("lowers");
    let want = CostPart::ReduceGenericEach {
        per: 1,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Artifact),
            Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
        ]),
    };
    assert_eq!(got.len(), 3, "mana, tap, and the reduction last");
    assert!(matches!(&got[0], CostPart::Mana(m) if *m == ManaCost {
        pips: [0, 1, 0, 0, 0, 0],
        generic: 5,
        ..ManaCost::default()
    }));
    assert_eq!(got[1], CostPart::Tap);
    assert_eq!(got[2], want);
}

/// CR 118.7a: a count of a set that is not the activator's own is read as a number
/// when the total is locked.
#[test]
fn a_count_of_another_set_lowers_to_a_reduction_by_a_number() {
    let no_controller = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{
        "filter":{"kind":"CardType","args":"Artifact"},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}}"#;
    for m in [OPPONENT, no_controller] {
        let Some(got) = judged(&modifiers(m, "null", "null", false)) else {
            return;
        };
        let got = got.expect("lowers");
        assert!(matches!(got[2], CostPart::ReduceGenericBy(_)), "{got:?}");
    }
}

/// A modifier with a colour, two
/// reductions, or the multiply shape the release never writes for a reduction
/// refuses `shape:activation cost modifier`.
#[test]
fn an_unsupported_modifier_refuses() {
    for m in [
        modifiers(ARTIFACT, "\"Blue\"", "null", false),
        modifiers(ARTIFACT, "null", "null", true),
        modifiers(MULTIPLY, "null", "null", false),
    ] {
        let Some(got) = judged(&m) else { return };
        let got = got.expect_err("refuses");
        assert!(
            got.contains(&"shape:activation cost modifier".to_owned()),
            "{got:?}"
        );
    }
}

/// The amount of a conditional reduction: a constant.
const TWO: &str = r#"{"kind":"Constant","args":2}"#;

/// "An opponent controls `n` or more artifacts": the bound opponent's count
/// of the shared battlefield, compared with a constant.
fn opponent_controls(players: &str, comparison: &str, n: i32) -> String {
    const SHAPE: &str = r#"{"kind":"ExistsPlayer","args":{"binding":0,"players":PLAYERS,
        "condition":{"kind":"Compare","args":{
          "left":{"kind":"CountObjects","args":{"kind":"Zone","args":{
            "filter":{"kind":"AllOf","args":[
                {"kind":"CardType","args":"Artifact"},
                {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"Bound","args":0}}}
            ]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}},
          "test":{"kind":"Compare","args":{"comparison":"CMP",
            "value":{"kind":"Constant","args":N}}}}}}}"#;
    SHAPE
        .replace("PLAYERS", players)
        .replace("CMP", comparison)
        .replace("\"args\":N", &format!("\"args\":{n}"))
}

const OPPONENTS: &str = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;

/// CR 601.2f, 118.7: "costs {2} less to activate if an opponent controls
/// three or more artifacts" lowers to one `ReduceGenericIf` part, pushed
/// after the printed parts, with the bound player's leaf removed.
#[test]
fn a_conditional_reduction_lowers_to_a_reduce_generic_if_part() {
    let cond = opponent_controls(OPPONENTS, "GreaterOrEqual", 3);
    let Some(got) = judged(&modifiers(TWO, "null", &cond, false)) else {
        return;
    };
    let got = got.expect("lowers");
    assert_eq!(got.len(), 3, "mana, tap, and the reduction last");
    assert_eq!(
        got[2],
        CostPart::ReduceGenericIf {
            amount: 2,
            opponent_controls: (3, Filter::Type(CardType::Artifact)),
        }
    );
}

/// A condition that is not "an opponent controls at least K", an amount that
/// is not a constant, or a count of zero refuses `shape:conditional
/// activation reduction`.
#[test]
fn an_unsupported_conditional_reduction_refuses_by_name() {
    let you = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
    for (amount, cond) in [
        (TWO, r#"{"kind":"Compare","args":{}}"#.to_owned()),
        (TWO, opponent_controls(OPPONENTS, "Equal", 3)),
        (TWO, opponent_controls(OPPONENTS, "GreaterOrEqual", 0)),
        (TWO, opponent_controls(you, "GreaterOrEqual", 3)),
        (ARTIFACT, opponent_controls(OPPONENTS, "GreaterOrEqual", 3)),
    ] {
        let Some(got) = judged(&modifiers(amount, "null", &cond, false)) else {
            return;
        };
        let got = got.expect_err("refuses");
        assert!(
            got.contains(&"shape:conditional activation reduction".to_owned()),
            "{got:?}"
        );
    }
}

/// "An opponent controls four or more nonbasic lands": the counted filter
/// holds a negated supertype, which the engine's leg tests like any other
/// leaf of its filter signature.
fn opponent_nonbasic_lands(n: i32) -> String {
    r#"{"kind":"ExistsPlayer","args":{"binding":0,"players":OPPONENTS,
        "condition":{"kind":"Compare","args":{
          "left":{"kind":"CountObjects","args":{"kind":"Zone","args":{
            "filter":{"kind":"AllOf","args":[
                {"kind":"CardType","args":"Land"},
                {"kind":"Not","args":{"kind":"Supertype","args":"Basic"}},
                {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"Bound","args":0}}}
            ]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}},
          "test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual",
            "value":{"kind":"Constant","args":N}}}}}}}"#
        .replace("OPPONENTS", OPPONENTS)
        .replace("\"args\":N", &format!("\"args\":{n}"))
}

/// CR 601.2f, 118.7, 205.4: "costs {4} less to activate if an opponent
/// controls four or more nonbasic lands" lowers to one `ReduceGenericIf`
/// whose counted filter is a land that is not basic.
#[test]
fn a_nonbasic_land_count_lowers_to_a_reduce_generic_if_part() {
    let cond = opponent_nonbasic_lands(4);
    let Some(got) = judged(&modifiers(
        r#"{"kind":"Constant","args":4}"#,
        "null",
        &cond,
        false,
    )) else {
        return;
    };
    let got = got.expect("lowers");
    assert_eq!(
        got[2],
        CostPart::ReduceGenericIf {
            amount: 4,
            opponent_controls: (
                4,
                Filter::AllOf(vec![
                    Filter::Type(CardType::Land),
                    Filter::Not(Box::new(Filter::Supertype(Supertype::Basic))),
                ])
            ),
        }
    );
}

/// A `Scoped` graveyard ability `{4}{B}{B}` whose body is a `Move` of its
/// source onto the battlefield with `counters` (the release's arrival
/// shape) and whose cost is reduced by {4} while an opponent controls four
/// or more nonbasic lands.
fn yard_face(counters: &str) -> FaceRec {
    let mut f = face("[]");
    let mods = modifiers(
        r#"{"kind":"Constant","args":4}"#,
        "null",
        &opponent_nonbasic_lands(4),
        false,
    );
    f.card = json(&format!(
        r#"{{"characteristics":{{"card_types":["Artifact"],"color_indicator":[],"defense":null,"loyalty":null,
            "mana_cost":[{{"Generic":2}}],"power_toughness":null,"subtypes":[],"supertypes":[]}},
          "name":"Test","schema_version":235,
          "abilities":[{{"kind":"Scoped","args":{{"condition":null,"zones":["Graveyard"],"ability":
            {{"kind":"Activated","args":{{"origin":"Ordinary",
              "announcement":{{"modes":null,"targets":[]}},
              "cost":{{"parts":[{{"Mana":[{{"Generic":4}},{{"Color":"Black"}},{{"Color":"Black"}}]}}]}},
              "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":{mods},"once":false,"once_each_turn":false,"sorcery":false}},
              "body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Move","args":{{
                "objects":{{"kind":"One","args":{{"kind":"Source"}}}},"qualifiers":[],
                "destination":{{"Battlefield":{{"arrival":{{"controller":null,"counters":{counters},"states":[],"tapped":false}},
                  "controller":{{"Player":{{"kind":"AbilityController"}}}}}}}}}}}},"result":4294967295}}}}]}}}}}}}}}}]}}"#
    ));
    f
}

/// CR 400.6, 110.2a, 122.6, 113.6b: the graveyard ability returns its source
/// with +1/+1 counters (`PutOntoBattlefieldWithCounters`), and its cost carries
/// the conditional reduction; an unsupported counter kind or multi-counter
/// arrival refuses.
#[test]
fn a_graveyard_return_with_a_counter_lowers() {
    let Some(dir) = ogram::default_dir() else {
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    for (counters, want) in [
        (
            r#"[[{"PowerToughness":[1,1]},{"kind":"Constant","args":1}]]"#,
            Effect::PutWithCounter {
                set: ObjSet::One(ObjRef::Source),
                counter: Counter::PlusOne,
            },
        ),
        (
            r#"[[{"PowerToughness":[1,1]},{"kind":"Constant","args":2}]]"#,
            Effect::PutOntoBattlefieldWithCounters {
                set: ObjSet::One(ObjRef::Source),
                controller: PlayerRef::You,
                tapped: false,
                counter: Counter::PlusOne,
                count: Num::Fixed(2),
            },
        ),
    ] {
        let l = lower::judge(&schema, &yard_face(counters)).expect("lowers");
        let [Ability::Scoped(x)] = &l.card.abilities[..] else {
            panic!("one scoped ability");
        };
        let Ability::Activated { cost, body, .. } = &x.ability else {
            panic!("activated");
        };
        assert!(matches!(
            cost.parts[1],
            CostPart::ReduceGenericIf { amount: 4, .. }
        ));
        assert_eq!(body.effects, [want]);
    }
    for (bad, want) in [
        (
            r#"[[{"PowerToughness":[3,3]},{"kind":"Constant","args":1}]]"#,
            "CounterKind::PowerToughness",
        ),
        (
            r#"[[{"PowerToughness":[1,1]},{"kind":"Constant","args":1}],[{"PowerToughness":[-1,-1]},{"kind":"Constant","args":1}]]"#,
            "shape:arrival",
        ),
    ] {
        let got = lower::judge(&schema, &yard_face(bad)).expect_err("refuses");
        assert!(got.contains(&want.to_owned()), "{got:?}");
    }
}

/// The amount: each Vampire permanent the activator controls.
const VAMPIRE: &str = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{
    "filter":{"kind":"AllOf","args":[
        {"kind":"Subtype","args":"Vampire"},
        {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}
    ]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}}"#;

/// CR 601.2f, 118.7, 207.2c: an activated ability wrapped in a presentation
/// node (reminder text or ability word) keeps its generic reduction per
/// subtype you control, never silently dropping the modifier.
#[test]
fn a_presented_subtype_reduction_lowers_to_reduce_generic_each() {
    let Some(dir) = ogram::default_dir() else {
        println!("activate_reduce: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let mods = modifiers(VAMPIRE, "null", "null", false);
    let mut f = face("[]");
    f.card = json(&format!(
        r#"{{"characteristics":{{"card_types":["Land"],"color_indicator":[],"defense":null,"loyalty":null,
            "mana_cost":null,"power_toughness":null,"subtypes":[],"supertypes":[]}},
          "name":"Test","schema_version":240,
          "abilities":[{{"kind":"WithPresentation","args":{{"label":null,"reminder":true,"ability":
            {{"kind":"Activated","args":{{"origin":"Ordinary",
              "announcement":{{"modes":null,"targets":[]}},
              "cost":{{"parts":[{{"Mana":[{{"Generic":5}}]}},"TapSymbol"]}},
              "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":{mods},"once":false,"once_each_turn":false,"sorcery":false}},
              "body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"GainLife","args":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},"amount":{{"kind":"Constant","args":1}}}}}},"result":4294967295}}}}]}}}}}}}}}}]}}"#
    ));
    let lowered = lower::judge(&schema, &f).expect("lowers");
    let [Ability::Activated { cost, .. }] = &lowered.card.abilities[..] else {
        panic!("expected one activated ability");
    };
    assert_eq!(cost.parts.len(), 3, "mana, tap, and the reduction last");
    assert_eq!(
        cost.parts[2],
        CostPart::ReduceGenericEach {
            per: 1,
            filter: Filter::Subtype("Vampire".to_owned()),
        }
    );
}

/// CR 601.2f, 118.7, 702.6a, 207.2c: an Equip ability with a per-Equipment
/// reduction modifier wrapped in a presentation node lowers to `EquipWhere`
/// carrying the `ReduceGenericEach` part, never plain `Equip` with the
/// reduction dropped.
#[test]
fn a_presented_equip_reduction_lowers_to_equip_where_with_reduce_each() {
    let Some(dir) = ogram::default_dir() else {
        println!("activate_reduce: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let other_equip = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{
        "filter":{"kind":"AllOf","args":[
            {"kind":"Subtype","args":"Equipment"},
            {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}},
            {"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}}
        ]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}}"#;
    let mods = modifiers(other_equip, "null", "null", false);
    let mut f = face("[]");
    f.card = json(&format!(
        r#"{{"characteristics":{{"card_types":["Artifact"],"color_indicator":[],"defense":null,"loyalty":null,
            "mana_cost":[{{"Generic":2}}],"power_toughness":null,"subtypes":["Equipment"],"supertypes":[]}},
          "name":"Test","schema_version":240,
          "abilities":[{{"kind":"WithPresentation","args":{{"label":null,"reminder":true,"ability":
            {{"kind":"Activated","args":{{"origin":"Equip",
              "announcement":{{"modes":null,"targets":[{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},
                "distribute":null,"filter":{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},{{"kind":"ControlledBy","args":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}]}},
                "kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},"players":null,"slot":0}}]}},
              "cost":{{"parts":[{{"Mana":[{{"Generic":3}}]}}]}},
              "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":{mods},"once":false,"once_each_turn":false,"sorcery":true}},
              "body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Attach","args":{{"attachments":{{"kind":"One","args":{{"kind":"Source"}}}},"host":{{"kind":"Target","args":{{"index":0,"slot":0}}}}}}}},"result":4294967295}}}}]}}}}}}}}}}]}}"#
    ));
    let lowered = lower::judge(&schema, &f).expect("lowers");
    let [Ability::Keyword(Keyword::EquipWhere { cost, .. })] = &lowered.card.abilities[..] else {
        panic!("expected EquipWhere, got {:?}", lowered.card.abilities);
    };
    assert_eq!(cost.parts.len(), 2, "mana and the reduction");
    assert_eq!(
        cost.parts[1],
        CostPart::ReduceGenericEach {
            per: 1,
            filter: Filter::AllOf(vec![
                Filter::Subtype("Equipment".to_owned()),
                Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
            ]),
        }
    );
}
