//! The turn-bound casting record (`gx_compile::casting`): one
//! `gx_ir::casting::Casting::OnlyAfterTurn(n)` becomes one `prog::Casting`
//! whose `min_turns` is `n` (CR 601.3, 117.1a); a second turn bound on the
//! same face is refused, and so is a bound below the second turn.

gx_alloc::install!();

use gx_compile::casting::{self, Rows};
use gx_compile::filter::Subtypes;
use gx_ir::casting::Casting;

fn row(x: &Casting) -> Result<Rows, String> {
    let mut rows = Rows::default();
    casting::row(x, &Subtypes::default(), &mut rows).map(|()| rows)
}

/// CR 601.3, 117.1a: "from the caster's fourth turn on" is one record.
#[test]
fn a_turn_bound_is_one_record() {
    let rows = row(&Casting::OnlyAfterTurn(4)).unwrap();
    assert_eq!(rows.records.len(), 1);
    let r = rows.records[0];
    assert_eq!(r.flags, 0);
    assert_eq!(r.min_turns, 4);
    assert_eq!(r.after_turn(), 4);
}

/// CR 601.3, 508.1: "only if you've been attacked this step" is one record
/// that names no turn and no cost.
#[test]
fn a_cast_only_when_attacked_is_one_record() {
    let rows = row(&Casting::OnlyWhenAttacked).unwrap();
    assert_eq!(rows.records.len(), 1);
    let r = rows.records[0];
    assert!(r.when_attacked());
    assert_eq!((r.after_turn(), r.pips, r.alt.kind), (0, [0; 8], 0));
}

/// One face names one turn bound: a second is refused.
#[test]
fn a_second_turn_bound_is_refused() {
    let mut rows = Rows::default();
    casting::row(&Casting::OnlyAfterTurn(2), &Subtypes::default(), &mut rows).unwrap();
    assert_eq!(
        casting::row(&Casting::OnlyAfterTurn(3), &Subtypes::default(), &mut rows).unwrap_err(),
        "engine:cast turn bound".to_owned()
    );
    assert_eq!(rows.records.len(), 1, "the refused row was not appended");
    assert_eq!(rows.records[0].min_turns, 2);
}

/// A bound below the second turn is not a turn this engine can name.
#[test]
fn a_turn_bound_below_two_is_refused() {
    assert_eq!(
        row(&Casting::OnlyAfterTurn(0)).unwrap_err(),
        "engine:cast turn bound".to_owned()
    );
    assert_eq!(
        row(&Casting::OnlyAfterTurn(1)).unwrap_err(),
        "engine:cast turn bound".to_owned()
    );
}
