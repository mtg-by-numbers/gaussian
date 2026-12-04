//! `gx-scenario::run::engine::mutant::pb12`: the wrong engines of the partial
//! burndown lane 12 for the printed numbers a face carries and the layer-1
//! values a face-down permanent shows (CR 301.7b, 306.5a, 310.4a, 613.2b,
//! 613.2c). A fixture, never a game.

use super::hooks::Hooks;
use crate::dsl::Def;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_prog::spell::Timing;
use gx_state::event::{EmitDerived, facet};
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone::{self, status};
use gx_view::ce::part::{Face, Op, Program, copy_val, layer};
use gx_view::derive::Buffer;

group! {
    Pb12;
    /// The program answers a printed loyalty of 0, so a planeswalker off the
    /// battlefield has no loyalty number (CR 306.5a broken).
    PrintedLoyaltyZero,
    /// The program answers a printed defense of 0 (CR 310.4a broken).
    PrintedDefenseZero,
    /// A Vehicle that becomes a creature serves a 0/0 printed size
    /// (CR 301.7b broken).
    VehicleSizeZero,
    /// Layer 1b leaves a face-down permanent its printed name (CR 613.2b
    /// broken).
    FaceDownKeepsName,
    /// A copy effect takes the printed card of a face-down permanent instead
    /// of its layer-1 profile (CR 613.2c broken).
    CopyReadsLayer0,
}

/// This group's wrong engines: each one is a claim-scoped guard, so none is
/// rule-wide (a rule-wide row would try the wrong engine on every scenario
/// that cites the id).
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PrintedLoyaltyZero,
        &["306.5a"],
        &["a-planeswalkers-loyalty-off-the-battlefield-is-printed"],
    ),
    (
        M::PrintedDefenseZero,
        &["310.4a"],
        &["a-battles-defense-off-the-battlefield-is-printed"],
    ),
    (
        M::VehicleSizeZero,
        &["301.7b"],
        &["a-crewed-vehicle-has-its-printed-size"],
    ),
    (
        M::FaceDownKeepsName,
        &["613.2b"],
        &["a-face-down-permanent-has-no-name"],
    ),
    (
        M::CopyReadsLayer0,
        &["613.2c"],
        &["a-copy-takes-the-face-down-profile"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PrintedLoyaltyZero, "gx-view::chars"),
    (M::PrintedDefenseZero, "gx-view::chars"),
    (M::VehicleSizeZero, "gx-view::chars"),
    (M::FaceDownKeepsName, "gx-view::chars"),
    (M::CopyReadsLayer0, "gx-view::chars"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): the after hooks need no slot or life snapshot, and no
/// `before` hook.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

impl Hooks for M {
    /// `VehicleSizeZero`: a Vehicle's face serves a 0/0 printed size, so the
    /// permanent that becomes a creature is no 3/3 (CR 301.7b broken).
    fn row(self, d: &Def, face: &mut Face, _timing: &mut Timing) {
        if self == M::VehicleSizeZero && d.statics.subtypes.iter().any(|s| s == "Vehicle") {
            face.power = 0;
            face.toughness = 0;
        }
    }

    /// The store (and the layer-1 entry) broken after an action, outside
    /// `emit`.
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &super::Before,
        _saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        match self {
            M::FaceDownKeepsName => face_down_keeps_name(g),
            M::CopyReadsLayer0 => copy_reads_layer0(g),
            _ => Ok(()),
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

/// Whether `rec` is a live part `op` of `layer` of `prog`.
fn entry_is(
    prog: &dyn Program,
    rec: &gx_state::store::d06_layers::CeRecord,
    lay: u8,
    op: Op,
) -> bool {
    prog.part(rec.routine, rec.part)
        .is_some_and(|p| p.layer == lay && p.op == op)
}

/// [`M::FaceDownKeepsName`] (CR 613.2b broken): layer 1b applies the face-down
/// profile but leaves the entry its printed name, so the name is not part of
/// what a face-down permanent shows (CR 708.2a).
fn face_down_keeps_name<G: Layout>(g: &mut Game<G>) -> Result<(), Refusal> {
    gx_view::chars::pull(&*g.g, &mut *g.d, &g.prog, &mut *g.walk)
        .map_err(|e| Refusal::Refused(format!("chars pull failed: {e:?}")))?;
    let bf = zone::battlefield(g.n());
    let names: Vec<(usize, u32)> = {
        let r = g.g.regions();
        r.slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.zone == bf && s.status & status::FACE_DOWN != 0)
            .map(|(i, s)| (i, g.prog.face(s.card, s.face).name))
            .collect()
    };
    if names.is_empty() {
        return Ok(());
    }
    let parts = g.d.parts();
    for (i, name) in names {
        let at = ChEntry::SIZE * i + core::mem::offset_of!(ChEntry, name);
        if let Some(b) = parts.chars.get_mut(at..at + 4) {
            b.copy_from_slice(&name.to_le_bytes());
        }
    }
    Ok(())
}

/// [`M::CopyReadsLayer0`] (CR 613.2c broken): every live layer-1a copy record
/// whose `CopyVal` names a face-down profile takes the permanent's printed card
/// and face instead, as though the copiable values were its layer-0 ones.
fn copy_reads_layer0<G: Layout>(g: &mut Game<G>) -> Result<(), Refusal> {
    let changes: Vec<(usize, u32)> = {
        let prog: &dyn Program = &g.prog;
        let r = g.g.regions();
        let mut changes = Vec::new();
        for k in 0..r.ce.len() {
            if r.ce_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) != 0)
                || !entry_is(prog, &r.ce[k], layer::L1A, Op::Copy)
            {
                continue;
            }
            let v = copy_val::from_regs(r.ce[k].regs);
            if copy_val::face(v) & copy_val::PROFILE != 0 {
                changes.push((k, copy_val::pack(copy_val::card(v), 0, 0)));
            }
        }
        changes
    };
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
