//! `gx-view::chars::worn`: the host's attachment state, filled for an
//! attachment-state filter (CR 700.9, 301.5, 303.4).
//!
//! "Equipped" is an Equipment attached now, "enchanted" an Aura, each read from
//! the attachment's subtypes as layer 4 leaves them (CR 613.1d), never its
//! printed ones; a phased-out attachment is treated as not there (CR 702.26b).
//! "Modified" is a counter of any kind, an Equipment attached, or an Aura that
//! the host's own controller controls (CR 700.9): an opponent's Aura makes the
//! permanent enchanted and not modified.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use crate::ce::part::Program;
use crate::chars::{ChEntry, get, has_subtype};
use crate::derive::View;
use gx_prog::filter::{self as pf, Candidate, atom::ANY_COUNTER, atom::worn};
use gx_state::store::d01_store_identity_zones::{CounterCell, Slot};
use gx_state::zone::status;

/// The [`worn`] bits of the object in slot `si`, whose chars entry is `host`.
fn bits(
    (entry, prog): (&dyn Fn(usize) -> Option<ChEntry>, &dyn Program),
    (slots, pool): (&[Slot], &[CounterCell]),
    si: usize,
    host: &ChEntry,
) -> u8 {
    let mut out = 0;
    let mut kinds = None;
    for x in gx_state::event::emit::attached_to(slots, si) {
        let phased = slots
            .get(x)
            .is_none_or(|s| s.status & status::PHASED_OUT != 0);
        let Some(e) = entry(x).filter(|_| !phased) else {
            continue;
        };
        let [equipment, aura] = *kinds.get_or_insert_with(|| prog.attachment_subtypes());
        let (equips, enchants) = (
            has_subtype(prog, &e, equipment),
            has_subtype(prog, &e, aura),
        );
        if equips {
            out |= worn::EQUIPPED | worn::MODIFIED;
        }
        if enchants {
            out |= worn::ENCHANTED;
            // CR 700.9: only an Aura the host's own controller controls.
            if e.controller() == host.controller()
                || gx_state::mutant::on("modified-ignores-aura-controller")
            {
                out |= worn::MODIFIED;
            }
        }
    }
    if out & worn::MODIFIED == 0
        && slots
            .get(si)
            .is_some_and(|s| crate::sba_cand::filter_count(pool, s, ANY_COUNTER) > 0)
    {
        out |= worn::MODIFIED;
    }
    out
}

/// Fills `c.worn` for the live object in slot `si` (entry `host`) when `f`
/// tests attachment state (CR 700.9): one bit test for a filter that does not.
#[inline]
pub fn fill_worn(
    c: &mut Candidate,
    f: &pf::Filter,
    view: (&View<'_>, &dyn Program),
    store: (&[Slot], &[CounterCell]),
    si: usize,
) {
    if f.reads_worn()
        && let Some(host) = get(view.0, si)
    {
        let (v, prog) = view;
        c.worn = bits((&|x| get(v, x), prog), store, si, &host);
    }
}

/// [`fill_worn`] for the layer walk, which reads each attachment's entry as the
/// walk stands (`entry`, by slot) and the host's own (`host`), not the committed
/// ones: a controller or type change this walk makes counts at once (CR 611.3a, 613.1d).
pub fn fill_worn_walk(
    c: &mut Candidate,
    f: &pf::Filter,
    (entry, prog): (&dyn Fn(usize) -> Option<ChEntry>, &dyn Program),
    store: (&[Slot], &[CounterCell]),
    (si, host): (usize, &ChEntry),
) {
    if f.reads_worn() {
        c.worn = bits((entry, prog), store, si, host);
    }
}
