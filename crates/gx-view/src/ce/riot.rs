//! Riot's haste (CR 702.136a): "If you don't, it gains haste." The
//! permanent's controller chose haste over the additional +1/+1 counter as
//! it entered, which `gx_core::chosen` wrote as the riot mark on the object
//! the entry made (value [`RIOT_HASTE`]). The haste is an effect of the
//! replacement, not an ability of the permanent, so it is a built-in
//! layer-6 entry ([`super::builtin::BUILTIN_RIOT_HASTE_ROUTINE`]) carried by
//! the mark, indexed whatever the permanent's abilities or face, and it lasts
//! as long as the permanent (the mark ends with the object, CR 400.7). Its
//! timestamp is the permanent's (CR 613.7a, 613.7d), as the hone counter's
//! entry is.
//!
//! Suspend's haste (CR 702.62a) rides the same entry: "If you cast a
//! creature spell this way, it gains haste until you lose control of the
//! spell or the permanent it becomes." The permanent that spell became
//! carries the suspend mark (value [`SUSPEND_HASTE`]) from its entering
//! move; the control change that ends the haste sets the mark's value to 0.
//!
//! Dash's and blitz's haste (CR 702.109a, 702.152a: "As long as this
//! permanent's dash cost was paid, it has haste") rides it too: the
//! permanent a spell cast for that cost became carries the mark
//! [`ALT_LINK`] from its entering move, for as long as it exists; a control
//! change does not end it.
//!
//! A creature spell cast from the top of the library by a permission that
//! grants haste (CR 611.2c) rides it as well, with the per-turn mark
//! [`TOP_LINK`]: the turn sweep frees the row, so the haste ends with the turn.
//!
//! Cost: one bitmap test when no link row is live or the program has no
//! entry; else one pass over the live link rows per full build, and one per
//! dirty slot in the quiet test.

use super::build::Builder;
use super::{NO_RECORD, builtin, part_of};
use crate::derive::{DeriveError, Facts, Program};
use crate::repl_index::unearth::has_live_links;
use gx_state::event::emit::ce_scope;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::CeEntry;
use gx_state::zone::{self, status};

/// `LinkSet` link id of the riot mark; must equal `gx_core::chosen::RIOT_LINK`
/// (`gx-core`'s `chosen_readers` test pins the pair).
pub const RIOT_LINK: u16 = 0x7F5C;

/// The riot mark's value when its controller chose haste; must equal
/// `gx_core::chosen::RIOT_HASTE`.
pub const RIOT_HASTE: u16 = 1;

/// `LinkSet` link id of the suspend mark; must equal
/// `gx_core::marks::link::SUSPEND_HASTE`.
pub const SUSPEND_LINK: u16 = 0x7F5F;

/// The suspend mark's value while the permanent has haste.
pub const SUSPEND_HASTE: u16 = 1;

/// `LinkSet` link id of the dash or blitz mark; must equal
/// `gx_core::marks::link::ALT_HASTE`.
pub const ALT_LINK: u16 = 0x7F5D;

/// `LinkSet` link id of the top-cast mark (per-turn); must equal
/// `gx_core::marks::link::TOP_HASTE`.
pub const TOP_LINK: u16 = 0x7E07;

/// Whether a riot, suspend, dash, blitz or top-cast mark can be live: the
/// program has an entry or a card with suspend, an alternative-cost rider or a
/// play permission, and some link row is live (two loads).
#[inline]
pub fn possible(facts: &Facts<'_>, prog: &dyn Program) -> bool {
    (prog.has_entries() || prog.has_suspend() || prog.has_alt_riders() || prog.has_play_permits())
        && has_live_links(facts.links_free, facts.links.len())
}

/// Whether link row `(link, value)` gives its object haste: riot's choice,
/// suspend's cast, or a dash or blitz cost paid (CR 702.136a, 702.62a,
/// 702.109a, 702.152a).
fn hasty(link: u16, value: u16) -> bool {
    (link == RIOT_LINK && value == RIOT_HASTE)
        || (link == ALT_LINK && value != 0 && !gx_state::mutant::on("alt-haste-ignored"))
        // CR 611.2c: haste until end of turn from a granting top permission.
        || (link == TOP_LINK && value != 0 && !gx_state::mutant::on("top-haste-ignored"))
        || (link == SUSPEND_LINK
            && value == SUSPEND_HASTE
            && !gx_state::mutant::on("suspend-haste-ignored"))
}

/// The slot index of the live, phased-in battlefield permanent that the live
/// link row `i` marks with riot's or suspend's haste, if it is one (CR 400.7, 702.26b).
fn marked(facts: &Facts<'_>, i: usize) -> Option<usize> {
    let rec = facts.links.get(i)?;
    if !hasty(rec.link, rec.value) {
        return None;
    }
    if gx_state::mutant::on("riot-haste-ignored") {
        return None;
    }
    let free = facts
        .links_free
        .get(i / 32)
        .is_some_and(|w| w & (1 << (i % 32)) != 0);
    if free {
        return None;
    }
    let o = ObjRef::from_u32(rec.owner);
    let si = usize::from(o.slot);
    let s = facts.slots.get(si)?;
    (s.incarnation == o.incarnation
        && s.zone == zone::battlefield(facts.n)
        && s.status & status::PHASED_OUT == 0)
        .then_some(si)
}

/// Whether slot `si` carries riot's haste now (for the quiet test: a slot
/// that entered with it since the last build).
pub fn here(facts: &Facts<'_>, si: usize) -> bool {
    (0..facts.links.len()).any(|i| marked(facts, i) == Some(si))
}

/// Adds one entry per permanent carrying riot's haste, numbered from
/// `effect`; returns the next number.
pub(super) fn add(
    b: &mut Builder<'_>,
    prog: &dyn Program,
    facts: &Facts<'_>,
    mut effect: usize,
    effects: usize,
) -> Result<usize, DeriveError> {
    if !possible(facts, prog) {
        return Ok(effect);
    }
    let routine = builtin::BUILTIN_RIOT_HASTE_ROUTINE;
    let Some(p) = part_of(prog, routine, 0) else {
        return Ok(effect);
    };
    for i in 0..facts.links.len() {
        let Some(si) = marked(facts, i) else {
            continue;
        };
        let Some(slot) = facts.slots.get(si) else {
            continue;
        };
        if effect >= effects {
            return Err(DeriveError::Capacity(super::ID));
        }
        b.mark(Some(p.op), p.layer);
        b.push(CeEntry {
            src: ObjRef {
                slot: si as u16,
                incarnation: slot.incarnation,
            }
            .to_u32(),
            ts: slot.timestamp,
            scope: ce_scope::NONE,
            routine,
            part: 0,
            layer: p.layer,
            record: NO_RECORD,
            filter: 0,
            order: 0,
            value: 0,
            flags: 0,
            zones: super::zone_bit_of(slot.zone, facts.n),
            text_map: 0,
            cluster: 0,
            effect: effect as u16,
            reserve: 0,
        })?;
        effect += 1;
    }
    Ok(effect)
}
