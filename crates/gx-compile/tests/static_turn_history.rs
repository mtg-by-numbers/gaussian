//! "As long as two or more nonland permanents entered the battlefield under
//! your control this turn" (CR 611.3a, 500.4, 110.1): a static gated on
//! `StaticCond::TurnHistory` compiles to the `TURN_HISTORY` code with the
//! controller's tally id and the least count, and refuses by name a tally no
//! lane reads. Invented statics only (no card data).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::statics::{StaticRow, cond, row};
use gx_ir::arith::History;
use gx_ir::change::{Amount, Change};
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_prog::spell::tally;

fn compile(h: History, n: u8) -> Result<StaticRow, String> {
    let s = StaticAbility {
        scope: Scope::This,
        changes: vec![Change::Pump {
            power: Amount::Fixed(0),
            toughness: Amount::Fixed(2),
        }],
        cond: Some(StaticCond::TurnHistory(h, n)),
    };
    row(&s, &Subtypes::default(), &mut Vec::new())
}

/// CR 611.3a, 110.1: the nonland-entered tally and the count ride in the row. A
/// stub that dropped the condition fails the code.
#[test]
fn nonland_entered_is_its_tally_id_and_the_count() {
    let r = compile(History::NonlandEntered, 2).expect("compiles");
    assert_eq!(r.cond, cond::TURN_HISTORY);
    assert_eq!(r.arg, (tally::NONLAND_ENTERED, 2));
}

/// CR 119.9: the life gained tally is the controller's own, id 0.
#[test]
fn life_gained_is_its_own_tally() {
    let r = compile(History::LifeGained, 1).expect("compiles");
    assert_eq!(r.arg, (tally::LIFE_GAINED, 1));
}

/// "Attacked" is the raid lane's, not a tally: it refuses by name.
#[test]
fn a_tally_no_lane_reads_refuses() {
    assert_eq!(
        compile(History::Attacked, 1).err().as_deref(),
        Some("engine:m1p raid not built")
    );
}
