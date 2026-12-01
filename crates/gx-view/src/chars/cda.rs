//! Characteristic-defining abilities in the layer walk (CR 604.3, 613.3).
//!
//! A stub: [`apply`] changes nothing. The w11-cda brief fills it: it reads
//! `Program::cda` (when `Program::has_cda`) through [`super::cda_active`],
//! which keeps the records a Class level leaves functioning (CR 717.2a), for
//! the members of the walk's set and writes their types (layer 4), colours
//! (layer 5) or power and toughness (layer 7a) before the layer's other
//! entries.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Walk;

/// Applies the characteristic-defining abilities of layer `l` (`layer::L4`,
/// `L5` or `L7A`) to the walk's working characteristics. Nothing for now
/// (changeling CR 702.73a is seeded in `base`/`copy` and cleared by
/// `Op::SetSubtypes` in layer 4, avoiding a per-walk loop over R).
pub(super) fn apply(w: &mut Walk<'_, '_>, l: u8) {
    let _ = (w, l);
}
