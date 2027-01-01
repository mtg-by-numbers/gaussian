//! `gx-compile::filter::arrived`: [`Filter::ArrivedThisTurn`](gx_ir::filter::Filter::ArrivedThisTurn),
//! "a card put into a graveyard from <zone> this turn" (CR 400.7, 404.1, 500.4), as one
//! [`atom::ARRIVED_THIS_TURN`] literal over the code the engine records as the card arrives
//! (`gx_state::facts::ARRIVED`). The code tells the battlefield, a library and any other zone
//! apart, so a named zone other than those two refuses `engine:arrived from zone`; and it tells a
//! milled card from another of a library, and a discarded one (CR 701.17a, 701.9a).

use gx_ir::filter::{Arrival, Zone};
use gx_prog::filter::{atom, cmp};

use super::{Lit, Refusal};

/// The literal of "put into its graveyard this turn" in the way `how` names.
pub(super) fn lit(how: Arrival, neg: bool) -> Result<Lit, Refusal> {
    let code = match how {
        Arrival::Anywhere => atom::arrived::ANY,
        // Wrong compile (a scenario mutant): the zone is dropped, any arrival matches.
        Arrival::From(_) if crate::toggle::on("arrived-ignores-from") => atom::arrived::ANY,
        Arrival::From(Zone::Battlefield) => atom::arrived::BATTLEFIELD,
        Arrival::From(Zone::Library) => atom::arrived::LIBRARY,
        Arrival::From(_) => return Err("engine:arrived from zone".into()),
        // Wrong compile (CR 701.17a): each card from a library counts as milled.
        Arrival::Milled if crate::toggle::on("milled-is-from-library") => atom::arrived::LIBRARY,
        Arrival::Milled => atom::arrived::MILLED,
        // Wrong compile (CR 701.9a): each card from another zone counts as discarded.
        Arrival::Discarded if crate::toggle::on("discarded-is-from-anywhere") => atom::arrived::ANY,
        Arrival::Discarded => atom::arrived::DISCARDED,
    };
    let op = if neg { cmp::NE } else { cmp::EQ };
    Ok(Lit::Atom(atom::ARRIVED_THIS_TURN, op, i16::from(code)))
}
