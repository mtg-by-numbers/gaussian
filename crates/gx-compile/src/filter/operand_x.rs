//! `gx-compile::filter::operand_x`: a compare against the announced X
//! (CR 107.3a, 601.2b), read through `FilterCx::x`.

use super::{Refusal, Site, operand::NUMBER};

/// Accepts X where a filter's atoms may read it: a routine's filter operand
/// and the sites the compile entry points check afterwards (`compile` refuses
/// an X atom outside a routine, `compile_x` keeps it). A cost, a static
/// scope, a trigger subject and a combat filter refuse.
pub(super) fn compile(site: Site) -> Result<(), Refusal> {
    match site {
        Site::Routine | Site::SpellTarget | Site::Other => Ok(()),
        Site::Cost | Site::Static | Site::TriggerSubject | Site::Combat => Err(NUMBER.into()),
    }
}
