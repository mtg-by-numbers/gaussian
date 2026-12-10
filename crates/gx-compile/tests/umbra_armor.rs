//! Compilation of `Repl::UmbraArmor` (CR 702.89a, 614.1a) into its
//! `ReplDef` row keyed on the destruction of the enchanted permanent.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_compile::replace as c;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::{Ability, Repl};
use gx_ir::card::Card;
use gx_ir::filter::CardType;
use gx_ir::keyword::{Hosts, Keyword};

/// Real Aura with enchant creature, +1/+1 & first strike, and umbra armor (CR 702.89a).
const UMBRA_AURA_W: &str = "354affb3-1be7-4a9e-91da-2989eb54f62d";

#[test]
fn umbra_armor_compiles_to_host_destroy_row() {
    let st = Subtypes::default();
    let card = Card {
        types: vec![CardType::Enchantment],
        subtypes: vec!["Aura".to_owned()],
        abilities: vec![
            Ability::Keyword(Keyword::Enchant(Hosts {
                types: 1 << CardType::Creature as u16,
                controller: None,
            })),
            Ability::Replacement(Repl::UmbraArmor),
        ],
        ..Card::default()
    };
    let row = compile(&card, &st).expect("umbra armor aura compiles");
    assert_eq!(
        row.repl,
        vec![c::ReplDef {
            kind: c::kind::ZONE_MOVE,
            zq: c::DIE,
            qualifier: c::qual::DESTROYED,
            class: c::class::OTHER,
            flags: 0,
            routine: c::routine::code(c::routine::UMBRA_ARMOR, 0),
            affected: c::filter::HOST,
            source: c::filter::ANY,
        }]
    );
}

#[test]
fn real_umbra_armor_face_compiles() {
    let Some(dir) = ogram::default_dir() else {
        println!("umbra_armor: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    let st = Subtypes::default();
    let lowered = ix
        .lower_one(UMBRA_AURA_W)
        .expect("lower_one succeeds")
        .expect("umbra armor face lowers");
    let row = compile(&lowered.card, &st).expect("umbra armor face compiles");
    assert!(
        row.repl.iter().any(|d| {
            d.kind == c::kind::ZONE_MOVE
                && d.zq == c::DIE
                && d.qualifier == c::qual::DESTROYED
                && d.affected == c::filter::HOST
                && d.routine == c::routine::code(c::routine::UMBRA_ARMOR, 0)
        }),
        "expected umbra armor row in {:?}",
        row.repl
    );
}
