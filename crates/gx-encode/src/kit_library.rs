//! The kit's own reading of a card of a hidden zone that an action names (CR 701.23a, 401.2), straight
//! from the slots and not through the view: [`named`]; and the checks of one
//! decoded `CHOOSE` option ([`is_obj`], [`check_value`]).
//!
//! Design: [22-encoders.md](../../../docs/hld/22-encoders.md) ("Conformance kit").

use std::format;
use std::string::String;

use gx_core::legal::operand::{self, Action};
use gx_state::event::EmitStore;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, ZoneKind};
use gx_view::seat_view;

use crate::view::{Named, Operand};

/// The card in `slot` of a library or another hand as `viewer` knows it, read from the slots
/// directly (CR 401.2, 402.3): the card and its place among the known copies of it in that zone.
/// `None` for a card of any other zone and for one the viewer may not see.
pub(crate) fn named<G: EmitStore + ?Sized>(g: &mut G, slot: u16, viewer: u8) -> Option<Named> {
    let r = g.regions();
    let nn = r.n;
    let known = |s: &Slot| seat_view::sees(s, viewer, nn);
    let s = r.slots.get(usize::from(slot))?;
    let hidden = matches!(zone::kind(s.zone, nn), ZoneKind::Library | ZoneKind::Hand)
        && s.zone != zone::hand(usize::from(viewer));
    if !hidden || !known(s) {
        return None;
    }
    let nth = r.slots[..usize::from(slot)]
        .iter()
        .filter(|x| x.zone == s.zone && x.card == s.card && known(x))
        .count();
    Some(Named::Card {
        card: s.card,
        nth: nth.min(255) as u8,
    })
}

/// Whether `op` names a listed permanent/card (so a `CHOOSE`'s `a.subject`
/// must be `Named::Object`).
pub(crate) fn is_obj(op: Operand) -> bool {
    matches!(op, Operand::Object { .. } | Operand::TapPay)
}

/// Checks `a.value` for a decoded `Operand::Name` `CHOOSE` code against the
/// shortlist `names` and universe size `name_count`.
pub(crate) fn check_name_value(
    c: u32,
    value: i32,
    names: &[u32],
    name_count: u32,
) -> Option<String> {
    let Action::Choose { n } = operand::decode(c) else {
        return Some(format!("name choice code {c:#x} is not CHOOSE"));
    };
    let want = if let Some(&id) = names.get(n as usize) {
        id as i32
    } else if let Some(off) = n.checked_sub(names.len() as u32)
        && off < name_count
    {
        off as i32 + 1
    } else {
        return Some(format!(
            "name choice {c:#x} index {n} is outside shortlist ({}) + universe ({name_count})",
            names.len()
        ));
    };
    (value != want).then(|| format!("name choice {c:#x} decoded to value {value}, expected {want}"))
}

/// Checks `a.value` for a decoded `CHOOSE` action against `op` and `names`.
pub(crate) fn check_value(c: u32, op: Operand, value: i32, names: &[u32]) -> Option<String> {
    let Action::Choose { n } = operand::decode(c) else {
        return None;
    };
    match op {
        Operand::Number => None,
        Operand::Name => check_name_value(c, value, names, 0),
        Operand::TapPay => {
            let want = if gx_core::control::cast::convoke::is_open_arg(n) {
                i32::from(n == gx_core::control::cast::delve::OPEN)
            } else {
                i32::from(gx_core::control::cast::convoke::decode(n).1)
            };
            (value != want)
                .then(|| format!("tap-pay choice {c:#x} decoded to value {value}, expected {want}"))
        }
        _ if value >= 0 => Some(format!(
            "choice {c:#x} ({op:?}) left the view as the number {value}"
        )),
        _ => None,
    }
}
