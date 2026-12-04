//! `gx-scenario::run::engine::mutant::m1_t7`: the wrong engines of the
//! M1T-7 lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::super::{Game, Layout};
use super::hooks::Hooks;
use crate::run::Refusal;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use std::any::Any;

group! {
    M1T7;
    /// A this-turn cast permission outlives its turn (CR 601.3): the
    /// mark is put back after every turn sweep, so the card stays castable
    /// from its graveyard for the rest of the game.
    TurnPermitNeverExpires,
    /// A this-turn cast permission follows its card through a zone change
    /// (CR 400.7 broken): a mark whose card became a new object is re-aimed
    /// at the new one, so a card that left the graveyard and came back is
    /// still offered.
    TurnPermitFollowsTheCard,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TurnPermitNeverExpires,
        &["601.3"],
        &["cast-target-card-from-graveyard-this-turn"],
    ),
    (
        M::TurnPermitFollowsTheCard,
        &["400.7", "601.3"],
        &["cast-target-card-from-graveyard-this-turn"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TurnPermitNeverExpires, "gx-core::control::cast::origin"),
    (M::TurnPermitFollowsTheCard, "gx-core::control::cast::origin"),
];

/// One live this-turn cast permission: the card it marks and the seat it
/// names.
type Permit = (u32, u16);

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): the `before` hook only, to save the live marks.
pub(super) const fn plan(m: M) -> super::HookPlan {
    match m {
        M::TurnPermitNeverExpires | M::TurnPermitFollowsTheCard => {
            super::HookPlan::ext(false, false, true)
        }
    }
}

/// Every live `CAST_THIS_TURN` row, as its card and seat.
fn permits<G: Layout>(g: &mut Game<G>) -> Vec<Permit> {
    let mut out = Vec::new();
    let r = g.g.regions();
    for i in gx_core::marks::used_rows(r.links_free, r.links.len()) {
        if let Some(rec) = r.links.get(i)
            && rec.link == gx_core::marks::link::CAST_THIS_TURN
        {
            out.push((rec.owner, rec.value));
        }
    }
    out
}

/// Writes (or rewrites) the `CAST_THIS_TURN` row of `owner`, holding `value`.
fn mark<G: Layout>(g: &mut Game<G>, (owner, value): Permit) {
    let r = g.g.regions();
    let same = |rec: &LinkedAbilityRecord| {
        rec.owner == owner && rec.link == gx_core::marks::link::CAST_THIS_TURN
    };
    let found = (0..r.links.len()).find(|&i| {
        !free(r.links_free, i) && r.links.get(i).is_some_and(same)
    });
    let row = found.or_else(|| (0..r.links.len()).find(|&i| free(r.links_free, i)));
    let Some(row) = row else { return };
    r.links[row] = LinkedAbilityRecord {
        owner,
        link: gx_core::marks::link::CAST_THIS_TURN,
        value,
    };
    if let Some(w) = r.links_free.get_mut(row / 32) {
        *w &= !(1 << (row % 32));
    }
}

/// Whether pool row `i` is unused.
fn free(mask: &[u32], i: usize) -> bool {
    mask.get(i / 32).is_some_and(|w| w & (1 << (i % 32)) != 0)
}

impl Hooks for M {
    /// The live marks, so the wrong engine can put them back after an action
    /// that swept them or moved their card.
    fn before<G: Layout>(
        self,
        g: &mut Game<G>,
        _code: Option<gx_prog::op::Opcode>,
        _regs: &[u32; 8],
    ) -> Option<Box<dyn Any>> {
        let saved: Box<dyn Any> = Box::new(permits(g));
        Some(saved)
    }

    /// CR 601.3 broken: every permission a resolving ability granted
    /// is written again after the turn sweep, so it never ends. CR 400.7
    /// broken: a mark whose card is a new object is re-aimed at the card
    /// wherever it is now, so the permission follows it across a zone change.
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &super::Before,
        saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        let Some(rows) = saved.and_then(|x| x.downcast_ref::<Vec<Permit>>()) else {
            return Ok(());
        };
        match self {
            M::TurnPermitNeverExpires => {
                for &row in rows {
                    mark(g, row);
                }
            }
            M::TurnPermitFollowsTheCard => {
                for &(owner, value) in rows {
                    let obj = gx_state::store::ObjRef::from_u32(owner);
                    let now = {
                        let r = g.g.regions();
                        let live = gx_state::store::resolve(r.slots, obj).is_some();
                        let inc = r.slots.get(usize::from(obj.slot)).map(|s| s.incarnation);
                        (!live).then_some(inc).flatten()
                    };
                    if let Some(incarnation) = now {
                        let here = gx_state::store::ObjRef {
                            slot: obj.slot,
                            incarnation,
                        };
                        mark(g, (here.to_u32(), value));
                    }
                }
            }
        }
        Ok(())
    }
}
