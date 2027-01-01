//! Schema PascalCase subtype variants normalize to CR 205.3 display names
//! (`AssemblyWorker` -> `Assembly-Worker`, `TimeLord` -> `Time Lord`, etc.,
//! CR 205.3m, 205.3i) across `SubtypeEdit`, `Filter::Subtype`, token lowering,
//! card characteristics, and other subtype-bearing lowering sites.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability::effects_of;
use gx_front::lower::{cda, effects, filter, lower};
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::cda::{CdaChange, Mode, Types};
use gx_ir::change::Change;
use gx_ir::cost::CostPart;
use gx_ir::effect::Effect;
use gx_ir::filter::Filter;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("valid sample json")
}

fn cda_change(text: &str) -> CdaChange {
    let v = json(text);
    match cda::change(&v)
        .expect("cda takes Subtypes")
        .expect("subtypes lower")
    {
        Change::Cda(c) => c.change,
        other => panic!("unexpected change: {other:?}"),
    }
}

fn face(card_json: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000001".to_owned(),
        face_index: 0,
        layout: "normal".to_owned(),
        pool: true,
        status: "unique".to_owned(),
        readings: 1,
        card: json(card_json),
        printed_pt: "Known".to_owned(),
        meld: None,
        name: "Stub".to_owned(),
    }
}

#[test]
fn subtype_edit_add_and_replace_normalize_creature_types() {
    assert_eq!(
        cda_change(r#"{"kind":"Subtypes","args":{"Add":["AssemblyWorker","TimeLord"]}}"#),
        CdaChange::CreatureTypes {
            mode: Mode::Add,
            set: Types::Listed(vec!["Assembly-Worker".into(), "Time Lord".into()]),
        }
    );
    assert_eq!(
        cda_change(
            r#"{"kind":"Subtypes","args":{"Replace":{"Creature":["Ctan","ElAurian","JemHadar","NaKuhl","Shiar","VauNAkat"]}}}"#
        ),
        CdaChange::CreatureTypes {
            mode: Mode::Set,
            set: Types::Listed(vec![
                "C'tan".into(),
                "El-Aurian".into(),
                "Jem'Hadar".into(),
                "Na'kuhl".into(),
                "Shi'ar".into(),
                "Vau-N'Akat".into(),
            ]),
        }
    );
    let cont = json(
        r#"{"affected":{"Objects":{"kind":"One","args":{"kind":"Source"}}},
            "changes":[{"kind":"Subtypes","args":{"Add":["AssemblyWorker"]}}],
            "duration":"EndOfTurn","evaluation":"Snapshot","source":{"kind":"Source"}}"#,
    );
    let Effect::Continuous(ce) = effects::effect(&cont).expect("continuous effect lowers") else {
        panic!("expected continuous effect");
    };
    assert_eq!(
        ce.changes,
        vec![Change::Cda(Box::new(gx_ir::cda::Cda {
            change: CdaChange::CreatureTypes {
                mode: Mode::Add,
                set: Types::Listed(vec!["Assembly-Worker".into()]),
            },
            cda: false,
        }))]
    );
}

#[test]
fn filter_subtype_normalizes_schema_variants() {
    for (raw, want) in [
        ("AssemblyWorker", "Assembly-Worker"),
        ("TimeLord", "Time Lord"),
        ("Ctan", "C'tan"),
        ("ElAurian", "El-Aurian"),
        ("JemHadar", "Jem'Hadar"),
        ("NaKuhl", "Na'kuhl"),
        ("Shiar", "Shi'ar"),
        ("VauNAkat", "Vau-N'Akat"),
        ("PowerPlant", "Power-Plant"),
        ("Urzas", "Urza's"),
        // Idempotent on already-normalized CR 205.3 names and plain single-word names.
        ("Assembly-Worker", "Assembly-Worker"),
        ("Time Lord", "Time Lord"),
        ("Bear", "Bear"),
    ] {
        let v = json(&format!(r#"{{"kind":"Subtype","args":"{raw}"}}"#));
        assert_eq!(
            filter::filter(&v),
            Ok(Filter::Subtype(want.to_owned())),
            "raw={raw}"
        );
    }
}

#[test]
fn token_lowering_normalizes_subtypes_and_amass() {
    let tok = json(
        r#"{"kind":"CreateTokens","args":{"entry":{"controller":null,"counters":[],
            "states":[],"tapped":false},"players":{"args":{"kind":"AbilityController"},"kind":"One"},
            "tokens":[{"amount":{"args":1,"kind":"Constant"},"recipe":{"Defined":{"abilities":[],
            "abilities_of":null,"card_types":["Artifact","Creature"],"chosen_color":false,
            "chosen_creature_type":false,"colors":[],"name":"FromSubtypes","power_toughness":[
            {"args":2,"kind":"Constant"},{"args":2,"kind":"Constant"}],"subtypes":["AssemblyWorker"],
            "supertypes":[]}},"words":"CreatingEffect"}]}}"#,
    );
    let made_effs = effects_of(&tok).expect("token lowers");
    let [Effect::CreateTokens(made)] = made_effs.as_slice() else {
        panic!("expected CreateTokens");
    };
    assert_eq!(made.face.subtypes, ["Assembly-Worker"]);
    assert_eq!(made.face.name(), "Assembly-Worker Token");

    let amass = json(
        r#"{"kind":"Keyword","args":{"actor":{"kind":"One","args":{"kind":"AbilityController"}},
            "action":{"Amass":{"amount":{"kind":"Constant","args":2},"creature_type":"TimeLord"}}}}"#,
    );
    let effs = effects_of(&amass).expect("amass lowers");
    assert_eq!(effs.len(), 2);
    let Effect::If { then, .. } = &effs[0] else {
        panic!("expected If");
    };
    let [Effect::CreateTokens(army)] = then.as_slice() else {
        panic!("expected CreateTokens");
    };
    assert_eq!(army.face.subtypes, ["Time Lord", "Army"]);
    assert!(matches!(
        &effs[1],
        Effect::Amass { subtype, .. } if subtype == "Time Lord"
    ));
}

/// CR 701.47a: the player who is told to amass does it: the controller of a target makes the token and
/// puts the counters on an Army of theirs. A player whose Armies no filter names refuses by name.
#[test]
fn an_amass_of_another_player_is_theirs() {
    use gx_ir::filter::{ObjRef, PlayerRef};
    let by = |actor: &str| {
        effects_of(&json(&format!(
            r#"{{"kind":"Keyword","args":{{"actor":{{"kind":"One","args":{actor}}},
            "action":{{"Amass":{{"amount":{{"kind":"Constant","args":2}},"creature_type":"Zombie"}}}}}}}}"#
        )))
    };
    let target = r#"{"kind":"Target","args":{"index":0,"slot":0}}"#;
    let effs = by(&format!(r#"{{"kind":"ControllerOf","args":{target}}}"#)).expect("lowers");
    let theirs = PlayerRef::ControllerOf(ObjRef::Target(0));
    let Effect::If { then, .. } = &effs[0] else {
        panic!("expected If");
    };
    assert!(matches!(&then[..], [Effect::CreateTokens(k)] if k.who == theirs));
    assert!(matches!(&effs[1], Effect::Amass { who, .. } if *who == theirs));
    let r = by(target);
    assert!(format!("{r:?}").contains("amass actor"), "{r:?}");
}

#[test]
fn card_characteristics_and_other_subtype_sites_normalize() {
    let creature = lower(&face(
        r#"{"characteristics":{"card_types":["Creature"],"supertypes":[],
            "subtypes":["AssemblyWorker","TimeLord"],"mana_cost":null,"power_toughness":[2,2]},
            "abilities":[
                {"kind":"Mechanic","args":{"mechanic":"Affinity","cost":null,"amount":null,
                    "filter":{"kind":"Subtype","args":"AssemblyWorker"}}},
                {"kind":"Activated","args":{"origin":"Ordinary","limits":{"activators":null,
                    "condition":null,"keyword":null,"modifiers":[],"once":false,
                    "once_each_turn":false,"sorcery":false},
                    "cost":{"parts":[{"Behold":{"count":{"kind":"Constant","args":1},
                        "what":{"kind":"Term","args":{"family":"CardsInHand",
                            "form":"IsCreatureType","operands":[{"kind":"Vocabulary",
                                "args":{"family":"CreatureType","form":"TimeLord"}}]}}}}]},
                    "body":{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"Draw",
                        "args":{"amount":{"kind":"Constant","args":1},
                            "players":{"kind":"One","args":{"kind":"AbilityController"}}}}}}]}}}
            ]}"#,
    ))
    .expect("creature lowers");
    assert_eq!(creature.subtypes, ["Assembly-Worker", "Time Lord"]);
    assert!(creature.abilities.iter().any(|a| matches!(
        a,
        Ability::Casting(c) if matches!(c.as_ref(), Casting::AffinitySubtype(s) if s == "Assembly-Worker")
    )));
    assert!(creature.abilities.iter().any(|a| matches!(
        a,
        Ability::Activated { cost, .. }
            if cost.parts.contains(&CostPart::Behold(Filter::Subtype("Time Lord".to_owned()), 1))
    )));

    let land = lower(&face(
        r#"{"characteristics":{"card_types":["Land"],"supertypes":[],
            "subtypes":["Urzas","PowerPlant"],"mana_cost":null,"power_toughness":null},
            "abilities":[]}"#,
    ))
    .expect("land lowers");
    assert_eq!(land.subtypes, ["Urza's", "Power-Plant"]);
}
