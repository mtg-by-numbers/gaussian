//! `gx_core::act::entering::remove_all::project_own`: the entering permanent's own
//! Layer 2..=5 statics, each read with its condition (CR 614.12, 604.1, 611.3a).
//!
//! A static that holds only "as long as" something is true applies to the permanent
//! as it enters only when that holds for the permanent as it would exist, so a
//! creature that is every creature type while two creature cards are in its
//! controller's graveyard is no such type, and meets no grant for one, with fewer.

use gx_prog::filter::{self as pf, Candidate, FilterCx};
use gx_state::event::{Event, EventKind as K, Regions};
use gx_state::zone;
use gx_view::ce;
use gx_view::ce::part::{Program, Rel, copy_val, layer, static_cond, zone_bit};
use gx_view::chars;
use gx_view::derive::View;

use super::{Prospective, apply_part};

/// Projects the entering permanent's own Layer 2..=5 static abilities onto
/// `ent` (CR 614.12: its own continuous effects count), the one in slot `si`.
/// They are the newest in their layer, so they apply after the existing entries
/// of each layer and before Layer 6, where `RemoveAll` is tested. Parts filtered
/// by a program filter, by `attached`, or part of a multi-part effect are not
/// projected; a static with a condition applies when the condition holds
/// ([`holds`]).
fn project_own<B: ?Sized>(
    prog: &dyn Program,
    (r, ch, si): (&Regions<'_, B>, &View<'_>, usize),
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
        if !gx_state::mutant::on("entering-own-static-condition-ignored")
            && !holds(prog, (r, ch, si), ent, idx as u8, staged)
        {
            continue;
        }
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
            let you = ent.ctl;
            let hits = part.filter.self_only
                || ((part.filter.types_any == 0 || ent.types & part.filter.types_any != 0)
                    && part.filter.ctl != Rel::Opponent);
            if hits
                && let Some(part) =
                    chars::chosen::part_of_in(&crate::chosen::choices(r), ent.obj, &part)
            {
                apply_part(prog, ent, &part, (you, left), None);
            }
        }
    }
}

/// Whether the condition of static `idx` of the entering permanent `ent` holds
/// for it as it would enter (CR 611.3a, 614.12): the cards in its controller's
/// graveyard or hand, their life or the city's blessing, read from the game
/// now with the entering card itself in none of them, or a test of the
/// permanent itself ([`source_matches`]). A condition read from the state of
/// others on the battlefield is not decided here and holds, as an
/// unconditional static always did.
fn holds<B: ?Sized>(
    prog: &dyn Program,
    (r, ch, si): (&Regions<'_, B>, &View<'_>, usize),
    ent: &Prospective,
    idx: u8,
    staged: &[Event],
) -> bool {
    let code = prog.static_cond(ent.card, ent.face, idx);
    if code == static_cond::NONE {
        return true;
    }
    let (mask, n) = prog.static_cond_arg(ent.card, ent.face, idx);
    let (n, not) = (n & !static_cond::NOT, n & static_cond::NOT != 0);
    let seat = usize::from(ent.ctl);
    let met = match code {
        static_cond::YARD_AT_LEAST => {
            let mut have = 0usize;
            for &c in zone::segment(r.order, r.zones, r.index, zone::graveyard(seat)) {
                let c = usize::from(c);
                if c != si
                    && let Some(e) = chars::get(ch, c)
                    && (mask == 0 || chars::types(&e) & mask != 0)
                {
                    have += 1;
                }
            }
            have >= usize::from(n)
        }
        static_cond::HAND_AT_LEAST => {
            let h = zone::hand(seat);
            let held = zone::header_of(r.index, h)
                .and_then(|z| r.zones.get(z))
                .map_or(0, |z| usize::from(z.len));
            let own = r.slots.get(si).is_some_and(|s| s.zone == h);
            held - usize::from(own) >= usize::from(n)
        }
        // CR 614.12, 700.5: as it would exist on the battlefield, so its own
        // mana cost counts beside those of its controller's permanents.
        static_cond::DEVOTION_AT_LEAST => {
            let mut have = chars::devotion::of_card(prog, (ent.card, ent.face), mask as u8);
            for &c in zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)) {
                let c = usize::from(c);
                if c != si
                    && r.slots
                        .get(c)
                        .is_some_and(|s| s.status & zone::status::PHASED_OUT == 0)
                    && let Some(e) = chars::get(ch, c)
                    && e.controller() == ent.ctl
                {
                    let (card, face) = (copy_val::card(e.copy), copy_val::face(e.copy));
                    have += chars::devotion::of_card(prog, (card, face), mask as u8);
                }
            }
            have >= u32::from(n)
        }
        static_cond::LIFE_AT_LEAST => r.seats.get(seat).is_some_and(|s| s.life >= i32::from(n)),
        static_cond::CITYS_BLESSING | static_cond::HAS_DESIGNATION => {
            let id = if code == static_cond::HAS_DESIGNATION {
                mask
            } else {
                gx_state::event::designation::CITYS_BLESSING.into()
            };
            let held = r.seats.get(seat).map_or(0, |s| s.designations);
            gx_view::ce::designated(held, id)
        }
        static_cond::SOURCE_MATCHES => source_matches(prog, (r, si), ent, idx, mask, staged),
        _ => return true,
    };
    met != not
}

/// Counters of `kind` (`ANY_COUNTER` for any) on `ent` as it enters: existing
/// counters when transforming in place plus staged `AddCounters` rows (CR 614.12, 616.1f).
fn entering_counters<B: ?Sized>(
    r: &Regions<'_, B>,
    si: usize,
    ent: &Prospective,
    kind: u8,
    staged: &[Event],
) -> i16 {
    let any = kind == pf::atom::ANY_COUNTER;
    let mut total = ent.on_bf.then(|| r.slots.get(si)).flatten().map_or(0, |s| {
        gx_view::sba_cand::filter_count(r.counter_spill, s, kind) as u32
    });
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

/// Whether `SOURCE_MATCHES` passes for `ent` as it would enter (CR 614.12,
/// 611.3a, 122.1), including staged counters (CR 616.1f) and `SOURCE_ALT_PAID`.
fn source_matches<B: ?Sized>(
    prog: &dyn Program,
    (r, si): (&Regions<'_, B>, usize),
    ent: &Prospective,
    idx: u8,
    mask: u16,
    staged: &[Event],
) -> bool {
    if gx_state::mutant::on("entering-own-source-filter-ignored") {
        return true;
    }
    if mask & static_cond::SOURCE_ALT_PAID != 0 && !ent.alt_paid {
        return false;
    }
    let Some(f) = prog.static_cond_filter(ent.card, ent.face, idx) else {
        return true;
    };
    let cand = Candidate {
        sig: ent.sig,
        power: ent.power,
        toughness: ent.toughness,
        mana_value: ent.mana_value,
        subtypes: if f.reads_subtypes() {
            chars::filter_subtypes(prog, ent.subtypes, ent.changeling, f)
        } else {
            [0; pf::OBJECT_SUBTYPE_CELLS]
        },
        obj: ent.obj,
        commander: f.reads_commander() && ent.commander,
        defender: 0,
        counters: if f.reads_counters() {
            entering_counters(r, si, ent, f.counter_kind(), staged)
        } else {
            0
        },
        ..Candidate::default()
    };
    let cx = FilterCx {
        controller: ent.ctl,
        source: ent.obj,
        ..FilterCx::default()
    };
    pf::test(f, &cand, &cx)
}

/// Applies the permanent's own statics and any entering-batch effects up to `to_layer` in CR 613.1
/// layer order, own statics first (CR 613.7n, 611.2e).
pub(super) fn flush_own<B: ?Sized>(
    prog: &dyn Program,
    rc: (&Regions<'_, B>, &View<'_>, usize),
    ent: &mut Prospective,
    left: u8,
    (added, staged): (&[Event], &[Event]),
    upto: &mut u8,
    to_layer: u8,
) {
    if added.is_empty() {
        if to_layer >= layer::L5 && *upto == 0 {
            *upto = layer::L5;
            project_own(prog, rc, ent, left, staged, layer::L2..=layer::L5);
        }
        return;
    }
    for l in [layer::L2, layer::L4, layer::L5] {
        if l > *upto && l <= to_layer {
            project_own(prog, rc, ent, left, staged, l..=l);
            for p in super::super::changed::parts_in(prog, added).filter(|p| p.layer == l) {
                let you = ent.ctl;
                apply_part(prog, ent, &p, (you, left), None);
            }
            *upto = l;
        }
    }
}
