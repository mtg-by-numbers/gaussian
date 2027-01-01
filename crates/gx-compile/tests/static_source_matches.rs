//! "As long as this has four or more counters" (CR 611.3a, 122.1): a static
//! gated on `StaticCond::SourceMatches` compiles to the `SOURCE_MATCHES` code
//! with the source's filter beside the row, and refuses by name where the
//! walk's read of the source would not be final (CR 613.1, 613.8). Invented
//! statics only (no card data).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::statics::{StaticRow, cond, row};
use gx_ir::cda::{Cda, CdaChange};
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{CardType, Filter, Prop};
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_ir::value::{Cmp, Value};

fn pump() -> Change {
    Change::Pump {
        power: Amount::Fixed(1),
        toughness: Amount::Fixed(1),
    }
}

fn compile(change: Change, source: Filter) -> Result<StaticRow, String> {
    let s = StaticAbility {
        scope: Scope::This,
        changes: vec![change],
        cond: Some(StaticCond::SourceMatches(Box::new(source))),
    };
    row(&s, &Subtypes::default(), &mut Vec::new())
}

fn counters(n: i32) -> Filter {
    Filter::Counters {
        kind: gx_ir::effect::Counter::EachKind,
        cmp: Cmp::Ge,
        value: Value::Fixed(n),
    }
}

/// CR 122.1: the counter test rides beside the row under its own code, and
/// holds in any layer: counters are no characteristic the static writes.
#[test]
fn a_source_counter_test_is_its_own_code_with_its_filter() {
    let r = compile(pump(), counters(4)).expect("compiles");
    assert_eq!(r.cond, cond::SOURCE_MATCHES);
    assert_eq!(r.arg, (0, 0));
    assert!(r.cond_filter.expect("the filter rides on the row").reads_counters());
    let add = Change::Cda(Box::new(Cda {
        change: CdaChange::AddTypes(vec![CardType::Artifact]),
        cda: false,
    }));
    assert!(compile(add, counters(4)).is_ok());
}

/// CR 613.8: a characteristic test of a source whose static changes types
/// could read its own output, so it refuses.
#[test]
fn a_type_test_on_a_type_change_refuses() {
    let add = Change::Cda(Box::new(Cda {
        change: CdaChange::AddTypes(vec![CardType::Artifact]),
        cda: false,
    }));
    assert_eq!(
        compile(add, Filter::Type(CardType::Creature)).err().as_deref(),
        Some("engine:static source matches layer")
    );
}

/// A test of power is no characteristic a gate may read (CR 613.8).
#[test]
fn a_power_test_refuses() {
    let f = Filter::Compare(Prop::Power, Cmp::Ge, Value::Fixed(4));
    assert_eq!(
        compile(pump(), f).err().as_deref(),
        Some("engine:static source matches reads characteristic")
    );
}

/// CR 611.3a, 120.3: a test of the source's this-turn history rides beside the
/// row under the same code; the view reads the flag and walks again when it moves.
#[test]
fn a_source_history_test_compiles_with_its_filter() {
    for f in [
        Filter::WasDealtDamageThisTurn,
        Filter::DealtDamageThisTurn,
        Filter::EnteredThisTurn,
        Filter::AttackedThisTurn,
    ] {
        let r = compile(pump(), f).expect("compiles");
        assert_eq!(r.cond, cond::SOURCE_MATCHES);
        assert!(r.cond_filter.expect("the filter rides on the row").reads_turn_history());
    }
}

/// CR 611.3a: history does not open the other reads. A chosen value or the
/// combat's unblocked test still refuses, named by what it reads.
#[test]
fn a_choice_or_combat_read_still_refuses() {
    assert_eq!(
        compile(pump(), Filter::ChosenType).err().as_deref(),
        Some("engine:static source matches reads choice")
    );
    assert_eq!(
        compile(pump(), Filter::Unblocked).err().as_deref(),
        Some("engine:static source matches reads defender")
    );
}
