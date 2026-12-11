//! `gx-scenario::run::engine::mutant::core_copy`: the wrong engines of the
//! CORE-4 lane, layer 1a copy effects (CR 707.2, 613.1a, 613.2, 613.2a, 707.9b).
//!
//! Each one breaks one mechanism the lane built: the layer-1a part the
//! compile side serves (`CopyPartIgnored`), the timestamp order the view's 1a
//! walk applies the entries in (`CopyLatestFirst`), the `CopyVal` the engine
//! reads as the effect begins (`CopyValueReadsPrinted`), and keeping a copy
//! exception's patch when copying a copy (`CopyExceptionPatchDropped`). A
//! fixture, never a game.

// Every wrong engine of this lane breaks a copy rule, so the names share it.
#![allow(clippy::enum_variant_names)]

use super::hooks::Hooks;
use super::Before;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::event::{EmitDerived, EventKind, facet};
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::ce::part::{Op, Program, copy_val, layer};
use gx_view::derive::Buffer;
use std::any::Any;

group! {
    CoreCopy;
    /// The copy change's part adds nothing: `ADD_EFFECT` serves a layer-7c
    /// +0/+0 part in its place, so the affected object keeps its own values
    /// (CR 707.2, 613.1a).
    CopyPartIgnored,
    /// Layer-1a copy entries apply in reverse timestamp order, so the oldest
    /// copy wins among several (CR 613.2, 613.2a).
    CopyLatestFirst,
    /// `COPY_VALUE` packs the printed card and face of the object it reads,
    /// ignoring the 1a change that object already had: a copy of a copy is
    /// the printed card (CR 613.2a, 707.3).
    CopyValueReadsPrinted,
    /// Copying a copy that carries a copy-exception patch drops the exception
    /// patch byte from the new copy's `CopyVal`, so the exception's
    /// characteristics are not copied onto the second copy (CR 707.9b broken).
    CopyExceptionPatchDropped,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: each breaks one copy scenario's own mechanism,
/// so it is claimed by that scenario's stem and never tries the other
/// scenarios that cite the same rule (a token copy loses its values, a copy of
/// a copy reads printed ones, and the oldest of two copies wins).
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CopyPartIgnored,
        &["613.1a", "707.2", "613.2", "613.2a", "707.3"],
        &[
            "a-creature-becomes-a-copy-until-end-of-turn",
            "copy-effects-apply-in-timestamp-order-before-face-down",
            "a-copy-of-a-copied-creature-takes-the-copied-values",
        ],
    ),
    (
        M::CopyLatestFirst,
        &["613.2", "613.2a"],
        &["copy-effects-apply-in-timestamp-order-before-face-down"],
    ),
    (
        M::CopyValueReadsPrinted,
        &["613.2a", "707.3"],
        &["a-copy-of-a-copied-creature-takes-the-copied-values"],
    ),
    (
        M::CopyExceptionPatchDropped,
        &["707.9b"],
        &["a-copy-of-a-copy-keeps-its-exception-values"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CopyPartIgnored, "gx-compile::layout::copy"),
    (M::CopyLatestFirst, "gx-view::chars"),
    (M::CopyValueReadsPrinted, "gx-core::exec::copy_value"),
    (M::CopyExceptionPatchDropped, "gx-state::emit::patch"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): `CopyValueReadsPrinted` reads `chars` before an action,
/// and `CopyExceptionPatchDropped` snapshots slots and patch-add count.
pub(super) const fn plan(m: M) -> super::HookPlan {
    match m {
        M::CopyExceptionPatchDropped => super::HookPlan::ext(true, false, true),
        _ => super::HookPlan::ext(false, false, true),
    }
}

/// One battlefield slot as `CopyValueReadsPrinted` saw it before an action:
/// its slot, its copy value, and its own printed card and face.
type SlotBefore = (usize, u32, u16, u8);

/// The live layer-1a copy records of the game: their store index and the
/// `CopyVal` their `COPY_VALUE` left.
fn copies<G: Layout>(g: &mut Game<G>) -> Vec<(usize, u32)> {
    let r = g.g.regions();
    let mut out = Vec::new();
    for k in 0..r.ce.len() {
        if r.ce_free
            .get(k / 32)
            .is_some_and(|w| w & (1 << (k % 32)) != 0)
        {
            continue;
        }
        let rec = r.ce[k];
        let is_copy = g
            .prog
            .part(rec.routine, rec.part)
            .is_some_and(|p| p.layer == layer::L1A && p.op == Op::Copy);
        if is_copy {
            out.push((k, copy_val::from_regs(rec.regs)));
        }
    }
    out
}

/// The one object a copy record applies to, when it names one (`scope` is 0
/// for a set, CR 611.2c).
fn scope_slot<G: Layout>(g: &mut Game<G>, k: usize) -> Option<usize> {
    let scope = g.g.regions().ce.get(k)?.scope;
    (scope != 0).then(|| usize::from(ObjRef::from_u32(scope).slot))
}

impl Hooks for M {
    fn before<G: Layout>(
        self,
        g: &mut Game<G>,
        _code: Option<gx_prog::op::Opcode>,
        _regs: &[u32; 8],
    ) -> Option<Box<dyn Any>> {
        if self == M::CopyExceptionPatchDropped {
            return Some(Box::new(g.log.of(EventKind::PatchAdd as u8)));
        }
        if self != M::CopyValueReadsPrinted {
            return None;
        }
        let bf = gx_state::zone::battlefield(g.n());
        let held: Vec<(usize, u16, u8)> = {
            let r = g.g.regions();
            r.slots
                .iter()
                .enumerate()
                .filter(|(_, s)| s.zone == bf)
                .map(|(i, s)| (i, s.card, s.face))
                .collect()
        };
        gx_view::chars::pull(&*g.g, &mut *g.d, &g.prog, &mut *g.walk).ok()?;
        let v = g.d.view();
        let slots: Vec<SlotBefore> = held
            .into_iter()
            .filter_map(|(i, card, face)| {
                let e = gx_view::chars::get(&v, i)?;
                Some((i, e.copy, card, face))
            })
            .collect();
        Some(Box::new(slots))
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        match self {
            M::CopyLatestFirst => latest_first(g),
            M::CopyValueReadsPrinted => match saved.and_then(|s| s.downcast_ref::<Vec<SlotBefore>>())
            {
                Some(slots) => reads_printed(g, slots),
                None => Ok(()),
            },
            M::CopyExceptionPatchDropped => {
                let before_adds = saved
                    .and_then(|s| s.downcast_ref::<u32>())
                    .copied()
                    .unwrap_or(0);
                drop_copied_patch(g, b, before_adds)
            }
            M::CopyPartIgnored => Ok(()),
        }
    }
}

/// Notes that records changed outside `emit`: the next `ce` refresh rebuilds
/// its entries and `chars` re-derives every slot (03 "Incremental behaviour").
fn mark_records<G: Layout>(g: &mut Game<G>) {
    {
        let mut dr = g.d.regions();
        dr.bump_ce_records();
    }
    g.touched(None, None, facet::CE);
}

/// [`M::CopyLatestFirst`] (CR 613.2, 613.2a): the live copy records'
/// timestamps are reversed, so `ce`'s sort puts the newest copy entry first
/// and the oldest one applies last.
fn latest_first<G: Layout>(g: &mut Game<G>) -> Result<(), Refusal> {
    let cs = copies(g);
    if cs.len() < 2 {
        return Ok(());
    }
    let mut ts: Vec<u32> = cs.iter().map(|&(k, _)| g.g.regions().ce[k].ts).collect();
    ts.reverse();
    {
        let r = g.g.regions();
        for (&(k, _), &t) in cs.iter().zip(ts.iter()) {
            if let Some(rec) = r.ce.get_mut(k) {
                rec.ts = t;
            }
        }
    }
    // A record written outside `emit`: the next `ce` rebuild must see it,
    // and the swap is a new order, not a new entry (CR 613.2a).
    mark_records(g);
    Ok(())
}

/// [`M::CopyValueReadsPrinted`] (CR 613.2a, 707.3): every live copy record
/// whose `CopyVal` is another object's copy value takes that object's printed
/// card and face instead, as if `COPY_VALUE` had ignored the object's own 1a
/// change.
fn reads_printed<G: Layout>(g: &mut Game<G>, slots: &[SlotBefore]) -> Result<(), Refusal> {
    let mut changes: Vec<(usize, u32)> = Vec::new();
    for (k, v) in copies(g) {
        let own = scope_slot(g, k);
        // The object this effect copied had already become a copy: its own
        // printed card differs from the value that was read.
        let found = slots.iter().find(|&&(i, copy, card, _)| {
            Some(i) != own && copy == v && u32::from(card) != u32::from(copy_val::card(v))
        });
        let Some(&(_, _, card, face)) = found else {
            continue;
        };
        changes.push((k, copy_val::pack(card, face, 0)));
    }
    if changes.is_empty() {
        return Ok(());
    }
    {
        let r = g.g.regions();
        for (k, v) in changes {
            if let Some(rec) = r.ce.get_mut(k) {
                rec.regs = copy_val::to_regs(v);
            }
        }
    }
    mark_records(g);
    Ok(())
}

/// [`M::CopyExceptionPatchDropped`] (CR 707.9b broken): drops the exception
/// patch byte from a newly made copy's `CopyVal` (both a token copy created
/// without a new `PatchAdd` and any layer-1a copy record carrying a patch),
/// leaving the first exception copy intact while stripping the exception from
/// copies of it.
fn drop_copied_patch<G: Layout>(
    g: &mut Game<G>,
    b: &Before,
    before_adds: u32,
) -> Result<(), Refusal> {
    let added_patch = g.log.of(EventKind::PatchAdd as u8) > before_adds;
    if !added_patch {
        let bf = zone::battlefield(g.n());
        let strip: Vec<(usize, u32)> = {
            let r = g.g.regions();
            r.slots
                .iter()
                .enumerate()
                .filter_map(|(si, s)| {
                    let is_new = b
                        .slots
                        .get(si)
                        .is_none_or(|w| w.incarnation != s.incarnation || w.zone != bf);
                    if zone::bit(r.free, si)
                        || s.zone != bf
                        || s.status & status::TOKEN == 0
                        || !is_new
                        || copy_val::patch(s.base) == 0
                    {
                        return None;
                    }
                    Some((si, copy_val::pack(copy_val::card(s.base), copy_val::face(s.base), 0)))
                })
                .collect()
        };
        for (si, v) in strip {
            g.write_slot(si, |s| s.base = v);
            g.touched(Some(si), None, facet::CHARS_BASE);
        }
    }
    let ce_strip: Vec<(usize, u32)> = copies(g)
        .into_iter()
        .filter(|&(_, v)| copy_val::patch(v) != 0)
        .map(|(k, v)| (k, copy_val::pack(copy_val::card(v), copy_val::face(v), 0)))
        .collect();
    if !ce_strip.is_empty() {
        {
            let r = g.g.regions();
            for (k, v) in ce_strip {
                if let Some(rec) = r.ce.get_mut(k) {
                    rec.regs = copy_val::to_regs(v);
                }
            }
        }
        mark_records(g);
    }
    Ok(())
}
