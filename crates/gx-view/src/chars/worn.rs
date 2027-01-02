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
use gx_prog::filter::{self as pf, Candidate, atom::ANY_COUNTER, atom::host, atom::worn};
use gx_prog::subtype_kinds::ty;
use gx_state::store::d01_store_identity_zones::{CounterCell, Slot};
use gx_state::store::{ObjRef, resolve};
use gx_state::zone::status;

/// The [`worn`] bits of the object in slot `si`, whose chars entry is `host`, for the
/// filter controller `you`.
fn bits(
    (entry, prog): (&dyn Fn(usize) -> Option<ChEntry>, &dyn Program),
    (slots, pool): (&[Slot], &[CounterCell]),
    (si, you): (usize, u8),
    host: &ChEntry,
    f: &pf::Filter,
) -> u8 {
    let mut out = 0;
    let mut kinds = None;
    let desc = f.attached_filter();
    for x in gx_state::event::emit::attachments(slots, si) {
        let Some(e) = entry(x) else {
            continue;
        };
        let [equipment, aura] = *kinds.get_or_insert_with(|| prog.attachment_subtypes());
        let (equips, enchants) = (
            has_subtype(prog, &e, equipment),
            // Engine point (CR 303.4): wrong, a permanent that an Aura is attached to isn't enchanted.
            has_subtype(prog, &e, aura) && !gx_state::mutant::on("enchanted-permanent-reads-bare"),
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
        if let Some(d) = desc {
            let hit =
                gx_state::mutant::on("has-attached-any") || attached_matches(&d, prog, &e, you);
            if hit {
                out |= worn::HAS_ATTACHED;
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

/// Whether attachment `e` passes the served descriptor `d` (CR 301.5, 303.4).
fn attached_matches(
    d: &pf::worn::AttachedFilter<'_>,
    prog: &dyn Program,
    e: &ChEntry,
    you: u8,
) -> bool {
    use gx_prog::filter::worn::attached;
    let types = crate::chars::types(e);
    let col = crate::chars::colours(e);
    if types & d.types != d.types || col & d.colours != d.colours {
        return false;
    }
    match d.controller {
        attached::ANY => {}
        attached::YOU => {
            if e.controller() != you {
                return false;
            }
        }
        attached::OPPONENT => {
            if e.controller() == you {
                return false;
            }
        }
        _ => return false,
    }
    d.subtypes
        .iter()
        .all(|&w| has_subtype(prog, e, w & !attached::MARK))
}

/// The [`host`] bits of the live unphased battlefield permanent slot `si` is
/// attached to, relative to filter controller `you` (CR 301.5, 303.4, 613, 702.26b).
fn host_bits(
    (entry, prog): (&dyn Fn(usize) -> Option<ChEntry>, &dyn Program),
    slots: &[Slot],
    (si, you): (usize, u8),
) -> u8 {
    let Some(attached) = slots.get(si).map(|s| s.attached) else {
        return 0;
    };
    host_bits_of((entry, prog), slots, (attached, you))
}

/// The [`host`] bits of the object `attached` (an object reference), relative
/// to filter controller `you`: 0 when it is gone, phased out or no permanent.
fn host_bits_of(
    (entry, prog): (&dyn Fn(usize) -> Option<ChEntry>, &dyn Program),
    slots: &[Slot],
    (attached, you): (u32, u8),
) -> u8 {
    let Some(hi) = resolve(slots, ObjRef::from_u32(attached)).map(usize::from) else {
        return 0;
    };
    let Some(hslot) = slots.get(hi) else {
        return 0;
    };
    if hslot.status & status::PHASED_OUT != 0 {
        return 0;
    }
    let Some(he) = entry(hi) else {
        return 0;
    };
    // CR 613.1d: the host's types as layer 4 leaves them, never its printed ones.
    let types = if gx_state::mutant::on("host-reads-printed-types") {
        let face = crate::chars::printed_face(prog, hslot.card, hslot.face);
        prog.face(hslot.card, face).types
    } else {
        crate::chars::types(&he)
    };
    host_bits_entry(types, &he, you)
}

/// The [`host`] bits of a permanent's `ChEntry` `he` (live or last-known, CR
/// 301.5, 303.4, 608.2h), relative to filter controller `you`.
fn host_bits_entry(types: u16, he: &ChEntry, you: u8) -> u8 {
    if crate::chars::status(he) & (1 << pf::status::PERMANENT) == 0 {
        return 0;
    }
    let mut out = 0u8;
    if types & ty::CREATURE != 0 {
        out |= host::CREATURE;
    }
    if types & ty::LAND != 0 {
        out |= host::LAND;
    }
    if types & ty::ARTIFACT != 0 {
        out |= host::ARTIFACT;
    }
    if types & ty::ENCHANTMENT != 0 {
        out |= host::ENCHANTMENT;
    }
    if types & ty::PLANESWALKER != 0 {
        out |= host::PLANESWALKER;
    }
    // CR 508.1k: the entry's bit, clear while the attack is still being paid for.
    if crate::chars::status(he) & (1 << pf::status::ATTACKING) != 0 {
        out |= host::ATTACKING;
    }
    out |= if (he.controller() == you) != gx_state::mutant::on("host-controller-inverted") {
        host::YOU
    } else {
        host::OPPONENT
    };
    out
}

/// The [`worn`] bits of the live object in slot `si`, controlled by `you`, whatever is asked of it.
pub fn worn_now(
    (v, prog): (&View<'_>, &dyn Program),
    store: (&[Slot], &[CounterCell]),
    (si, you): (usize, u8),
) -> u8 {
    get(v, si).map_or(0, |host| {
        bits(
            (&|x| get(v, x), prog),
            store,
            (si, you),
            &host,
            &pf::Filter::ANY,
        )
    })
}

/// Fills `c.worn` and `c.host` for the live object in slot `si` (filter
/// controller `you`) when `f` tests attachment state or host characteristics
/// (CR 700.9, 301.5, 303.4, 613): one bit test for a filter that does not.
#[inline]
pub fn fill_worn(
    c: &mut Candidate,
    f: &pf::Filter,
    view: (&View<'_>, &dyn Program),
    store: (&[Slot], &[CounterCell]),
    (si, you): (usize, u8),
) {
    if !f.reads_counters() {
        return;
    }
    let (v, prog) = view;
    if f.reads_worn()
        && let Some(host) = get(v, si)
    {
        c.worn |= bits((&|x| get(v, x), prog), store, (si, you), &host, f);
    }
    if f.reads_host() {
        c.host = host_bits((&|x| get(v, x), prog), store.0, (si, you));
    }
}

/// Fills `c.host` of a candidate that left its zone from the host `attached` it
/// last had (CR 301.5, 303.4, 608.2h), read as that permanent is now (CR 613):
/// for `ObjectMatches` of a target that was destroyed.
pub fn fill_host_of(
    c: &mut Candidate,
    f: &pf::Filter,
    view: (&View<'_>, &dyn Program),
    slots: &[Slot],
    (attached, you): (u32, u8),
) {
    if f.reads_counters() && f.reads_host() {
        let (v, prog) = view;
        c.host = host_bits_of((&|x| get(v, x), prog), slots, (attached, you));
    }
}

/// Fills `c.host` of a departed attachment whose host also left the battlefield,
/// from that host's last-known `ChEntry` `he` (CR 301.5, 303.4, 608.2h).
pub fn fill_host_entry(c: &mut Candidate, f: &pf::Filter, he: &ChEntry, you: u8) {
    if f.reads_counters() && f.reads_host() {
        c.host = host_bits_entry(crate::chars::types(he), he, you);
    }
}

/// [`fill_worn`] for the layer walk, which reads each attachment's or host's
/// entry as the walk stands (`entry`, by slot) and the host's own (`host`), not
/// the committed ones: a controller or type change this walk makes counts at
/// once (CR 611.3a, 613.1b, 613.1d, 613.8).
pub fn fill_worn_walk(
    c: &mut Candidate,
    f: &pf::Filter,
    (entry, prog): (&dyn Fn(usize) -> Option<ChEntry>, &dyn Program),
    store: (&[Slot], &[CounterCell]),
    (si, host, you): (usize, &ChEntry, u8),
) {
    if !f.reads_counters() {
        return;
    }
    if f.reads_worn() {
        c.worn |= bits((entry, prog), store, (si, you), host, f);
    }
    if f.reads_host() {
        c.host = host_bits((entry, prog), store.0, (si, you));
    }
}
