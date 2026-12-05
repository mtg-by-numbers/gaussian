//! The subject filter of a library-leaving zone-change row.

use gx_ir::filter::{Filter, Zone};

/// The subject filter of a zone-change row: a move out of a library is heard
/// in the graveyard bucket, so the subject must also have been in a library
/// before the move (CR 603.10a: the row looks back at the state before it).
pub(super) fn from_library(ev: &gx_ir::ability::TriggerEvent, rest: Filter) -> Filter {
    use gx_ir::ability::TriggerEvent as T;
    match ev {
        T::ZoneChange {
            from: Some(Zone::Library),
            ..
        } if rest == Filter::Any => Filter::Zone(Zone::Library),
        T::ZoneChange {
            from: Some(Zone::Library),
            ..
        } => Filter::AllOf(vec![Filter::Zone(Zone::Library), rest]),
        _ => rest,
    }
}
