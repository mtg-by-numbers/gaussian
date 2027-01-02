//! Protection's damage prevention (CR 702.16e) in phase 1 of the
//! replacement path (07 "Algorithms").
//!
//! Protection from a quality is a prevention effect that is always on: a
//! staged `DamageDealt` to a permanent whose `chars` entry has protection
//! from one of the source's colours is prevented before any index entry
//! is probed. It prevents all of it, so its order against a plain
//! replacement effect cannot change the result, and those entries are not
//! probed. A prevention that does something when it applies is different:
//! a shield is used up only when applied (CR 615.7), and a static
//! prevention may move counters or do something else with the damage it
//! prevents (CR 615.5), as a shield counter's does (CR 122.1c). Protection
//! and it are both prevention effects, so the affected object's controller chooses the order (CR 615.1, 616.1).
//! [`rivals`] keeps those entries that still serve the row as the choice's
//! candidates: applying one does its work (protection prevents what is
//! left); declining one is protection first, and nothing of it happens.
//! "Can't be prevented" (CR 615.12) is left whole.
//!
//! Cost: one `chars` read of the damaged permanent per `DamageDealt` row
//! probe (a byte compare: zero protection costs nothing more); the
//! source is read only when that byte is set. A game with no
//! protection reads one zero byte per damage row.

use crate::control::player_rules;
use gx_prog::filter::FilterCx;
use gx_state::event::emit::shield_flag;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::d07_replacement::ReplEntry;
use gx_state::store::{self, ObjRef};
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::{Source, View};
use gx_view::repl_index::{self, Bits, ReplIndex};

/// Whether protection prevents all of `ev` (CR 702.16e): a `DamageDealt`
/// to a live permanent protected from its source (a colour, a quality a
/// printed filter names, or everything: CR 702.16a, 702.16j), reading last
/// known information held by the resolving stack ability when the source has
/// left its zone (CR 113.7a, 608.2h).
pub(super) fn prevents<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    ev: &Event,
) -> bool {
    if ev.event_kind() != Some(K::DamageDealt) {
        return false;
    }
    if ev.b < crate::exec::SEAT_LIMIT {
        return player_rules::ban_now(prog, g, ch) && prevents_to_seat(g, prog, ch, ev);
    }
    // CR 615.12: damage that can't be prevented is not prevented by protection.
    if super::shield::unpreventable(Some(ev)) {
        return false;
    }
    let to = store::resolve(g.regions().slots, ObjRef::from_u32(ev.b));
    let src_slot = crate::act::lki::here(g, None, ev.a);
    let Some(to) = to else {
        return false;
    };
    // Engine point (CR 702.16e): wrong, damage a creature with protection
    // deals is prevented too.
    if gx_state::mutant::on("protection-prevents-its-own-damage")
        && src_slot
            .and_then(|s| chars::get(ch, s))
            .is_some_and(|e| chars::protection(&e) != 0)
    {
        return true;
    }
    let Some(prot) = chars::get(ch, usize::from(to)).filter(|e| chars::protection(e) != 0) else {
        return false;
    };
    let source = source_of(g, ch, ev.a);
    let mut cx = FilterCx {
        controller: prot.controller(),
        source: ev.b,
        ..FilterCx::default()
    };
    // CR 607.2: a quality that asks for the protected permanent's own entry
    // choice reads it here, before the filter tests the source.
    if chars::protection(&prot) & chars::PROTECTION_CHOSEN != 0 {
        crate::chosen::fill_cx(g, &mut cx);
    }
    match source {
        Some(s) => chars::protected_from(
            prog,
            (ch.chars_spill, g.regions().patches),
            &prot,
            &s,
            ev.a,
            &cx,
        ),
        // No source image: only protection from everything (CR 702.16j) holds.
        None => chars::protection(&prot) & chars::PROTECTION_EVERYTHING != 0,
    }
}

/// [`prevents`] for damage to a player (CR 702.16e).
#[cold]
#[inline(never)]
fn prevents_to_seat<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    ev: &Event,
) -> bool {
    // CR 615.12: damage that can't be prevented is not prevented by protection.
    if super::shield::unpreventable(Some(ev)) {
        return false;
    }
    let source = source_of(g, ch, ev.a).map(|e| (e, ev.a));
    player_rules::protects(prog, g, ch, ev.b as u8, source.as_ref())
}

/// The entry of the damage source `src`: its own, or its last known information (CR 113.7a, 608.2h).
fn source_of<G: EmitStore + ?Sized>(g: &mut G, ch: &View<'_>, src: u32) -> Option<ChEntry> {
    crate::act::lki::here(g, None, src)
        .and_then(|s| chars::get(ch, s))
        .or_else(|| {
            // A departed target's row is included (CR 400.7).
            (src != 0)
                .then(|| crate::act::held_lki(g, None, src))
                .flatten()
        })
}

/// Whether applying entry `e` to damage that protection prevents anyway still
/// changes the game, so its order against protection is a choice (CR 616.1): a
/// shield that can be used up, one with a further effect or one that moves the damage, a static
/// prevention with something that follows it (CR 615.5), or a
/// shield counter's prevention, which removes the counter (CR 122.1c). A plain
/// prevention does not, static or a shield for all of the damage: either order leaves no damage
/// and nothing else. A "damage is prevented" trigger (CR 615.13) hears one prevention of the same
/// damage in either order.
pub(crate) fn matters<G: EmitStore + ?Sized>(g: &mut G, e: &ReplEntry) -> bool {
    if e.shield != repl_index::NIL {
        // A made row that only changes the amount is no rival on its own, unless it ends with
        // this damage (CR 616.1).
        let amount =
            repl_index::routine::damage_kind(e.routine) == repl_index::routine::DamageKind::Amount;
        return !endless(g, e) && !(amount && !once(g, e));
    }
    static_matters(e)
}

/// Whether made row `e` ends with the first damage it is applied to (CR 615.8).
fn once<G: EmitStore + ?Sized>(g: &mut G, e: &ReplEntry) -> bool {
    (g.regions().shields.get(usize::from(e.shield)))
        .is_some_and(|s| s.flags & shield_flag::ONCE != 0)
}

/// Whether non-shield entry `e` competes with protection on its own (CR 616.1, 702.16e): a static
/// redirect or a static prevention with a rider or counter removal. Amount-only effects are not
/// rivals on their own and cannot be declined against protection.
pub(crate) fn static_matters(e: &ReplEntry) -> bool {
    use repl_index::routine::{self, DamageKind};
    // Engine point (CR 616.1, 702.16e): only a shield is ordered against protection.
    if gx_state::mutant::on("protection-orders-shields-only") {
        return false;
    }
    match routine::damage_kind(e.routine) {
        DamageKind::Redirect => true,
        // Engine point (CR 616.1, 122.1c): a shield counter is never ordered.
        DamageKind::PreventRider => {
            !(routine::form(e.routine) == routine::COUNTER_INSTEAD
                && gx_state::mutant::on("protection-passes-over-shield-counter"))
        }
        DamageKind::Amount | DamageKind::Shield | DamageKind::ShieldRider => false,
    }
}

/// Whether a rival entry `e` (already known to satisfy [`matters`]) has an outcome that depends on
/// the damage amount or on which amount-modifying effects have already applied (CR 614.5, 615.5,
/// 615.7, 616.1): any redirect (moved damage inherits the applied set), a shield with a rider, a
/// finite prevention shield, or a static prevention whose rider scales with the amount prevented.
fn reads_amount<G: EmitStore + ?Sized>(g: &mut G, e: &ReplEntry) -> bool {
    use repl_index::routine::{self, DamageKind};
    match routine::damage_kind(e.routine) {
        DamageKind::Redirect | DamageKind::ShieldRider => true,
        DamageKind::Shield => (g.regions().shields.get(usize::from(e.shield)))
            .is_some_and(|s| s.remaining != super::SHIELD_ALL),
        DamageKind::PreventRider => {
            routine::form(e.routine) != routine::COUNTER_INSTEAD
                && routine::arg(e.routine) != routine::ALL_REMOVE_COUNTER
        }
        DamageKind::Amount => false,
    }
}

/// Whether `e` modifies the damage amount (so ordering it before or after a rival that
/// [`reads_amount`] can change the result, CR 614.5, 616.1). A plain prevention of all damage does
/// not: it leaves nothing, just as protection does.
fn changes_amount(e: &ReplEntry) -> bool {
    use repl_index::routine::{self, DamageKind};
    if routine::damage_kind(e.routine) != DamageKind::Amount {
        return false;
    }
    match routine::form(e.routine) {
        routine::MULTIPLY | routine::ADD => true,
        routine::PREVENT => routine::arg(e.routine) != routine::ALL,
        _ => false,
    }
}

/// Whether `e` is a plain shield that a use leaves as it was: "prevent all damage", and not "the next
/// time" (CR 615.7, 615.8).
fn endless<G: EmitStore + ?Sized>(g: &mut G, e: &ReplEntry) -> bool {
    // Engine point (CR 616.1, 702.16e): wrong, every shield is ordered against protection.
    !gx_state::mutant::on("protection-orders-endless-shields")
        && repl_index::routine::damage_kind(e.routine) == repl_index::routine::DamageKind::Shield
        && (g.regions().shields.get(usize::from(e.shield)))
            .is_some_and(|s| s.remaining == super::SHIELD_ALL && s.flags & shield_flag::ONCE == 0)
}

/// The entry of `cand` that is applied unasked where nothing is ordered against protection: an
/// [`endless`] shield, whose use is heard as its prevention (CR 615.13).
pub(super) fn unasked<G: EmitStore + ?Sized>(
    g: &mut G,
    idx: &ReplIndex<'_>,
    cand: &Bits,
) -> Option<usize> {
    let mut m = *cand;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        if endless(g, &idx.entry(i)) {
            return Some(i);
        }
    }
    None
}

/// Adds the [`endless`] shields of `all` to the choice `cand` when the answer names one, `entry`. A
/// game saved before they were left out can stand at a question that offers them: used, the
/// shield prevents all of the damage; passed over, the rest of the choice follows, then protection.
pub(super) fn asked_before<G: EmitStore + ?Sized>(
    g: &mut G,
    idx: &ReplIndex<'_>,
    all: &Bits,
    entry: u16,
    cand: &mut Bits,
) {
    let i = usize::from(entry & !super::DECLINE);
    if !repl_index::has(all, i) || !endless(g, &idx.entry(i)) {
        return;
    }
    let mut m = *all;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        if endless(g, &idx.entry(i)) {
            repl_index::insert(cand, i);
        }
    }
}

/// The entries of `cand` (a probe of a row protection prevents) whose order
/// against protection [`matters`]: the only candidates of the choice. When any
/// rival [`reads_amount`], amount-modifying effects in `cand` join the choice
/// too (CR 616.1, 614.5): applying one before the rival changes what the rival
/// sees or marks it applied on any damage the rival moves.
pub(super) fn rivals<G: EmitStore + ?Sized>(g: &mut G, idx: &ReplIndex<'_>, cand: &Bits) -> Bits {
    let mut out = repl_index::EMPTY;
    let mut amount_matters = false;
    let mut m = *cand;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        let e = idx.entry(i);
        if matters(g, &e) {
            repl_index::insert(&mut out, i);
            amount_matters |= reads_amount(g, &e);
        }
    }
    if amount_matters {
        let mut m = *cand;
        while let Some(i) = repl_index::first(&m) {
            repl_index::remove(&mut m, i);
            if changes_amount(&idx.entry(i)) {
                repl_index::insert(&mut out, i);
            }
        }
    }
    out
}

/// Whether protection prevents row `at` of `rows`, so a candidate of it that
/// [`matters`] is a choice (apply it, or decline it for protection first;
/// CR 616.1).
pub(crate) fn contests<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    rows: &[Event],
    at: usize,
) -> bool {
    rows.get(at).is_some_and(|ev| prevents(g, prog, ch, ev))
}
