//! `gx-scenario::run::engine::mutant::rules_scn_701_708`: the wrong engines of
//! the rules chunk for CR 701 to 708 (copying and face-down permanents). Each
//! breaks one mechanism of `gx-state` or `gx-view` (its `HOMES` row), scoped to
//! the scenarios that prove it.

use super::Before;
use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Pos};
use gx_view::ce::part::{Op, Program, layer};
use std::any::Any;

group! {
    RulesScn701;
    /// A permanent that becomes a copy of something else is made a new
    /// object, as a zone change would: it leaves and re-enters the
    /// battlefield and loses what affected the old object (CR 707.4 broken).
    BecomingCopyIsANewObject,
}

/// This group declares no rule-wide row: each wrong engine is scoped.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::BecomingCopyIsANewObject,
        &["707.4"],
        &[
            "a-permanent-that-becomes-a-copy-triggers-no-enters-ability",
            "a-permanent-that-becomes-a-copy-keeps-its-noncopy-effects",
        ],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    // A copy is a layer-1a entry on the same object (`CeAdd`), not a move.
    (M::BecomingCopyIsANewObject, "gx-state::event"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): it reads the slots before the action.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(true, false, false)
}

/// The scopes of the live layer-1a copy records: the one object a record
/// applies to, or `None` for a set (CR 611.2c).
fn copied<G: Layout>(g: &mut Game<G>) -> Vec<Option<ObjRef>> {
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
            out.push((rec.scope != 0).then(|| ObjRef::from_u32(rec.scope)));
        }
    }
    out
}

impl Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        let (bf, ex) = (zone::battlefield(g.n()), zone::exile(g.n()));
        let scopes = copied(g);
        let len = g.g.regions().slots.len();
        for si in 0..len {
            let Some(now) = g.g.regions().slots.get(si).copied() else {
                continue;
            };
            if now.zone != bf {
                continue;
            }
            match self {
                // The copy is a zone change: a new object enters (CR 400.7).
                M::BecomingCopyIsANewObject => {
                    let hit = scopes
                        .iter()
                        .any(|o| o.is_some_and(|o| usize::from(o.slot) == si && o.incarnation == now.incarnation));
                    if hit {
                        g.move_slot_dirty(si, bf, ex, Pos::Top)?;
                        g.move_slot_dirty(si, ex, bf, Pos::Top)?;
                    }
                }
            }
        }
        Ok(())
    }
}
