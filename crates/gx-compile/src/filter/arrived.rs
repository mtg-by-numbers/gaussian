//! `gx-compile::filter::arrived`: [`Filter::ArrivedThisTurn`](gx_ir::filter::Filter::ArrivedThisTurn),
//! "a card put into a graveyard from <zone> this turn" (CR 400.7, 404.1, 500.4), as one
//! [`atom::ARRIVED_THIS_TURN`] literal over the code the engine records as the card arrives
//! (`gx_state::facts::ARRIVED`). The code tells the battlefield, a library and any other zone
//! apart, so a named zone other than those two refuses `engine:arrived from zone`.

use gx_ir::filter::Zone;
use gx_prog::filter::{atom, cmp};

use super::{Lit, Refusal};

/// The literal of "put into its graveyard this turn from `from`" (`None`: from any other zone).
pub(super) fn lit(from: Option<Zone>, neg: bool) -> Result<Lit, Refusal> {
    let code = match from {
        None => atom::arrived::ANY,
        // Wrong compile (a scenario mutant): the zone is dropped, any arrival matches.
        Some(_) if crate::toggle::on("arrived-ignores-from") => atom::arrived::ANY,
        Some(Zone::Battlefield) => atom::arrived::BATTLEFIELD,
        Some(Zone::Library) => atom::arrived::LIBRARY,
        Some(_) => return Err("engine:arrived from zone".into()),
    };
    let op = if neg { cmp::NE } else { cmp::EQ };
    Ok(Lit::Atom(atom::ARRIVED_THIS_TURN, op, i16::from(code)))
}
