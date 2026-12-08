//! `gx-scenario::run::engine::mutant::rules_scn_400_603b`: the wrong engines
//! of the second rules chunk for CR 400 to 603 (cards outside the game,
//! static abilities, cost changes against objects already on the stack). Each
//! breaks one mechanism of `gx-core`, `gx-view` or `gx-state` (its `HOMES`
//! row), scoped to the scenarios that prove it.

use super::super::{Game, Layout};
use super::hooks::Hooks;
use crate::run::Refusal;
use gx_state::event::{Event, EventKind, mana};
use gx_state::zone;
use std::any::Any;

group! {
    RulesScn400b;
    /// A static ability's effect waits while any object is on the stack, as
    /// if the ability were put there (CR 405.6b broken; engine point).
    StaticWaitsForStack,
    /// A permanent entering while an object is on the stack reprices it: one
    /// generic mana comes back to the active seat's pool, as if the cost
    /// change reached the spell or ability already there (CR 601.8 and
    /// 602.4 broken).
    CostChangeRepricesStack,
    /// An effect on a zone reaches a card outside the game: a copy of an
    /// exiled card joins the exile zone (CR 400.11c broken).
    EffectReachesSideboard,
    /// A spell cast from exile by a granted permission drops its `cast_as`
    /// marker on the new stack object, so the rest of that effect cannot
    /// find it on the stack (CR 400.7g broken).
    CastPermissionDroppedOnStack,
    /// A rules-only effect over a live set is locked as it is made, so a
    /// creature that enters later is outside it (CR 611.2c broken; engine
    /// point).
    LiveEffectLocked,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::StaticWaitsForStack, "static-waits-for-stack"),
    (M::LiveEffectLocked, "live-effect-locked"),
];

/// This group declares no rule-wide row: each wrong engine is scoped.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::StaticWaitsForStack,
        &["405.6b"],
        &["a-static-ability-never-goes-on-the-stack"],
    ),
    (
        M::CostChangeRepricesStack,
        &["601.8"],
        &["a-cost-reducer-entering-leaves-a-spell-on-the-stack-paid"],
    ),
    (
        M::CostChangeRepricesStack,
        &["602.4"],
        &["a-cost-increase-entering-leaves-an-ability-on-the-stack-paid"],
    ),
    (
        M::EffectReachesSideboard,
        &["400.11c"],
        &["an-effect-on-a-zone-leaves-the-sideboard-alone"],
    ),
    (
        M::CastPermissionDroppedOnStack,
        &["400.7g"],
        &["a-granted-cast-permission-follows-the-card-to-the-stack"],
    ),
    (
        M::LiveEffectLocked,
        &["611.1"],
        &["a-rules-only-effect-reaches-creatures-that-enter-later"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::StaticWaitsForStack, "gx-view::chars::scope"),
    (M::CostChangeRepricesStack, "gx-core::cost"),
    (M::EffectReachesSideboard, "gx-core::exec"),
    (M::CastPermissionDroppedOnStack, "gx-state::event::emit"),
    (M::LiveEffectLocked, "gx-view::chars::scope"),
];

/// The snapshot and hook plan of one of this group's wrong engines: the
/// `after` hook with the slot snapshot, and no other snapshot.
pub(super) const fn plan(m: M) -> super::HookPlan {
    super::HookPlan::ext(
        matches!(
            m,
            M::CostChangeRepricesStack
                | M::EffectReachesSideboard
                | M::CastPermissionDroppedOnStack
        ),
        false,
        false,
    )
}

impl Hooks for M {
    /// CR 601.8, 602.4 and 400.11c broken: the store a module wrote, rewritten.
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        let n = g.n();
        match self {
            M::CostChangeRepricesStack => {
                let (stacked, entered) = {
                    let r = g.g.regions();
                    let stacked =
                        !zone::segment(r.order, r.zones, r.index, zone::stack(n)).is_empty();
                    let entered = b.slots.iter().enumerate().any(|(si, old)| {
                        old.zone != zone::battlefield(n)
                            && r.slots
                                .get(si)
                                .is_some_and(|s| s.zone == zone::battlefield(n))
                    });
                    (stacked, entered)
                };
                if stacked && entered {
                    let seat = g.g.regions().turn_plan.active;
                    let key = mana::key(0, 5, mana::GENERIC);
                    let ev = Event::new(EventKind::AddMana, 0)
                        .with_seat(seat)
                        .with_c(mana::word(key, 1));
                    g.emit(ev)?;
                }
            }
            M::EffectReachesSideboard => {
                let exiled: Option<(u8, u16)> = {
                    let r = g.g.regions();
                    b.slots.iter().enumerate().find_map(|(si, old)| {
                        let seat = (0..n).find(|&k| old.zone == zone::graveyard(k))?;
                        let now = r.slots.get(si)?;
                        (now.zone == zone::exile(n)).then_some((seat as u8, now.card))
                    })
                };
                let free = {
                    let r = g.g.regions();
                    (0..r.slots.len()).find(|&i| zone::bit(r.free, i))
                };
                if let (Some((seat, card)), Some(free)) = (exiled, free) {
                    let ev = Event::zone_move(
                        0,
                        free as u32,
                        zone::pack_dest(zone::exile(n), zone::Pos::Top),
                        zone::Cause::Create,
                    )
                    .with_b(u32::from(card) | u32::from(seat) << 24);
                    g.emit(ev)?;
                }
            }
            M::CastPermissionDroppedOnStack => {
                // `gx_core::control::cast::suspend::SUSPEND` (`pub(crate)`).
                const SUSPEND_CAST_AS: u8 = 17;
                let (exile, stack) = (zone::exile(n), zone::stack(n));
                let reset: Vec<usize> = {
                    let r = g.g.regions();
                    b.slots
                        .iter()
                        .enumerate()
                        .take(r.slots.len())
                        .filter_map(|(si, old)| {
                            let now = r.slots[si];
                            (old.zone == exile
                                && now.zone == stack
                                && now.cast_as == SUSPEND_CAST_AS)
                                .then_some(si)
                        })
                        .collect()
                };
                for si in reset {
                    g.write_slot(si, |s| s.cast_as = 0);
                }
            }
            M::StaticWaitsForStack | M::LiveEffectLocked => {}
        }
        Ok(())
    }
}
