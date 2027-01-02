//! `gx_core::act::entering::remove_all::project_own`: the entering permanent's own
//! Layer 2..=5 statics, each read with its condition (CR 614.12, 604.1, 611.3a).
//!
//! A static that holds only "as long as" something is true applies to the permanent
//! as it enters only when that holds before it is there, so a
//! creature that is every creature type while two creature cards are in its
//! controller's graveyard is no such type, and meets no grant for one, with fewer.

use gx_prog::filter::atom::ANY_COUNTER;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::d01_store_identity_zones::{CounterCell, Slot};
use gx_state::store::d06_layers::ChEntry;
use gx_view::ce;
use gx_view::ce::part::{Program, Rel, copy_val, layer, static_cond, zone_bit};
use gx_view::chars::{self, ch_flag, entered};
use gx_view::derive::{Source, View};

use super::{Prospective, apply_part};

/// Projects the entering permanent's own Layer 2..=5 static abilities onto
/// `ent` (CR 614.12: its own continuous effects count), the one in slot `si`.
/// They are the newest in their layer, so they apply after the existing entries
/// of each layer and before Layer 6, where `RemoveAll` is tested. Parts filtered
/// by a program filter, by `attached`, or part of a multi-part effect are not
/// projected; a static with a condition applies when the condition holds
/// ([`holds`]).
fn project_own<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    (ch, si): (&View<'_>, usize),
    ent: &mut Prospective,
    left: u8,
    staged: &[Event],
    layers: core::ops::RangeInclusive<u8>,
) {
    if ent.face & copy_val::PROFILE != 0 {
        return; // CR 708.2a: a face-down permanent has no static of its own.
    }
    for (idx, st) in prog.statics(ent.card, ent.face).iter().enumerate() {
        if st.zones != 0 && st.zones & zone_bit::BATTLEFIELD == 0 {
            continue;
        }
        let mut asked = false;
        for i in 0..st.parts {
            let Some(part) = ce::part_of(prog, st.routine, i) else {
                continue;
            };
            if !layers.contains(&part.layer)
                || part.filter.attached
                || prog.part_filter(st.routine, i).is_some()
            {
                continue;
            }
            // One answer for all its parts in `layers`, taken as the first applies (CR 613.6). Beside
            // effects of the same batch `flush_own` comes a layer at a time and asks at each.
            if !asked && !holds(g, prog, (ch, si), ent, idx as u8, staged) {
                break;
            }
            asked = true;
            let you = ent.ctl;
            let hits = part.filter.self_only
                || ((part.filter.types_any == 0 || ent.types & part.filter.types_any != 0)
                    && part.filter.ctl != Rel::Opponent);
            if hits
                && let Some(part) =
                    chars::chosen::part_of_in(&crate::chosen::choices(&g.regions()), ent.obj, &part)
            {
                apply_part(prog, ent, &part, (you, left), None);
            }
        }
    }
}

/// Whether the condition of static `idx` of the entering permanent `ent` holds as it enters
/// (CR 611.3a, 614.12): the view asks it as the layer walk does
/// ([`entered::holds`]).
fn holds<G: EmitStore + Source + ?Sized>(
    g: &G,
    prog: &dyn Program,
    (ch, si): (&View<'_>, usize),
    ent: &Prospective,
    idx: u8,
    staged: &[Event],
) -> bool {
    let code = prog.static_cond(ent.card, ent.face, idx);
    if code == static_cond::NONE || gx_state::mutant::on("entering-own-static-condition-ignored") {
        return true;
    }
    // Engine point (CR 614.12, wrong): "during your turn" holds on any turn.
    if code == static_cond::DURING_YOUR_TURN && gx_state::mutant::on("entering-own-turn-unread") {
        return prog.static_cond_arg(ent.card, ent.face, idx).1 & static_cond::NOT == 0;
    }
    let f = g.facts();
    let it = entered::Entered {
        obj: ent.obj,
        entry: entry(prog, ent),
        commander: ent.commander,
        facts: ent.facts,
        counters: &|kind| entering_counters((f.slots, f.counter_spill), si, ent, kind, staged),
    };
    let met = entered::holds(&f, prog, ch, &it, (ent.card, ent.face, idx));
    debug_assert!(met.is_some(), "condition {code} is compiled but not asked");
    met.unwrap_or(false)
}

/// `ent` as a `chars` entry.
fn entry(prog: &dyn Program, ent: &Prospective) -> ChEntry {
    let mut e = chars::value_entry(prog, ent.copy);
    e.signature = ent.sig.to_le_bytes();
    (e.power, e.toughness, e.mana_value) = (ent.power, ent.toughness, ent.mana_value);
    e.subtypes = ent.subtypes;
    e.flags |= ch_flag::SUBTYPES;
    e.flags |= u8::from(ent.changeling) * ch_flag::ALL_CREATURE_TYPES;
    e.set_controller(ent.ctl);
    e
}

/// Counters of `kind` (`ANY_COUNTER` for any) on `ent` as it enters: existing
/// counters when transforming in place plus those it enters with by itself and staged `AddCounters` rows
/// (CR 614.12, 616.1f).
pub(super) fn entering_counters(
    (slots, spill): (&[Slot], &[CounterCell]),
    si: usize,
    ent: &Prospective,
    kind: u8,
    staged: &[Event],
) -> i16 {
    ent.counted.set(true);
    let any = kind == ANY_COUNTER;
    let mut total = ent.on_bf.then(|| slots.get(si)).flatten().map_or(0, |s| {
        gx_view::sba_cand::filter_count(spill, s, kind) as u32
    });
    // Used cells come first ([`super::super::grant::Counters`]).
    for (id, n) in ent.with.into_iter().take_while(|p| p.1 != 0) {
        if any || id == kind {
            total = total.saturating_add(u32::from(n));
        }
    }
    for ev in staged
        .iter()
        .filter(|e| e.kind == K::AddCounters as u8 && e.a == ent.obj)
    {
        if any || (ev.c() & 0xff) as u8 == kind {
            total = total.saturating_add(ev.c() >> 8);
        }
    }
    i16::try_from(total).unwrap_or(i16::MAX)
}

/// Whether [`flush_own`] has something to apply up to `to_layer`: without effects of the batch
/// (`plain`) the own statics apply at once, else layer by layer.
pub(super) const fn due(plain: bool, upto: u8, to_layer: u8) -> bool {
    to_layer > upto && (!plain || upto == 0 && to_layer >= layer::L5)
}

/// Applies the permanent's own statics and any entering-batch effects up to `to_layer` in CR 613.1
/// layer order, own statics first (CR 613.7n, 611.2e).
pub(super) fn flush_own<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    at: (&View<'_>, usize),
    ent: &mut Prospective,
    (added, staged): (&[Event], &[Event]),
    (left, upto, to_layer): (u8, &mut u8, u8),
) {
    if !due(added.is_empty(), *upto, to_layer) {
        return;
    }
    if added.is_empty() {
        *upto = layer::L5;
        project_own(g, prog, at, ent, left, staged, layer::L2..=layer::L5);
        return;
    }
    for l in [layer::L2, layer::L4, layer::L5] {
        if l > *upto && l <= to_layer {
            project_own(g, prog, at, ent, left, staged, l..=l);
            for p in super::super::changed::parts_in(prog, added).filter(|p| p.layer == l) {
                let you = ent.ctl;
                apply_part(prog, ent, &p, (you, left), None);
            }
            *upto = l;
        }
    }
}
