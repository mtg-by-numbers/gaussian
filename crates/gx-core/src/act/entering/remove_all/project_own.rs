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
use gx_view::ce::part::{Part, Program, Rel, Static, copy_val, layer, static_cond, zone_bit};
use gx_view::chars::{self, ch_flag, entered};
use gx_view::derive::{Source, View};

use super::{Cx, Made, Met, Prospective, apply_met, apply_part};

/// How far the permanent's own statics have applied, and of each (a bit by its index) whether it was
/// asked and whether it applies: one answer for all its parts, taken as the first applies (CR 613.6).
#[derive(Clone, Copy)]
pub(super) struct Own {
    pub(super) upto: u8,
    pub(super) asked: u64,
    met: u64,
}

impl Own {
    pub(super) const NONE: Self = Self {
        upto: 0,
        asked: 0,
        met: 0,
    };

    /// The bit of static `idx`.
    pub(super) const fn bit(idx: u8) -> u64 {
        if idx < 64 { 1 << idx } else { 0 }
    }
}

/// The entering permanent's own statics that function on the battlefield, by index (CR 614.12: its own
/// continuous effects count); none while it is face down (CR 708.2a).
pub(super) fn statics<'a>(
    prog: &'a dyn Program,
    ent: &Prospective,
) -> impl Iterator<Item = (u8, &'a Static)> + use<'a> {
    let up = ent.face & copy_val::PROFILE == 0;
    let all = if up {
        prog.statics(ent.card, ent.face)
    } else {
        &[]
    };
    all.iter()
        .enumerate()
        .filter(|(_, st)| st.zones == 0 || st.zones & zone_bit::BATTLEFIELD != 0)
        .map(|(idx, st)| (idx as u8, st))
}

/// Part `i` of own static `st` if it is projected: not one filtered by a program filter or by `attached`.
pub(super) fn own_part(prog: &dyn Program, st: &Static, i: u8) -> Option<Part> {
    ce::part_of(prog, st.routine, i)
        .filter(|p| !p.filter.attached && prog.part_filter(st.routine, i).is_none())
}

/// How `part` of own static `idx` meets its permanent; a static with a condition applies when the
/// condition holds ([`holds`]), and none that an effect of another took with its ability.
pub(super) fn meets_own<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    cx: &Cx<'_>,
    to: &mut Made,
    (idx, part): (u8, &Part),
) -> Option<Met> {
    let bit = Own::bit(idx);
    if to.own.asked & bit == 0 {
        let hits = part.filter.self_only
            || ((part.filter.types_any == 0 || to.ent.types & part.filter.types_any != 0)
                && part.filter.ctl != Rel::Opponent);
        // CR 305.7, 613.6: one that has not begun to apply is gone with its ability. Engine point: it applies.
        let gone = to.lost && !gx_state::mutant::on("entering-own-static-outlives-its-ability");
        let met = !gone && hits && holds(g, cx.prog, (cx.ch, cx.si), &to.ent, idx, cx.staged);
        to.own.asked |= bit;
        to.own.met = to.own.met & !bit | if met { bit } else { 0 };
    }
    let r = &g.regions();
    let part = chars::chosen::part_of_in(&crate::chosen::choices(r), to.ent.obj, part)?;
    Some((part, to.own.met & bit != 0, to.ent.ctl, None))
}

/// Projects the entering permanent's own static abilities of `layers`, within 2..=5. They are the newest
/// in their layer, so they apply after the existing entries of each layer, but where layer 4 is
/// [`super::ordered`], and before Layer 6, where `RemoveAll` is tested.
fn project_own<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    cx: &Cx<'_>,
    to: &mut Made,
    layers: core::ops::RangeInclusive<u8>,
) {
    for (idx, st) in statics(cx.prog, &to.ent) {
        for i in 0..st.parts {
            if let Some(part) = own_part(cx.prog, st, i).filter(|p| layers.contains(&p.layer)) {
                let met = meets_own(g, cx, to, (idx, &part));
                apply_met(cx, to, met);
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
pub(super) fn entry(prog: &dyn Program, ent: &Prospective) -> ChEntry {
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
    to_layer > upto && (!plain || to_layer >= layer::L5)
}

/// Applies the permanent's own statics and any entering-batch effects up to `to_layer` in CR 613.1
/// layer order, own statics first (CR 613.7n, 611.2e).
pub(super) fn flush_own<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    cx: &Cx<'_>,
    to: &mut Made,
    to_layer: u8,
) {
    let from = to.own.upto.saturating_add(1).max(layer::L2);
    if from > to_layer {
        return;
    }
    to.own.upto = to_layer;
    if cx.added.is_empty() {
        project_own(g, cx, to, from..=to_layer);
        return;
    }
    for l in from..=to_layer {
        project_own(g, cx, to, l..=l);
        for p in super::super::changed::parts_in(cx.prog, cx.added).filter(|p| p.layer == l) {
            let you = to.ent.ctl;
            apply_part(cx.prog, &mut to.ent, &p, (you, cx.left), None);
        }
    }
}
