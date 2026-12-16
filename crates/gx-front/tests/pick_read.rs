//! A permanent chosen during resolution and read by a later instruction
//! (`gx_front::lower::lanes::pick_read`, CR 608.2c, 608.2d): `ChooseObjects`
//! whose result a `Result` after it names lowers to `Effect::ChoosePermanent`,
//! and each read to `ObjRef::Picked(n)`. All samples are hand-written JSON in
//! the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{ObjRef, PlayerRef};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// A spell that chooses one creature of `@filter@`'s set (count `@count@`),
/// then has it deal damage to target creature equal to its power.
const SPELL: &str = r#"{"kind":"Spell","args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"kind":"Constant","args":1}},"distribute":null,"filter":{"kind":"CardType","args":"Creature"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}]},"body":{"instructions":[
{"kind":"Effect","args":{"result":@result@,"operation":{"kind":"ChooseObjects","args":{"constraints":[],"count":@count@,"objects":{"kind":"Zone","args":{"filter":{"kind":"CardType","args":"Creature"},"kind":"Permanent","scope":{"Shared":"Battlefield"}}},"player":{"kind":"AbilityController"}}}}},
{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"DealDamage","args":{"additional":[],"amount":{"kind":"ObjectProperty","args":{"information":"CurrentOrLastKnown","object":{"kind":"Result","args":{"index":0,"phase":"After","result":@read@}},"property":"Power"}},"preventable":true,"recipients":{"kind":"Objects","args":{"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}}},"rider":null,"source":{"kind":"Result","args":{"index":0,"phase":"After","result":@read@}}}}}}]}}}"#;

fn spell(count: &str, result: u32, read: u32) -> Value {
    json(
        &SPELL
            .replace("@count@", count)
            .replace("@result@", &result.to_string())
            .replace("@read@", &read.to_string()),
    )
}

const ONE: &str = r#"{"AsManyAsCan":{"kind":"Constant","args":1}}"#;

/// CR 608.2c, 608.2d: the pick is one effect and the damage's source and
/// amount read the pick, not the spell.
#[test]
fn a_pick_read_later_lowers_to_one_pick_and_reads_of_it() {
    let Ok(Ability::Spell(body)) = ability::ability(&spell(ONE, 0, 0)) else {
        panic!("the spell lowers");
    };
    let [Effect::ChoosePermanent(player, _), Effect::DamageFrom { source, .. }] =
        body.effects.as_slice()
    else {
        panic!("a pick then a damage from it, got {:?}", body.effects);
    };
    assert_eq!(*player, PlayerRef::You);
    assert_eq!(*source, ObjRef::Picked(0));
}

/// A pick nothing reads, or one that is not a single object, keeps its refusal.
#[test]
fn a_pick_nobody_reads_keeps_its_refusal() {
    assert!(ability::ability(&spell(ONE, 0, 7)).is_err());
    let two = r#"{"AsManyAsCan":{"kind":"Constant","args":2}}"#;
    assert!(ability::ability(&spell(two, 0, 0)).is_err());
}
