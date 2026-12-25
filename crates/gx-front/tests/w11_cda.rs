//! The cda family (`gx_front::lower::cda`): each change kind lowers to its
//! `Cda` and a constant-free size refuses by name (CR 604.3, 613.1d, 613.1e,
//! 613.1f, 613.4a, 613.4b). The cda family edits this file alone.

gx_alloc::install!();

use gx_front::json;
use gx_front::lower::{cda, families};
use gx_ir::cda::{Cda, CdaChange, Mode, Types};
use gx_ir::change::Change;
use gx_ir::filter::{CardType, Colour};

fn lower(text: &str) -> Result<CdaChange, String> {
    let v = json::parse(text.as_bytes()).expect("json");
    match cda::change(&v).expect("the family takes the kind")? {
        Change::Cda(x) => {
            assert!(!x.cda, "a continuous change is not a CDA");
            Ok(x.change)
        }
        _ => panic!("not a Cda change"),
    }
}

fn k(kind: &str, args: &str) -> String {
    format!(r#"{{"kind":"{kind}","args":{args}}}"#)
}

fn konst(n: i64) -> String {
    format!(r#"{{"kind":"Constant","args":{n}}}"#)
}

#[test]
fn registered_with_its_kinds() {
    let f = families::ALL
        .iter()
        .find(|f| f.name == "cda")
        .expect("registered");
    assert_eq!(f.kinds, cda::KINDS);
    assert!(families::lowered("Change::Colors"));
    assert!(families::lowered("Change::ReplaceCardTypes"));
    assert!(families::lowered("Change::AllCreatureTypes"));
    assert!(families::lowered("SubtypeReplacement::Creature"));
    assert!(families::lowered("SubtypeReplacement::Land"));
    assert!(families::lowered("SubtypeEdit::Add[NonCreature]"));
    assert!(families::lowered("SubtypeEdit::Remove"));
    assert!(families::lowered("SubtypeReplacement::Artifact"));
    assert!(!families::lowered("SubtypeReplacement::Enchantment"));
    assert!(!families::lowered("SubtypeEdit::Clear"));
    assert!(families::lowered("StaticKind::CharacteristicDefining"));
}

/// CR 205.1a, 205.1b, 205.4b, 613.4d: what is taken away, the subtypes that are not
/// creature types, and the switch, each its own change.
#[test]
fn removed_types_other_subtypes_and_the_switch_lower() {
    let names = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        lower(&k("RemoveCardType", r#""Creature""#)),
        Ok(CdaChange::RemoveTypes(vec![CardType::Creature]))
    );
    assert_eq!(
        lower(&k("RemoveSupertype", r#""Snow""#)),
        Ok(CdaChange::RemoveSupertypes(vec![gx_front::ir::filter::Supertype::Snow]))
    );
    assert_eq!(
        lower(&k("SwitchPowerToughness", "null")),
        Ok(CdaChange::SwitchPt)
    );
    for (edit, want) in [
        (
            r#"{"Add":["Forest"]}"#,
            CdaChange::LandTypes { mode: Mode::Add, types: names(&["Forest"]) },
        ),
        (
            r#"{"Add":["Food"]}"#,
            CdaChange::OtherTypes { mode: Mode::Add, types: names(&["Food"]) },
        ),
        (
            r#"{"Replace":{"Artifact":["Treasure"]}}"#,
            CdaChange::OtherTypes { mode: Mode::Set, types: names(&["Treasure"]) },
        ),
        (
            r#"{"Remove":["Equipment"]}"#,
            CdaChange::RemoveSubtypes(names(&["Equipment"])),
        ),
    ] {
        assert_eq!(lower(&k("Subtypes", edit)), Ok(want), "{edit}");
    }
    assert_eq!(
        lower(&k("Subtypes", r#"{"Add":["Elf","Food"]}"#)),
        Err("shape:mixed subtypes".to_owned())
    );
}

#[test]
fn types_lower_to_layer_four_changes() {
    assert_eq!(
        lower(&k("AddCardType", r#""Artifact""#)),
        Ok(CdaChange::AddTypes(vec![CardType::Artifact]))
    );
    assert_eq!(
        lower(&k("SetCardTypes", r#"["Artifact","Creature"]"#)),
        Ok(CdaChange::SetTypes(vec![
            CardType::Artifact,
            CardType::Creature
        ]))
    );
    assert_eq!(
        lower(&k("ReplaceCardTypes", r#"["Enchantment"]"#)),
        Ok(CdaChange::SetTypes(vec![CardType::Enchantment]))
    );
    assert_eq!(
        lower(&k("AddCardType", r#""Nope""#)),
        Err("CardType::Nope".into())
    );
}

#[test]
fn creature_types_set_add_listed_and_all() {
    // CR 702.73a: all creature types.
    assert_eq!(
        lower(r#"{"kind":"AllCreatureTypes"}"#),
        Ok(CdaChange::CreatureTypes {
            mode: Mode::Set,
            set: Types::All
        })
    );
    assert_eq!(
        lower(&k("Subtypes", r#"{"Add":["Stub","Bear"]}"#)),
        Ok(CdaChange::CreatureTypes {
            mode: Mode::Add,
            set: Types::Listed(vec!["Stub".into(), "Bear".into()]),
        })
    );
    assert_eq!(
        lower(&k("Subtypes", r#"{"Replace":{"Creature":["Stub"]}}"#)),
        Ok(CdaChange::CreatureTypes {
            mode: Mode::Set,
            set: Types::Listed(vec!["Stub".into()]),
        })
    );
    assert_eq!(
        lower(&k("Subtypes", r#"{"Replace":{"Land":["Forest"]}}"#)),
        Ok(CdaChange::LandTypes {
            mode: Mode::Set,
            types: vec!["Forest".into()],
        })
    );
    // An artifact type replaces those of its own set (CR 205.1a, 205.3g).
    assert_eq!(
        lower(&k("Subtypes", r#"{"Replace":{"Artifact":["Clue"]}}"#)),
        Ok(CdaChange::OtherTypes {
            mode: Mode::Set,
            types: vec!["Clue".into()],
        })
    );
    // A removal takes the named ones only (CR 205.1a).
    assert_eq!(
        lower(&k("Subtypes", r#"{"Remove":["Stub"]}"#)),
        Ok(CdaChange::RemoveSubtypes(vec!["Stub".into()]))
    );
    // Every subtype of a set taken away at once refuses.
    assert_eq!(
        lower(&k("Subtypes", r#"{"Clear":"Land"}"#)),
        Err("shape:creature types".into())
    );
}

#[test]
fn colours_set_add_and_colourless() {
    assert_eq!(
        lower(&k("Colors", r#"{"mode":"Set","colors":["Blue","Red"]}"#)),
        Ok(CdaChange::Colors {
            mode: Mode::Set,
            colours: vec![Colour::U, Colour::R]
        })
    );
    assert_eq!(
        lower(&k("Colors", r#"{"mode":"Set","colors":[]}"#)),
        Ok(CdaChange::Colors {
            mode: Mode::Set,
            colours: vec![]
        })
    );
    assert_eq!(
        lower(&k("Colors", r#"{"mode":"Add","colors":["Green"]}"#)),
        Ok(CdaChange::Colors {
            mode: Mode::Add,
            colours: vec![Colour::G]
        })
    );
    assert_eq!(
        lower(&k(
            "Colors",
            r#"{"mode":"Set","colors":{"kind":"Listed","args":[]}}"#
        )),
        Err("shape:colours".into())
    );
}

#[test]
fn sizes_and_abilities() {
    let pt = format!(r#"{{"power":{},"toughness":{}}}"#, konst(1), konst(1));
    assert_eq!(
        lower(&k("SetBasePowerToughness", &pt)),
        Ok(CdaChange::SetBasePt(1, 1))
    );
    // One side alone (CR 613.4b): the other is null.
    let power = format!(r#"{{"power":{},"toughness":null}}"#, konst(4));
    assert_eq!(
        lower(&k("SetBasePowerToughness", &power)),
        Ok(CdaChange::SetPower(4))
    );
    let toughness = format!(r#"{{"power":null,"toughness":{}}}"#, konst(0));
    assert_eq!(
        lower(&k("SetBasePowerToughness", &toughness)),
        Ok(CdaChange::SetToughness(0))
    );
    assert_eq!(
        lower(r#"{"kind":"RemoveAllAbilities"}"#),
        Ok(CdaChange::LoseAllAbilities)
    );
}

#[test]
fn a_size_that_counts_refuses_by_name() {
    let v = r#"{"kind":"CountObjects","args":{}}"#;
    let pt = format!(r#"{{"power":{v},"toughness":{}}}"#, konst(1));
    assert_eq!(
        lower(&k("SetBasePowerToughness", &pt)),
        Err("shape:variable cda".into())
    );
    let power = format!(r#"{{"power":{v},"toughness":null}}"#);
    assert_eq!(
        lower(&k("SetBasePowerToughness", &power)),
        Err("shape:variable cda".into())
    );
}

#[test]
fn other_kinds_are_left_alone_and_codes_differ() {
    let v = json::parse(br#"{"kind":"Pump","args":{}}"#).expect("json");
    assert!(cda::change(&v).is_none());
    let a = Cda {
        change: CdaChange::SetPower(1),
        cda: false,
    };
    let b = Cda {
        change: CdaChange::SetToughness(1),
        cda: false,
    };
    let c = Cda {
        change: CdaChange::SetPower(1),
        cda: true,
    };
    assert_ne!(a.code(), b.code());
    assert_ne!(a.code(), c.code());
}
