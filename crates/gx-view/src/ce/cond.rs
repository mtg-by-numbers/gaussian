//! `ce`'s dynamic static conditions (CR 611.3a, 604.1): build-time checks and
//! `CeEntry.reserve` packing backed by [`static_cond::gate`].
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md) ("Where effects
//! live", "Static conditions"). The refresh learns of every change a dynamic
//! condition reads from `ce`'s per-build `DYN_CODES` header word and
//! `derive::dynamic`.

use super::part::static_cond;
use super::{Program, head};
use crate::derive::Facts;
use gx_prog::touch::Touch;
use gx_state::event::facet::{self, FacetSet};
use gx_state::store::d01_store_identity_zones::{Seat, Slot};
use gx_state::zone::status;

/// Entry `i`'s walk-time condition code, read in place (`reserve`'s low byte).
pub(crate) fn cond_at(entries: &[u8], i: usize) -> u8 {
    let at = super::CeEntry::SIZE * i + core::mem::offset_of!(super::CeEntry, reserve);
    entries.get(at).copied().unwrap_or(0)
}

/// Slot facets the recorded `codes` ([`head::dyn_code`]) read on their own
/// source only (CR 611.3a): `TAPPED`, `COMBAT`, and `COUNTERS`.
pub(crate) const fn own_status_reads(codes: u16) -> FacetSet {
    head::dyn_code::reads(codes).own
}

/// Whether slot `si`'s face has any static whose condition reads its own
/// source's status ([`own_status_reads`], CR 611.3a): a conservative superset
/// ignoring zone, phasing, face-down, Class level, and Case state.
#[cold]
#[inline(never)]
pub(crate) fn status_source(f: &Facts<'_>, prog: &dyn Program, si: usize) -> bool {
    let Some(slot) = f.slots.get(si) else {
        return true;
    };
    super::statics::any_face(f, prog, (si, slot), true, |(card, face)| {
        (0..prog.statics(card, face).len()).any(|idx| {
            any_code(prog, (card, face, idx as u8), |c| {
                own_status_reads(static_cond::gate(c).wake) != 0
            })
        })
    })
}

/// Whether a row owned by the object in slot `si` can link an exiled card to
/// the source of a `LINKED_CREATURE_CARD` condition, or of a size or abilities read from the cards
/// exiled with it (CR 607.2a): its owner is the card, in exile, or the source itself (`ce::linked`). Any other row, such
/// as a once-each-turn mark, is read by no condition. An owner that has left
/// either place changed its zone, which the condition's facets hold.
#[cold]
#[inline(never)]
pub(crate) fn link_owner(f: &Facts<'_>, prog: &dyn Program, si: usize) -> bool {
    let Some(slot) = f.slots.get(si) else {
        return true;
    };
    let linked = |(card, face): (u16, u8)| {
        let mut statics = prog.statics(card, face).iter().enumerate();
        statics.any(|(idx, st)| {
            any_code(prog, (card, face, idx as u8), |c| {
                matches!(
                    c,
                    static_cond::LINKED_CREATURE_CARD | static_cond::CHOSEN_WORD
                )
            }) || (0..st.parts).any(|i| {
                super::part_of(prog, st.routine, i).is_some_and(|p| {
                    p.op.reads_linked(p.arg)
                        || p.seat_codes() & head::dyn_code::LINKED_CREATURE_CARD != 0
                })
            })
        })
    };
    slot.zone == gx_state::zone::exile(f.n)
        || super::statics::any_face(f, prog, (si, slot), true, linked)
}

/// Whether `ask` answers yes for the condition code of static `(card, face, idx)`, or for one
/// under its [`static_cond::COMPOUND`] tree: what a reader of codes asks, so that it sees the
/// leaves.
fn any_code(
    prog: &dyn Program,
    (card, face, idx): (u16, u8, u8),
    ask: impl Fn(u8) -> bool,
) -> bool {
    match prog.static_cond(card, face, idx) {
        static_cond::COMPOUND => prog
            .static_cond_tree(card, face, idx)
            .is_some_and(|c| c.leaves.iter().any(|l| ask(l.code))),
        code => ask(code),
    }
}

/// What could change the condition of static `(card, face, idx)` while a cost is paid, of a tree
/// whatever could change a part of it (CR 601.2g, 611.3a); `theirs` as in [`static_cond::touch`].
pub fn cond_touch(prog: &dyn Program, (card, face, idx): (u16, u8, u8), theirs: bool) -> Touch {
    let one = |code, arg, f| static_cond::touch(code, arg, f, theirs);
    match prog.static_cond(card, face, idx) {
        static_cond::NONE => Touch::NONE,
        static_cond::COMPOUND => prog
            .static_cond_tree(card, face, idx)
            .map_or(Touch::ALL, |c| c.touch(theirs)),
        code => one(
            code,
            prog.static_cond_arg(card, face, idx).0,
            prog.static_cond_filter(card, face, idx),
        ),
    }
}

/// Whether the condition of static `(card, face, idx)` looks at the source of the static and at no
/// other object (CR 611.3a, 122.1).
pub fn cond_of_itself(prog: &dyn Program, (card, face, idx): (u16, u8, u8)) -> bool {
    match prog.static_cond(card, face, idx) {
        static_cond::COMPOUND => prog
            .static_cond_tree(card, face, idx)
            .is_some_and(|c| c.of_itself()),
        code => static_cond::of_itself(code, prog.static_cond_filter(card, face, idx)),
    }
}

/// The wake bits ([`head::dyn_code`]) of condition `code` with filter `filter`. A source or
/// host test that reads a this-turn history flag of the object is decided again when a seat's
/// tally facets move, as a scope over the same flags is (`ce::history`; CR 611.3a, 400.7).
fn wake(prog: &dyn Program, code: u8, filter: Option<&gx_prog::filter::Filter>) -> u16 {
    let history = matches!(
        code,
        static_cond::HOST_MATCHES | static_cond::SOURCE_MATCHES
    ) && filter.is_some_and(|f| super::history::reads_history(prog, f))
        && !gx_state::mutant::on("static-gate-history-not-rewalked");
    head::dyn_code::bit(code)
        | if history {
            head::dyn_code::TURN_HISTORY
        } else {
            0
        }
}

/// The wake bits of the condition `code` of static `(card, face, idx)`: a tree's are those of
/// its leaves and of the players it asks.
pub(super) fn wake_of(prog: &dyn Program, code: u8, (card, face, idx): (u16, u8, u8)) -> u16 {
    match code {
        static_cond::HOST_MATCHES | static_cond::SOURCE_MATCHES => {
            wake(prog, code, prog.static_cond_filter(card, face, idx))
        }
        static_cond::COMPOUND => prog.static_cond_tree(card, face, idx).map_or(0, |c| {
            c.leaves.iter().fold(c.group_wake(), |m, l| {
                m | wake(prog, l.code, l.filter.as_ref())
            })
        }),
        _ => head::dyn_code::bit(code),
    }
}

/// Whether the filter `f` of a condition `code` reads a status of the permanents it counts or of
/// the host it tests: tapped, attacking or blocking (CR 110.5, 506.4, 611.3a).
pub(super) fn filter_status(code: u8, f: Option<&gx_prog::filter::Filter>) -> bool {
    matches!(
        code,
        static_cond::CONTROLS_AT_LEAST | static_cond::HOST_MATCHES
    ) && f.is_some_and(|f| f.self_reads & (facet::TAPPED | facet::COMBAT) != 0)
}

/// Whether the condition `code` of static `(card, face, idx)`, or a leaf of it, reads such a
/// status ([`filter_status`]).
pub(super) fn reads_status(prog: &dyn Program, code: u8, (card, face, idx): (u16, u8, u8)) -> bool {
    match code {
        static_cond::COMPOUND => prog.static_cond_tree(card, face, idx).is_some_and(|c| {
            c.leaves
                .iter()
                .any(|l| filter_status(l.code, l.filter.as_ref()))
        }),
        static_cond::CONTROLS_AT_LEAST | static_cond::HOST_MATCHES => {
            filter_status(code, prog.static_cond_filter(card, face, idx))
        }
        _ => false,
    }
}

/// Whether the entries of a static with condition code `code` carry
/// `flag::FULL_WALK`: the walk decides the condition against the battlefield,
/// so `chars` widens to it. `kept` is false only under the
/// `static-gate-power-not-rewalked` mutant (CR 611.3a, 613.4).
pub(super) fn walks_full(code: u8, kept: bool) -> bool {
    if code == static_cond::TURN_HISTORY {
        return !gx_state::mutant::on("static-turn-history-not-rewalked");
    }
    if is_yard(code) {
        return !gx_state::mutant::on("static-yard-count-not-rewalked");
    }
    if code == static_cond::COMPOUND {
        return true;
    }
    let g = static_cond::gate(code);
    kept && matches!(g.when, static_cond::When::Walk) && g.wake != 0
}

/// Packs `CeEntry.reserve` for a walk-time static condition (`static_cond::gate`,
/// CR 611.3a): low byte is `code`, high byte is `idx` when `gate(code).arg`,
/// `0` for non-walk codes.
#[inline]
pub(crate) fn walk_reserve(code: u8, idx: u8) -> u16 {
    let g = static_cond::gate(code);
    if !matches!(g.when, static_cond::When::Walk) {
        return 0;
    }
    u16::from(code) | if g.arg { u16::from(idx) << 8 } else { 0 }
}

/// Where the component of a merged permanent stands above the static's index in the high byte of
/// `CeEntry.reserve`: a face has at most eight statics, a pile ten components (CR 702.140e). The top
/// component, and so any ordinary permanent, is 0.
const COMPONENT_SHIFT: u32 = 11;

/// `reserve` ([`walk_reserve`]) of a static of component `nth` of its source, 0 for the top. A code
/// whose gate keeps no index reads no static, so it names no component either.
#[inline]
pub(crate) fn of_component(reserve: u16, nth: usize) -> u16 {
    if nth == 0 || !static_cond::gate(reserve as u8).arg {
        return reserve;
    }
    reserve | (nth as u16) << COMPONENT_SHIFT
}

/// The static that carries the condition of entry `e`: the card and face it is on and its index there.
/// `slot` is the entry's source.
#[inline]
pub fn entry_static(
    f: &Facts<'_>,
    prog: &dyn Program,
    slot: &Slot,
    e: &super::CeEntry,
) -> (u16, u8, u8) {
    let nth = usize::from(e.reserve >> COMPONENT_SHIFT);
    if nth != 0
        && let Some((card, face)) =
            super::statics::component_face(f, prog, (usize::from(e.src as u16), slot), nth)
    {
        return (card, face, (e.reserve >> 8) as u8 & 7);
    }
    let (card, face) = super::statics::entry_face(f, prog, slot, e);
    (card, face, (e.reserve >> 8) as u8)
}

/// Whether build-time dynamic condition `code` (`>= DYNAMIC`) holds for `slot`
/// now (CR 611.3a); `When::Elsewhere` codes never produce layer entries, and
/// unknown codes hold.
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
        _ => !matches!(static_cond::gate(code).when, static_cond::When::Elsewhere),
    }
}

/// Whether `code` is a gate on the cards in a graveyard or hand, which share
/// one `dyn_code` bit and one re-walk rule ([`crate::ce::head::dyn_code`]).
#[inline]
pub(crate) const fn is_yard(code: u8) -> bool {
    static_cond::gate(code).wake == head::dyn_code::YARD_AT_LEAST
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

/// The seat designation bits a static with condition `code` and argument `id` gives its
/// controller (CR 702.131b, 702.195a); 0 for any other condition.
pub fn designations_given(code: u8, id: u16) -> u8 {
    use gx_state::event::designation;
    match (code, id) {
        (static_cond::TEN_PERMANENTS, 0) => 1 << designation::CITYS_BLESSING,
        (static_cond::TEN_PERMANENTS, 3) => 1 << designation::ENDURING_STORY,
        _ => 0,
    }
}

/// Whether the seat bits `designations` hold designation `id` (CR 702.131c, 702.195b).
#[inline]
pub fn designated(designations: u8, id: u16) -> bool {
    1u8.checked_shl(id.into())
        .is_some_and(|bit| designations & bit != 0)
}

/// Whether seat `ctl` of `seats` has designation `id` (CR 702.131c, 702.195b).
pub fn seat_has(seats: &[Seat], ctl: u8, id: u16) -> bool {
    let has = |s: &Seat| designated(s.designations, id);
    // Engine point (CR 702.195b): wrong, a story any seat has is everybody's.
    if id == u16::from(gx_state::event::designation::ENDURING_STORY)
        && gx_state::mutant::on("story-read-any-seat")
    {
        return seats.iter().any(has);
    }
    seats.get(usize::from(ctl)).is_some_and(has)
}

#[rustfmt::skip]
pub(crate) fn entry_arg(f: &Facts<'_>, prog: &dyn Program, slot: &Slot, e: &super::CeEntry) -> (u16, u8) {
    if e.flags & super::flag::GRANTED != 0 {
        let (m, n) = prog.granted_static(e.routine).map_or((0, 0), |g| g.cond_arg);
        return (m, n & !static_cond::NOT);
    }
    let (card, face, idx) = entry_static(f, prog, slot, e);
    arg(prog, card, face, idx)
}

#[rustfmt::skip]
pub(crate) fn entry_negated(f: &Facts<'_>, prog: &dyn Program, slot: &Slot, e: &super::CeEntry) -> bool {
    if e.flags & super::flag::GRANTED != 0 {
        return prog.granted_static(e.routine).is_some_and(|g| g.cond_arg.1 & static_cond::NOT != 0);
    }
    let (card, face, idx) = entry_static(f, prog, slot, e);
    negated(prog, card, face, idx)
}

#[rustfmt::skip]
pub(crate) fn entry_filter<'p>(f: &Facts<'_>, prog: &'p dyn Program, slot: &Slot, e: &super::CeEntry) -> Option<&'p gx_prog::filter::Filter> {
    if e.flags & super::flag::GRANTED != 0 { return prog.granted_static(e.routine).and_then(|g| g.cond_filter); }
    let (card, face, idx) = entry_static(f, prog, slot, e);
    prog.static_cond_filter(card, face, idx)
}

/// The zones whose cards the condition that entry `i` of `ents` carries reads (CR 611.3a): of a tree
/// those of its leaves.
pub(crate) fn entry_zones(f: &Facts<'_>, prog: &dyn Program, ents: &[u8], i: usize) -> u8 {
    let code = super::cond_at(ents, i);
    let tree = || {
        let e = super::entry_from_bytes(ents.get(super::CeEntry::SIZE * i..)?);
        let (card, face, idx) = entry_static(f, prog, f.slots.get(usize::from(e.src as u16))?, &e);
        prog.static_cond_tree(card, face, idx)
    };
    match code {
        static_cond::NONE => 0,
        static_cond::COMPOUND => tree().map_or(static_cond::zones(code), |c| c.zones()),
        _ => static_cond::zones(code),
    }
}

/// The filter beside the static of entry `e`, whose size counts by it
/// ([`gx_prog::count::counts_filter`]). `reserve` names a static by its condition, which this one
/// has not, so it is found by its routine.
pub(crate) fn size_filter<'p>(
    f: &Facts<'_>,
    prog: &'p dyn Program,
    e: &super::CeEntry,
) -> Option<&'p gx_prog::filter::Filter> {
    if e.flags & super::flag::GRANTED != 0 {
        return prog.granted_static(e.routine)?.cond_filter;
    }
    let slot = f.slots.get(f.resolve(e.src)?)?;
    // CR 702.140e: of a merged permanent it may be any component's.
    super::statics::faces_for(f, prog, (usize::from(e.src as u16), slot), true).find_map(
        |(card, face)| {
            let i = super::statics::statics_of(prog, card, face)
                .iter()
                .position(|s| s.routine == e.routine)?;
            Some(prog.static_cond_filter(card, face, u8::try_from(i).ok()?))
        },
    )?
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
            sc::NONE | sc::MONARCH => (z::ALL, 0, false, false, 0, false, true, true, true),
            sc::TEN_PERMANENTS => (z::ALL, 0, false, false, 0, false, false, false, false),
            sc::CITYS_BLESSING => (0, 0, false, false, 2, false, true, true, true),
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
            sc::CONTROLS_AT_LEAST | sc::COUNTER_KINDS_AMONG => (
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
            sc::LIFE_AT_LEAST => (0, d::SEAT_LIFE, true, false, 2, false, true, true, true),
            sc::UNLESS_OTHER_POWER => (z::ALL, 0, false, false, 0, false, false, false, false),
            sc::LIFE_OVER_START => (0, d::SEAT_LIFE, true, false, 2, false, true, true, true),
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
            sc::DURING_STEP => (0, d::DURING_STEP, true, false, 2, false, true, true, true),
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
            sc::LINKED_CREATURE_CARD | sc::CHOSEN_WORD => (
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
            sc::HOST_MATCHES | sc::COLOURS_AMONG => {
                (0, d::HOST_CHARS, true, false, 2, false, true, true, true)
            }
            sc::HAS_DESIGNATION | sc::DUNGEONS_DONE => {
                (0, d::SEAT_LIFE, true, false, 2, false, true, true, true)
            }
            sc::UNSPENT_AT_LEAST => (0, d::SEAT_POOL, true, false, 2, false, true, true, true),
            sc::MAX_SPEED => (0, d::SEAT_LIFE, true, false, 1, false, true, true, true),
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
            sc::EXILE_AT_LEAST => (
                z::EXILE,
                d::YARD_AT_LEAST,
                true,
                true,
                2,
                true,
                true,
                true,
                true,
            ),
            sc::LIBRARY_AT_LEAST => (
                z::LIBRARY,
                d::YARD_AT_LEAST,
                true,
                true,
                2,
                true,
                true,
                true,
                true,
            ),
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
            sc::COMPOUND => (
                z::HAND | z::GRAVEYARD,
                0,
                true,
                true,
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
            // Pinned beside the battlefield and exile, which the walk always reads.
            let beside = !crate::chars::seed::ALWAYS;
            assert_eq!(
                static_cond::zones(code) & beside,
                z & beside,
                "zones({code})"
            );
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
            // Only CITYS_BLESSING has an entry word while omitted from walks_full and wake;
            // COMPOUND has no wake bit of its own.
            assert_eq!(
                in_reserve != in_walks,
                code == static_cond::CITYS_BLESSING,
                "reserve vs walks_full ({code})"
            );
            assert_eq!(
                in_reserve && !has_wake,
                matches!(code, static_cond::CITYS_BLESSING | static_cond::COMPOUND),
                "reserve without wake ({code})"
            );
            // is_yard is identical to sharing the YARD_AT_LEAST wake bit.
            assert_eq!(
                is_yard(code),
                head::dyn_code::bit(code) == head::dyn_code::YARD_AT_LEAST,
                "is_yard vs wake ({code})"
            );
        }
        let build_bits = (0..=u8::MAX)
            .filter(|&c| matches!(static_cond::gate(c).when, static_cond::When::Build))
            .fold(0u16, |m, c| m | static_cond::gate(c).wake);
        assert_eq!(build_bits, head::dyn_code::BUILD_TIME);
    }
}
