//! `SubtypeReplacement::Land` lowering (CR 205.3i, 305.7, 613.1d):
//! static abilities and continuous effects replacing a land's subtypes lower to
//! `CdaChange::LandTypes { mode: Mode::Set, .. }`.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::cda::{Cda, CdaChange, Mode};
use gx_front::ir::change::Change;
use gx_front::ir::effect::Effect;
use gx_front::json::{Value, parse};
use gx_front::lower::index::Index;
use gx_front::lower::{cda, families};
use gx_front::ogram::{self, Release};

/// Aura: enchanted land is a Mountain, Forest, and Plains (CR 305.7).
const AURA_TRI_BASIC: &str = "c8f8fbf0-4f51-4a5c-82f9-99917513df6d";
/// Aura: enchanted land is an Island (CR 305.7).
const AURA_ISLAND: &str = "ed11efb6-1423-4ce0-be1d-9e0320124758";
/// Creature: nonbasic lands are Mountains (CR 305.7).
const STATIC_NONBASIC_MOUNTAIN: &str = "6800d01c-345d-4932-a2a4-8df0fb1902f2";
/// Aura: enchanted permanent is a colorless Forest land (CR 305.7, 613.1d).
const AURA_PERMANENT_FOREST_LAND: &str = "7c3944fa-7c86-4979-85a9-86196aa94594";
/// Creature: `{T}`: target land becomes an Island until end of turn (CR 305.7).
const ACTIVATED_EOT_ISLAND: &str = "9a1bc869-08a1-4a70-9c9f-2e02e47cd95b";
/// Creature: activated indefinite land replacement to Forest (CR 305.7).
const ACTIVATED_INDEF_FOREST: &str = "26b0b742-48f7-4ab5-93de-6bd39a7f61ea";

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn land_subtype_replacement_is_registered_and_lowers() {
    assert!(families::lowered("SubtypeReplacement::Land"));
    let v =
        json(r#"{"kind":"Subtypes","args":{"Replace":{"Land":["Mountain","Forest","Plains"]}}}"#);
    assert_eq!(
        cda::change(&v),
        Some(Ok(Change::Cda(Box::new(Cda {
            change: CdaChange::LandTypes {
                mode: Mode::Set,
                types: vec!["Mountain".into(), "Forest".into(), "Plains".into()],
            },
            cda: false,
        }))))
    );
    // Schema PascalCase aliases normalize to CR 205.3i display names.
    let alias = json(r#"{"kind":"Subtypes","args":{"Replace":{"Land":["Urzas","PowerPlant"]}}}"#);
    assert_eq!(
        cda::change(&alias),
        Some(Ok(Change::Cda(Box::new(Cda {
            change: CdaChange::LandTypes {
                mode: Mode::Set,
                types: vec!["Urza's".into(), "Power-Plant".into()],
            },
            cda: false,
        }))))
    );
    // An empty land-type list refuses by shape instead of emitting an empty set.
    let empty = json(r#"{"kind":"Subtypes","args":{"Replace":{"Land":[]}}}"#);
    assert_eq!(cda::change(&empty), Some(Err("shape:land types".into())));

    // Cda::code distinguishes LandTypes from CreatureTypes and across modes/lists.
    let a = Cda {
        change: CdaChange::LandTypes {
            mode: Mode::Set,
            types: vec!["Mountain".into()],
        },
        cda: false,
    };
    let b = Cda {
        change: CdaChange::LandTypes {
            mode: Mode::Add,
            types: vec!["Mountain".into()],
        },
        cda: false,
    };
    let c = Cda {
        change: CdaChange::LandTypes {
            mode: Mode::Set,
            types: vec!["Island".into()],
        },
        cda: false,
    };
    assert_ne!(a.code(), b.code());
    assert_ne!(a.code(), c.code());
}

#[test]
fn release_cards_with_land_subtype_replacement_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("land_subtype_replace: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    for pid in [
        AURA_TRI_BASIC,
        AURA_ISLAND,
        STATIC_NONBASIC_MOUNTAIN,
        AURA_PERMANENT_FOREST_LAND,
        ACTIVATED_EOT_ISLAND,
        ACTIVATED_INDEF_FOREST,
    ] {
        let lowered = ix
            .lower_one(pid)
            .expect("lower_one succeeds")
            .unwrap_or_else(|| panic!("oracle id {pid} should lower"));
        let has_land = lowered.card.abilities.iter().any(|a| {
            let is_land_set = |c: &Change| {
                matches!(
                    c,
                    Change::Cda(x)
                        if !x.cda
                            && matches!(
                                x.change,
                                CdaChange::LandTypes {
                                    mode: Mode::Set,
                                    ..
                                }
                            )
                )
            };
            match a {
                Ability::Static(s) => s.changes.iter().any(is_land_set),
                Ability::Activated { body, .. } | Ability::Spell(body) => body.effects.iter().any(
                    |e| matches!(e, Effect::Continuous(ce) if ce.changes.iter().any(is_land_set)),
                ),
                _ => false,
            }
        });
        assert!(has_land, "{pid} lowered without CdaChange::LandTypes");
    }
}
