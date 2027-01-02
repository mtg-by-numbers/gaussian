//! `gx-compile::filter::operand_x`: a compare against the announced X
//! (CR 107.3a, 601.2b), read through `FilterCx::x`.

use super::{Refusal, Site, operand::NUMBER};

/// The [`needs`](gx_prog::filter::needs) bits a target site fills for X: a
/// spell's and an activated ability's target read the announced X, and
/// castability offers only an X that leaves a candidate (CR 601.2b, 601.2c).
pub(super) const AT_TARGET: u16 = gx_prog::filter::needs::X;
/// The [`needs`](gx_prog::filter::needs) bits a cost leg fills for X: the
/// leg's test reads the announced X, and castability offers only an X some
/// object can pay with (CR 107.3a, 601.2b, 602.2b). A site whose engine
/// fills no X refuses the leg afterwards (`layout::parts::leg`).
pub(super) const AT_COST: u16 = gx_prog::filter::needs::X;

/// Accepts X where a filter's atoms may read it: a routine's filter operand
/// and the sites the compile entry points check afterwards (`compile` refuses
/// an X atom outside a routine, `compile_x` keeps it). A static
/// scope, a trigger subject and a combat filter refuse.
pub(super) fn compile(site: Site) -> Result<(), Refusal> {
    match site {
        Site::Routine
        | Site::SpellTarget
        | Site::SpellCost
        | Site::Cost
        | Site::CastWatch
        | Site::Entering
        | Site::EventGroup
        | Site::AbilityTarget
        | Site::Other => Ok(()),
        Site::Static | Site::TriggerSubject | Site::TriggerTarget | Site::Combat => {
            Err(NUMBER.into())
        }
    }
}
