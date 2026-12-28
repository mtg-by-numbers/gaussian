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
//! change does not end it. This one is an ability of the permanent ([`builtin::ABILITY`]): it goes with
//! the others.
//!
//! "If it was kicked, it enters with two +1/+1 counters on it and with flying" (CR 614.1c, 702.33d)
//! rides it as well: the mark [`ENTERED_LINK`] names the keyword.
//!
//! Cost: one bitmap test when no link row is live or the program has no
//! entry; else one pass over the live link rows per full build, and one per
//! dirty slot in the quiet test.

use super::build::Builder;
use super::{NO_RECORD, builtin, part_of};
use crate::chars;
use crate::derive::{DeriveError, Facts, Program};
use crate::repl_index::unearth::{has_live_links, live_links};
use gx_state::event::emit::ce_scope;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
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

/// `LinkSet` link id of the mark of a permanent that entered with a keyword (CR 614.1c), its value the
/// bit of the keyword plus 1; must equal `gx_core::marks::link::ENTERED_KEYWORD`.
pub const ENTERED_LINK: u16 = 0x7FB7;

/// Whether a riot, suspend, dash or blitz mark can be live: the program has
/// an entry, a card that gives riot to others (CR 702.136a), or a card with suspend or an
/// alternative-cost rider, and some link row is live (two loads).
#[inline]
pub fn possible(facts: &Facts<'_>, prog: &dyn Program) -> bool {
    (prog.has_entries() || prog.has_entry_grants() || prog.has_suspend() || prog.has_alt_riders())
        && has_live_links(facts.links_free, facts.links.len())
}

/// The part of the built-in routine link row `(link, value)` gives its object: haste for riot's
/// choice, suspend's cast, or a dash or blitz cost paid (CR 702.136a, 702.62a, 702.109a, 702.152a),
/// else the keyword it entered with (CR 614.1c).
///
/// Not covered (CR 614.12): another replacement effect that looks at the permanent as it would enter does
/// not see a keyword given here, riot's haste included: the mark is on the permanent only once it is there.
/// No card of the release has such an effect (none of its "as it enters" replacements asks for a keyword),
/// so there is no play that shows it; the first one ("creatures with flying enter tapped") needs it.
fn gives(link: u16, value: u16) -> Option<u8> {
    // "It gains haste": an effect of its own, as the keyword it entered with.
    const GAINED: u8 = chars::kw::HASTE.trailing_zeros() as u8 + 1;
    let haste = match link {
        ENTERED_LINK => return builtin::keyword_part(u8::try_from(value).ok()?),
        RIOT_LINK => value == RIOT_HASTE,
        // "As long as this permanent's dash cost was paid, it has haste": a static ability of it.
        ALT_LINK => {
            return (value != 0 && !gx_state::mutant::on("alt-haste-ignored"))
                .then_some(builtin::ABILITY);
        }
        // Limit (CR 702.62a, 613.7b): "it gains haste" as the spell is cast, but the mark holds no time of the
        // cast, so any loss of abilities takes it, also one that is older.
        SUSPEND_LINK => {
            let has = value == SUSPEND_HASTE && !gx_state::mutant::on("suspend-haste-ignored");
            return has.then_some(builtin::ABILITY);
        }
        _ => false,
    };
    haste.then(|| builtin::keyword_part(GAINED)).flatten()
}

/// The slot index of the live, phased-in battlefield permanent that the live link row `i` marks
/// with a keyword, if it is one, and the part that gives it (CR 400.7, 702.26b).
/// Caller passes only live row indices (from [`live_links`]).
fn marked_live(facts: &Facts<'_>, i: usize) -> Option<(usize, u8)> {
    let rec = facts.links.get(i)?;
    let part = gives(rec.link, rec.value)?;
    if gx_state::mutant::on("riot-haste-ignored") {
        return None;
    }
    let o = ObjRef::from_u32(rec.owner);
    let si = usize::from(o.slot);
    let s = facts.slots.get(si)?;
    (s.incarnation == o.incarnation
        && s.zone == zone::battlefield(facts.n)
        && s.status & status::PHASED_OUT == 0)
        .then_some((si, part))
}

/// Whether slot `si` carries riot's haste now (for the quiet test: a slot
/// that entered with it since the last build).
pub fn here(facts: &Facts<'_>, si: usize) -> bool {
    live_links(facts.links_free, facts.links.len())
        .any(|i| marked_live(facts, i).is_some_and(|m| m.0 == si))
}

/// Whether the permanent in slot `si`, whose dash or blitz cost was paid, has the ability that cost was paid
/// for: one that became a copy of another creature has that creature's abilities instead (CR 707.2,
/// 702.109a, 702.152a).
fn still_has(facts: &Facts<'_>, prog: &dyn Program, slot: &Slot, si: usize) -> bool {
    let of = |(card, face)| prog.alt_rider(card, face);
    of(super::statics::source_face(facts, prog, slot, si))
        == of((slot.card, chars::printed_face(prog, slot.card, slot.face)))
        || gx_state::mutant::on("dash-haste-outlives-the-copy")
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
    for i in live_links(facts.links_free, facts.links.len()) {
        let Some((si, part)) = marked_live(facts, i) else {
            continue;
        };
        let Some(p) = part_of(prog, routine, part) else {
            continue;
        };
        let Some(slot) = facts.slots.get(si) else {
            continue;
        };
        if facts.links.get(i).is_some_and(|r| r.link == ALT_LINK)
            && !still_has(facts, prog, slot, si)
        {
            continue;
        }
        if effect >= effects {
            return Err(DeriveError::Capacity(super::ID));
        }
        b.mark(prog, Some(&p), p.layer);
        b.push(CeEntry {
            src: ObjRef {
                slot: si as u16,
                incarnation: slot.incarnation,
            }
            .to_u32(),
            ts: slot.timestamp,
            scope: ce_scope::NONE,
            routine,
            part,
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
