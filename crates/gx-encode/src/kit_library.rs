//! The kit's own reading of a library pick (CR 701.23a, 401.2), straight
//! from the slots and not through the view: [`named`].

use std::format;
use std::string::String;

use gx_core::legal::operand::{self, Action, Ref};
use gx_state::event::EmitStore;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, ZoneKind};
use gx_view::seat_view;

use crate::view::{Named, Operand};

/// A library pick as the searcher knows it, read from the slots directly:
/// the card in the slot and its place among the known copies of that card
/// in that zone, else `Unlisted`; `None` for a code that is no choice.
pub(crate) fn named<G: EmitStore + ?Sized>(g: &mut G, c: u32, viewer: u8) -> Option<Named> {
    let Action::Choose { n } = operand::decode(c) else {
        return None;
    };
    let r = g.regions();
    let nn = r.n;
    let known = |s: &Slot| seat_view::sees(s, viewer, nn);
    let s = usize::try_from(n).ok().and_then(|i| r.slots.get(i));
    Some(match s {
        Some(s) if zone::kind(s.zone, nn) == ZoneKind::Library && known(s) => {
            let nth = r.slots[..n as usize]
                .iter()
                .filter(|x| x.zone == s.zone && x.card == s.card && known(x))
                .count();
            Named::Card {
                card: s.card,
                nth: nth.min(255) as u8,
            }
        }
        _ => Named::Unlisted,
    })
}

/// What `want` (an engine reference) is as the viewer names it.
pub(crate) fn expect(r: Option<Ref>, list: &[u16], viewer: u8, k: usize) -> Named {
    match r {
        None => Named::None,
        Some(Ref::Seat(s)) => {
            Named::Seat(((usize::from(s) + k - usize::from(viewer) % k) % k) as u8)
        }
        Some(Ref::Object(slot)) => list
            .iter()
            .position(|&x| x == slot)
            .map_or(Named::Unlisted, |i| Named::Object(i as u16)),
    }
}

/// The subject and target code `c` names, read by the engine's decoder;
/// `CHOOSE` by operand `op`.
pub(crate) fn refs_of(c: u32, op: Operand, k: usize) -> (Option<Ref>, Option<Ref>) {
    match operand::decode(c) {
        Action::PlayLand { slot, .. }
        | Action::TurnFaceUp { slot }
        | Action::Cast { slot, .. }
        | Action::Mana { slot, .. }
        | Action::Activate { slot, .. }
        | Action::Block { slot, .. } => (Some(Ref::Object(slot)), None),
        Action::Attack { slot, target } => (Some(Ref::Object(slot)), Some(target)),
        Action::Choose { n } => match op {
            Operand::Target => (None, Some(operand::target(n))),
            Operand::Object { base } => (n.checked_sub(base).map(|s| Ref::Object(s as u16)), None),
            Operand::Library => (Some(Ref::Object(n as u16)), None),
            Operand::Seat if (n as usize) < k => (Some(Ref::Seat(n as u8)), None),
            Operand::TapPay => {
                let (slot, _) = gx_core::control::cast::convoke::decode(n);
                (Some(Ref::Object(slot)), None)
            }
            _ => (None, None),
        },
        _ => (None, None),
    }
}

/// Whether `op` names a listed permanent/card (so `a.subject` must be `Named::Object`).
pub(crate) fn is_obj(op: Operand) -> bool {
    matches!(op, Operand::Object { .. } | Operand::TapPay)
}

/// Checks `a.value` for a decoded `CHOOSE` action against `op` and `names`.
pub(crate) fn check_value(c: u32, op: Operand, value: i32, names: &[u32]) -> Option<String> {
    let Action::Choose { n } = operand::decode(c) else {
        return None;
    };
    match op {
        Operand::Number => None,
        Operand::Name => {
            let Some(&id) = names.get(n as usize) else {
                return Some(format!(
                    "name choice {c:#x} index {n} is missing from names (len {})",
                    names.len()
                ));
            };
            let want = id as i32;
            (value != want)
                .then(|| format!("name choice {c:#x} decoded to value {value}, expected {want}"))
        }
        Operand::TapPay => {
            let (_, pip) = gx_core::control::cast::convoke::decode(n);
            let want = i32::from(pip);
            (value != want)
                .then(|| format!("tap-pay choice {c:#x} decoded to value {value}, expected {want}"))
        }
        _ if value >= 0 => Some(format!(
            "choice {c:#x} ({op:?}) left the view as the number {value}"
        )),
        _ => None,
    }
}
