//! A `*/N` card's counted power (CR 208.2a, 604.3, 613.4a): a
//! characteristic-defining `CdaChange::SetPowerCount` over its own source
//! compiles to the layer-7a part `Op::SetPowerCount`, whose `arg` is packed as
//! a counted size's; over any other subject, or as a resolved effect, it
//! refuses `engine:cda count`. Hand-built IR only.

gx_alloc::install!();

use gx_compile::cda;
use gx_compile::filter::Subtypes;
use gx_compile::layout::types;
use gx_compile::statics::{Op, Scope};
use gx_ir::cda::{Cda, CdaChange};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value;

/// "The number of instant and sorcery cards in your graveyard".
fn yard_spells() -> Value {
    Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::AnyOf(vec![
            Filter::Type(CardType::Instant),
            Filter::Type(CardType::Sorcery),
        ]),
    }))
}

fn power_cda(cda: bool) -> Cda {
    Cda {
        change: CdaChange::SetPowerCount(yard_spells()),
        cda,
    }
}

fn self_scope() -> Scope {
    Scope {
        self_only: true,
        ..Scope::default()
    }
}

#[test]
fn a_counted_power_compiles_to_the_power_only_part() {
    let st = Subtypes::default();
    let row = cda::part(&power_cda(true), &self_scope(), &st).expect("the counted power compiles");
    assert_eq!(
        row.op,
        Op::SetPowerCount(
            u64::from(types::INSTANT | types::SORCERY) | cda::COUNT_YARD | cda::REL_YOU
        ),
        "CR 208.2a: power alone, the same count a counted size packs"
    );
}

#[test]
fn a_counted_power_over_other_objects_or_resolved_refuses() {
    let st = Subtypes::default();
    let err = cda::part(&power_cda(true), &Scope::default(), &st).expect_err("not its own");
    assert_eq!(err, "engine:cda count");
    let err = cda::part(&power_cda(false), &self_scope(), &st).expect_err("not a CDA");
    assert_eq!(err, "engine:cda count");
    assert_eq!(
        cda::effect_op(&power_cda(false), &st).expect_err("no resolved counted power"),
        "engine:cda count"
    );
}
