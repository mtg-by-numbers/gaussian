//! `gx-view::chars::scope::host`: the `HOST_MATCHES` static condition, "as
//! long as enchanted creature is red" (CR 611.3a, 303.4, 301.5), decided in
//! the layer walk.
//!
//! The host is read from its walk entry as the layers stand when the gated
//! entry is applied (CR 613.6). `gx-compile` serves the filter only for a
//! static whose parts all apply in layer 6 or later and only for a filter that
//! reads types, subtypes, colours, the name or the controller, which are final by
//! then, or, beside a part of the rules layer, a size or a keyword (CR 613.11), so
//! the test never reads a characteristic the gated static writes (CR
//! 613.1, 613.8: the loop `ControlsWhere` avoids the same way).
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Static
//! conditions").

use super::board::Board;
use super::compound::Ask;
use crate::ce::part::static_cond;
use crate::chars::{ChEntry, sig, sig_of};

/// Whether the `HOST_MATCHES` condition `q`, whose effect is
/// controlled by `ctl`, holds: the object its source is attached to still
/// resolves (CR 400.7) and passes the static's filter against the walk as
/// it stands. With no host, or a row that carries no filter, it never
/// holds. `SOURCE_MATCHES` tests the source itself the same way, with its
/// counters and status read as they stand (CR 122.1).
#[cold]
#[inline(never)]
pub(super) fn host_matches<B: Board>(b: &B, q: &Ask<'_>, ctl: u8) -> bool {
    let e = q.e;
    let src = e.src as u16 as usize;
    let Some(slot) = b.facts().slots.get(src) else {
        return false;
    };
    // `SOURCE_MATCHES` (CR 611.3a, 122.1): the static's own source.
    let host = if q.code == static_cond::SOURCE_MATCHES {
        if gx_state::mutant::on("static-source-filter-ignored") {
            return true;
        }
        // CR 118.9, 702.176a: the alternative cost it was cast for, and no other.
        let paid = |&w: &u64| gx_state::facts::cast_for(w, u64::from(q.arg.0));
        if q.arg.0 != 0 && !b.facts().slot_facts.get(src).is_some_and(paid) {
            return false;
        }
        src
    } else {
        let Some(host) = b.facts().resolve(slot.attached) else {
            return false;
        };
        host
    };
    let Some(w) = b.at(host) else {
        return false;
    };
    // Engine point: the host is not tested, any host passes.
    if gx_state::mutant::on("static-host-filter-ignored") {
        return true;
    }
    let Some(g) = q.filter else {
        return false;
    };
    b.cx()
        .program_filter(g, e, &wrongly_printed(b, w, host), ctl, host)
}

/// `w`, the entry of the object in slot `si`. Engine point (wrong, CR 613.1): the name, the size and the
/// keywords of its card, as if no effect had changed them.
pub(super) fn wrongly_printed<B: Board>(b: &B, mut w: ChEntry, si: usize) -> ChEntry {
    if gx_state::mutant::on("static-gate-asks-the-printed-card")
        && let Some(slot) = b.facts().slots.get(si)
    {
        let face = b.prog().face(slot.card, slot.face);
        (w.name, w.power, w.toughness) = (face.name, face.power, face.toughness);
        let mut s = sig_of(&w);
        sig::set_field(&mut s, sig::KEYWORDS, 48, face.keywords);
        w.signature = s.to_le_bytes();
    }
    w
}
