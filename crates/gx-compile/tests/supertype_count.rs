//! Counts that name a supertype (CR 205.4, "each basic land you control", "each
//! snow permanent"): the walk's `ext` word carries the supertype bits and the
//! `arg` stays as it is. Hand-built IR.

gx_alloc::install!();

use gx_compile::count::{REL_YOU, packed};
use gx_compile::filter::Subtypes;
use gx_compile::layout::types::LAND;
use gx_ir::filter::{CardType, Filter, ObjSet, Supertype, Zone};
use gx_ir::value::Value;
use gx_prog::count::EXT_SUPERTYPES;

fn count_of(parts: Vec<Filter>) -> Value {
    Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(parts),
    }))
}

#[test]
fn basic_lands_you_control_set_the_basic_ext_bit() {
    let v = count_of(vec![
        Filter::Permanent,
        Filter::Supertype(Supertype::Basic),
        Filter::Type(CardType::Land),
        Filter::Controller(gx_ir::filter::Relation::You),
    ]);
    let (arg, ext) = packed(&v, &Subtypes::default()).expect("packs");
    assert_eq!(arg, u64::from(LAND) | REL_YOU);
    assert_eq!(ext, 1);
    // The plain `arg` reader refuses a count it cannot read whole.
    assert_eq!(gx_compile::count::arg(&v, &Subtypes::default()), None);
}

#[test]
fn snow_permanents_set_the_snow_ext_bit() {
    let v = count_of(vec![Filter::Permanent, Filter::Supertype(Supertype::Snow)]);
    let (arg, ext) = packed(&v, &Subtypes::default()).expect("packs");
    assert_eq!(arg, 0);
    assert_eq!(ext, 1 << 3);
    assert_eq!(ext & !EXT_SUPERTYPES, 0);
}

#[test]
fn a_count_with_no_supertype_has_ext_zero() {
    let v = count_of(vec![Filter::Permanent, Filter::Type(CardType::Land)]);
    let (_, ext) = packed(&v, &Subtypes::default()).expect("packs");
    assert_eq!(ext, 0);
}
