//! `ce`'s dynamic static conditions (CR 611.3a, 604.1): a static ability
//! whose condition reads board state, not a designation, tested once per
//! layer build ([`super::static_cond`] codes from `DYNAMIC` on) or carried in
//! `CeEntry.reserve` for the layer walk (`chars::Walk::live`).
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md) ("Where effects
//! live", "Static conditions"). The refresh learns of every change a dynamic
//! condition reads from `ce`'s per-build `DYN_CODES` header word and
//! `derive::dynamic`.
//!
//! What each build-time condition reads, and what tells the refresh:
//!
//! | Code | Reads | Covered by |
//! |---|---|---|
//! | `SOURCE_UNTAPPED` | its own source's `status` tapped bit | slot facet `TAPPED` on a slot [`status_source`] names |
//! | `SOURCE_ATTACKING` | its own source's `status` attacking bit | slot facet `COMBAT` on such a slot |
//! | `HOST_CONTROLLER_MONARCH`, `HOST_CONTROLLER_NOT_MONARCH` | decided in the layer walk (`chars::Walk::host_monarch`), not here: the source's `attached` link; the host slot's incarnation and zone (whether the link resolves); the host's controller after layer 2 in the walk; that seat's `designations` | slot facets `ATTACH`, `ZONE` and `CONTROLLER`, and facet `DESIGNATION`: all in `ce`'s stamp ([`super::SLOT_INPUTS`]), so the write makes `ce` stale and its quiet test decides, from the dirty slots and the recorded monarch seats |
//!
//! | `HOST_MATCHES` | decided in the layer walk (`chars::Walk::host_matches`), not here: the source's `attached` link, the host's walk entry (types, subtypes, colours, controller) after layers 4 to 6, and the filter `Program::static_cond_filter` serves | `ATTACH`, `ZONE`, `PHASING`, `CONTROLLER`, `CHARS_BASE` and `CE` of any slot (`derive::dynamic::reads`), which move `ce`'s stamp or `chars`' own |
//! | `SOURCE_MATCHES` | decided in the layer walk (`chars::Walk::host_matches`): the source's own walk entry, counters and status, and the filter `Program::static_cond_filter` serves | `COUNTERS`, `TAPPED`, `COMBAT` of a slot [`status_source`] names ([`own_status_reads`]); the rest are slot inputs of `ce`'s stamp |
//!
//! Neither status bit is in `ce`'s stamp, which is why a pull tests them
//! itself (`derive::dynamic::dirty`).

use super::part::static_cond;
use super::{Program, head};
use crate::derive::Facts;
use gx_state::event::facet::{self, FacetSet};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::status;

/// Entry `i`'s walk-time condition code, read in place (`reserve`'s low byte).
pub(crate) fn cond_at(entries: &[u8], i: usize) -> u8 {
    let at = super::CeEntry::SIZE * i + core::mem::offset_of!(super::CeEntry, reserve);
    entries.get(at).copied().unwrap_or(0)
}

/// The slot facets the recorded codes `codes` ([`head::dyn_code`]) read on
/// their own source and on no other slot (CR 611.3a): `TAPPED` for
/// `SOURCE_UNTAPPED` (CR 110.5), `COMBAT` for `SOURCE_ATTACKING` (CR 506.4).
/// [`dynamic_holds`] reads `slot.status` of the static's source for these two
/// codes and nothing else of any slot's status.
pub(crate) const fn own_status_reads(codes: u16) -> FacetSet {
    let mut f = 0;
    if codes & head::dyn_code::SOURCE_UNTAPPED != 0 {
        f |= facet::TAPPED;
    }
    if codes & head::dyn_code::SOURCE_ATTACKING != 0 {
        f |= facet::COMBAT;
    }
    if codes & head::dyn_code::SOURCE_STATE != 0 {
        f |= facet::COUNTERS | facet::TAPPED | facet::COMBAT;
    }
    f
}

/// Whether a `ce` build now could read slot `si`'s tapped or attacking status
/// (CR 611.3a): the face whose statics the build reads for it
/// (`chars::printed_face` of the slot's card and up face, as
/// `ce::statics::add` and `ce::quiet` take it) has a static whose condition is
/// `SOURCE_UNTAPPED` or `SOURCE_ATTACKING`. A superset of the slots the build
/// does read: it tests neither the zone, phasing or face-down status, the
/// Class level, the Case, nor which of the two codes meets which facet, so a
/// source whose condition is false now (it has no entry to find it by) and
/// one whose static does not function now both count. A slot that is no such
/// source and was one at the last build changed its card, face or zone since,
/// which are inputs of `ce`'s stamp, and the quiet test rebuilds for any
/// dirty slot input while a dynamic code is recorded. A slot that cannot be
/// read counts.
#[cold]
#[inline(never)]
pub(crate) fn status_source(f: &Facts<'_>, prog: &dyn Program, si: usize) -> bool {
    let Some(slot) = f.slots.get(si) else {
        return true;
    };
    let (card, face) = super::statics::source_face(f, prog, slot, si);
    (0..prog.statics(card, face).len()).any(|idx| {
        matches!(
            prog.static_cond(card, face, idx as u8),
            static_cond::SOURCE_UNTAPPED
                | static_cond::SOURCE_ATTACKING
                | static_cond::SOURCE_MATCHES
        )
    })
}

/// Whether a row owned by the object in slot `si` can link an exiled card to
/// the source of a `LINKED_CREATURE_CARD` condition (CR 607.2a): its owner is
/// the card, in exile, or the source itself (`ce::linked`). Any other row, such
/// as a once-each-turn mark, is read by no condition. An owner that has left
/// either place changed its zone, which the condition's facets hold.
#[cold]
#[inline(never)]
pub(crate) fn link_owner(f: &Facts<'_>, prog: &dyn Program, si: usize) -> bool {
    let Some(slot) = f.slots.get(si) else {
        return true;
    };
    let (card, face) = super::statics::source_face(f, prog, slot, si);
    slot.zone == gx_state::zone::exile(f.n)
        || (0..prog.statics(card, face).len())
            .any(|idx| prog.static_cond(card, face, idx as u8) == static_cond::LINKED_CREATURE_CARD)
}

/// Whether the entries of a static with condition code `code` carry
/// `flag::FULL_WALK`: the walk decides the condition against the battlefield,
/// so `chars` widens to it. `kept` is false only under the
/// `static-gate-power-not-rewalked` mutant (CR 611.3a, 613.4).
pub(super) fn walks_full(code: u8, kept: bool) -> bool {
    (kept
        && matches!(
            code,
            static_cond::CONTROLS_AT_LEAST
                | static_cond::DEVOTION_AT_LEAST
                | static_cond::CONTROLS_COMMANDER
                | static_cond::LIFE_AT_LEAST
                | static_cond::LIFE_OVER_START
                | static_cond::DURING_YOUR_TURN
                | static_cond::HOST_CONTROLLER_MONARCH
                | static_cond::HOST_CONTROLLER_NOT_MONARCH
                | static_cond::LINKED_CREATURE_CARD
                | static_cond::HOST_MATCHES
                | static_cond::MAX_SPEED
                | static_cond::SOURCE_MATCHES
                | static_cond::OPPONENT_SEAT_COUNTERS
        ))
        || (code == static_cond::TURN_HISTORY
            && !gx_state::mutant::on("static-turn-history-not-rewalked"))
        || (is_yard(code) && !gx_state::mutant::on("static-yard-count-not-rewalked"))
}

/// Packs `CeEntry.reserve` for a walk-time static condition
/// (`CITYS_BLESSING`, `CONTROLS_AT_LEAST`, `CONTROLS_COMMANDER`,
/// `DURING_YOUR_TURN`, `LIFE_AT_LEAST` or `LIFE_OVER_START`, CR 611.3a,
/// 613.1b, 702.131c): the low byte is the condition code; for indexed and
/// negatable gates (including `DURING_YOUR_TURN`), the high byte is the
/// static's printed index `idx` (0 otherwise). Returns `0` for every other
/// code.
#[inline]
pub(crate) fn walk_reserve(code: u8, idx: u8) -> u16 {
    match code {
        static_cond::CONTROLS_COMMANDER
        | static_cond::HOST_CONTROLLER_MONARCH
        | static_cond::HOST_CONTROLLER_NOT_MONARCH
        | static_cond::MAX_SPEED => u16::from(code),
        static_cond::CITYS_BLESSING
        | static_cond::CONTROLS_AT_LEAST
        | static_cond::DEVOTION_AT_LEAST
        | static_cond::LIFE_AT_LEAST
        | static_cond::LIFE_OVER_START
        | static_cond::DURING_YOUR_TURN
        | static_cond::YARD_AT_LEAST
        | static_cond::YARD_TYPES_AT_LEAST
        | static_cond::YARD_SUBTYPE_AT_LEAST
        | static_cond::HAND_AT_LEAST
        | static_cond::LINKED_CREATURE_CARD
        | static_cond::HOST_MATCHES
        | static_cond::TURN_HISTORY
        | static_cond::SOURCE_MATCHES
        | static_cond::OPPONENT_SEAT_COUNTERS => u16::from(code) | (u16::from(idx) << 8),
        _ => 0,
    }
}

/// Whether dynamic condition `code` with argument `arg`
/// (`Program::static_cond_arg`) holds for the static whose source is `slot`
/// (slot index `si`) now (CR 611.3a). An unknown code holds.
///
/// `SOURCE_UNTAPPED`: the source is untapped (CR 110.5). `SOURCE_ATTACKING`:
/// the source is attacking (CR 506.4). `CONTROLS_AT_LEAST`,
/// `CONTROLS_COMMANDER`, `LIFE_AT_LEAST` and `LIFE_OVER_START`: kept by `ce`
/// via [`walk_reserve`] and decided inside the layer walk (`chars::Walk::live`)
/// because the store controller only follows layer 2 after `follow::sync`
/// runs — during the `ce` build the store controller still holds pre-layer-2
/// control, so reading it here would disagree with layer-2 control effects
/// (CR 611.3a, 613.1b, 613.1d, 702.26b, 903.3, 119.1). `UNLESS_OTHER_POWER`:
/// never holds here; combat reads it at declaration (CR 508.1c, 509.1b).
/// `HOST_CONTROLLER_MONARCH` and `HOST_CONTROLLER_NOT_MONARCH`: also kept via
/// [`walk_reserve`] and decided in the walk (`chars::Walk::host_monarch`) from
/// the host's controller after layer 2 (CR 726.2, 611.3a, 613.1b).
#[cold]
#[inline(never)]
pub(crate) fn dynamic_holds(
    f: &Facts<'_>,
    si: usize,
    slot: &Slot,
    code: u8,
    arg: (u16, u8),
) -> bool {
    let _ = (si, arg);
    match code {
        static_cond::SOURCE_UNTAPPED => slot.status & status::TAPPED == 0,
        // CR 506.4, 508.1k: attacking once its attack is paid for, until it leaves combat.
        static_cond::SOURCE_ATTACKING => f.status(slot) & status::ATTACKING != 0,
        static_cond::CONTROLS_AT_LEAST
        | static_cond::DEVOTION_AT_LEAST
        | static_cond::CONTROLS_COMMANDER
        | static_cond::LIFE_AT_LEAST
        | static_cond::LIFE_OVER_START
        | static_cond::DURING_YOUR_TURN
        | static_cond::HOST_CONTROLLER_MONARCH
        | static_cond::HOST_CONTROLLER_NOT_MONARCH
        | static_cond::YARD_AT_LEAST
        | static_cond::YARD_TYPES_AT_LEAST
        | static_cond::YARD_SUBTYPE_AT_LEAST
        | static_cond::HAND_AT_LEAST
        | static_cond::LINKED_CREATURE_CARD
        | static_cond::HOST_MATCHES
        | static_cond::TURN_HISTORY
        | static_cond::MAX_SPEED
        | static_cond::SOURCE_MATCHES
        | static_cond::OPPONENT_SEAT_COUNTERS => true,
        // `UNLESS_OTHER_POWER` (checked by combat) and `START_YOUR_ENGINES`
        // (checked by SBAs, CR 702.179a) never produce layer entries.
        static_cond::UNLESS_OTHER_POWER | static_cond::START_YOUR_ENGINES => false,
        _ => true,
    }
}

/// Whether `code` is a gate on the cards in a graveyard or hand, which share
/// one `dyn_code` bit and one re-walk rule ([`crate::ce::head::dyn_code`]).
#[inline]
pub(crate) const fn is_yard(code: u8) -> bool {
    matches!(
        code,
        static_cond::YARD_AT_LEAST
            | static_cond::YARD_TYPES_AT_LEAST
            | static_cond::YARD_SUBTYPE_AT_LEAST
            | static_cond::HAND_AT_LEAST
    )
}

/// The argument `(mask, n)` of static `idx` on `(card, face)` without the
/// negation flag ([`static_cond::NOT`]): what every gate reader takes.
#[inline]
pub(crate) fn arg(prog: &dyn Program, card: u16, face: u8, idx: u8) -> (u16, u8) {
    let (mask, n) = prog.static_cond_arg(card, face, idx);
    (mask, n & !static_cond::NOT)
}

/// Whether the gate of static `idx` on `(card, face)` is negated
/// ([`static_cond::NOT`]).
#[inline]
pub(crate) fn negated(prog: &dyn Program, card: u16, face: u8, idx: u8) -> bool {
    prog.static_cond_arg(card, face, idx).1 & static_cond::NOT != 0
}

#[rustfmt::skip]
pub(crate) fn entry_arg(f: &Facts<'_>, prog: &dyn Program, slot: &Slot, e: &super::CeEntry) -> (u16, u8) {
    if e.flags & super::flag::GRANTED != 0 {
        let (m, n) = prog.granted_static(e.routine).map_or((0, 0), |g| g.cond_arg);
        return (m, n & !static_cond::NOT);
    }
    let (card, face) = super::statics::entry_face(f, prog, slot, e);
    arg(prog, card, face, (e.reserve >> 8) as u8)
}

#[rustfmt::skip]
pub(crate) fn entry_negated(f: &Facts<'_>, prog: &dyn Program, slot: &Slot, e: &super::CeEntry) -> bool {
    if e.flags & super::flag::GRANTED != 0 {
        return prog.granted_static(e.routine).is_some_and(|g| g.cond_arg.1 & static_cond::NOT != 0);
    }
    let (card, face) = super::statics::entry_face(f, prog, slot, e);
    negated(prog, card, face, (e.reserve >> 8) as u8)
}

#[rustfmt::skip]
pub(crate) fn entry_filter<'p>(f: &Facts<'_>, prog: &'p dyn Program, slot: &Slot, e: &super::CeEntry) -> Option<&'p gx_prog::filter::Filter> {
    if e.flags & super::flag::GRANTED != 0 { return prog.granted_static(e.routine).and_then(|g| g.cond_filter); }
    let (card, face) = super::statics::entry_face(f, prog, slot, e);
    prog.static_cond_filter(card, face, (e.reserve >> 8) as u8)
}

#[cfg(test)]
mod table_tests {
    use super::*;
    use crate::ce::part::zone_bit;
    use gx_state::store::n2::Store;

    /// Expected `(zones, wake, walks_kept, walks_drop, res_kind, is_yard, dyn_plain, dyn_tap, dyn_atk)`
    /// for every code `0..=255` on main, pinning every list before consolidation.
    /// `res_kind`: `0` = not walk-time (`0`), `1` = code only, `2` = `code | (idx << 8)`.
    const fn expected(code: u8) -> (u8, u16, bool, bool, u8, bool, bool, bool, bool) {
        use head::dyn_code as d;
        use static_cond as sc;
        use zone_bit as z;
        match code {
            sc::NONE | sc::MONARCH | sc::TEN_PERMANENTS => {
                (z::ALL, 0, false, false, 0, false, true, true, true)
            }
            sc::CITYS_BLESSING => (z::ALL, 0, false, false, 2, false, true, true, true),
            sc::SOURCE_UNTAPPED => (
                0,
                d::SOURCE_UNTAPPED,
                false,
                false,
                0,
                false,
                true,
                false,
                true,
            ),
            sc::CONTROLS_AT_LEAST => (
                0,
                d::CONTROLS_AT_LEAST,
                true,
                false,
                2,
                false,
                true,
                true,
                true,
            ),
            sc::CONTROLS_COMMANDER => (
                0,
                d::CONTROLS_COMMANDER,
                true,
                false,
                1,
                false,
                true,
                true,
                true,
            ),
            sc::LIFE_AT_LEAST => (0, d::LIFE_AT_LEAST, true, false, 2, false, true, true, true),
            sc::UNLESS_OTHER_POWER => (z::ALL, 0, false, false, 0, false, false, false, false),
            sc::LIFE_OVER_START => (
                0,
                d::LIFE_OVER_START,
                true,
                false,
                2,
                false,
                true,
                true,
                true,
            ),
            sc::SOURCE_ATTACKING => (
                0,
                d::SOURCE_ATTACKING,
                false,
                false,
                0,
                false,
                false,
                false,
                true,
            ),
            sc::DURING_YOUR_TURN => (
                0,
                d::DURING_YOUR_TURN,
                true,
                false,
                2,
                false,
                true,
                true,
                true,
            ),
            sc::HOST_CONTROLLER_MONARCH | sc::HOST_CONTROLLER_NOT_MONARCH => {
                (0, d::HOST_MONARCH, true, false, 1, false, true, true, true)
            }
            sc::YARD_AT_LEAST | sc::YARD_TYPES_AT_LEAST | sc::YARD_SUBTYPE_AT_LEAST => (
                z::GRAVEYARD,
                d::YARD_AT_LEAST,
                true,
                true,
                2,
                true,
                true,
                true,
                true,
            ),
            sc::LINKED_CREATURE_CARD => (
                0,
                d::LINKED_CREATURE_CARD,
                true,
                false,
                2,
                false,
                true,
                true,
                true,
            ),
            sc::TURN_HISTORY => (
                z::ALL & !z::STACK,
                d::TURN_HISTORY,
                true,
                true,
                2,
                false,
                true,
                true,
                true,
            ),
            sc::HOST_MATCHES => (0, d::HOST_CHARS, true, false, 2, false, true, true, true),
            sc::MAX_SPEED => (0, d::MAX_SPEED, true, false, 1, false, true, true, true),
            sc::START_YOUR_ENGINES => (z::ALL, 0, false, false, 0, false, false, false, false),
            sc::OPPONENT_SEAT_COUNTERS => (
                0,
                d::OPPONENT_SEAT_COUNTERS,
                true,
                false,
                2,
                false,
                true,
                true,
                true,
            ),
            sc::SOURCE_MATCHES => (0, d::SOURCE_STATE, true, false, 2, false, true, true, true),
            sc::HAND_AT_LEAST => (
                z::HAND,
                d::YARD_AT_LEAST,
                true,
                true,
                2,
                true,
                true,
                true,
                true,
            ),
            sc::DEVOTION_AT_LEAST => (
                0,
                d::CONTROLS_AT_LEAST,
                true,
                false,
                2,
                false,
                true,
                true,
                true,
            ),
            _ => (z::ALL, d::OTHER, false, false, 0, false, true, true, true),
        }
    }

    #[test]
    fn every_code_matches_pinned_ce_table() {
        static EMPTY: Store = Store::EMPTY;
        let f = crate::derive::Source::facts(&EMPTY);
        let plain = Slot::ZERO;
        let mut tapped = Slot::ZERO;
        tapped.status = status::TAPPED;
        let mut atk = Slot::ZERO;
        atk.status = status::ATTACKING;
        for code in 0..=u8::MAX {
            let (z, wake, wk_t, wk_f, res_kind, yard, dp, dt, da) = expected(code);
            let want_r0 = if res_kind == 0 { 0 } else { u16::from(code) };
            let want_r7 = match res_kind {
                0 => 0,
                1 => u16::from(code),
                _ => u16::from(code) | (7u16 << 8),
            };
            assert_eq!(static_cond::zones(code), z, "zones({code})");
            assert_eq!(head::dyn_code::bit(code), wake, "dyn_code::bit({code})");
            assert_eq!(walks_full(code, true), wk_t, "walks_full({code}, true)");
            assert_eq!(walks_full(code, false), wk_f, "walks_full({code}, false)");
            assert_eq!(walk_reserve(code, 0), want_r0, "walk_reserve({code}, 0)");
            assert_eq!(walk_reserve(code, 7), want_r7, "walk_reserve({code}, 7)");
            assert_eq!(is_yard(code), yard, "is_yard({code})");
            assert_eq!(
                dynamic_holds(&f, 0, &plain, code, (0, 0)),
                dp,
                "dynamic_holds plain({code})"
            );
            assert_eq!(
                dynamic_holds(&f, 0, &tapped, code, (0, 0)),
                dt,
                "dynamic_holds tapped({code})"
            );
            assert_eq!(
                dynamic_holds(&f, 0, &atk, code, (0, 0)),
                da,
                "dynamic_holds attacking({code})"
            );
        }
    }

    #[test]
    fn list_disagreements_match_step4_section5() {
        for code in 0..=u8::MAX {
            let in_reserve = walk_reserve(code, 0) != 0;
            let in_walks = walks_full(code, true);
            let has_wake = head::dyn_code::bit(code) != 0;
            // Only CITYS_BLESSING has an entry word while omitted from walks_full and wake.
            assert_eq!(
                in_reserve != in_walks,
                code == static_cond::CITYS_BLESSING,
                "reserve vs walks_full ({code})"
            );
            assert_eq!(
                in_reserve && !has_wake,
                code == static_cond::CITYS_BLESSING,
                "reserve without wake ({code})"
            );
            // is_yard is identical to sharing the YARD_AT_LEAST wake bit.
            assert_eq!(
                is_yard(code),
                head::dyn_code::bit(code) == head::dyn_code::YARD_AT_LEAST,
                "is_yard vs wake ({code})"
            );
        }
    }
}
