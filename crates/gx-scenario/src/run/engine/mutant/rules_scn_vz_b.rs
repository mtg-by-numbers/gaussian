// group: RulesScnVzB + SCOPED + PLAN
//! `gx-scenario::run::engine::mutant::rules_scn_vz_b`: the wrong engines of
//! the zones-and-resolution scenarios (CR 305.4, 400.3, 401.2, 603.6c, 609.3,
//! 614.8, 700.4, 704.3), each one edge of its rule, scoped to its scenarios.

use super::Before;
use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_prog::op::Opcode;
use gx_state::event::EventKind;
use gx_state::event::emit::shield_flag;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Pos, ZoneKind, status};
use std::any::Any;

group! {
    RulesScnVzB;
    /// A card bound for a hand or a library from the battlefield goes to its
    /// last controller's, not its owner's (CR 400.3 broken).
    BorrowedCardToControllersZone,
    /// A library a card joins is re-piled: its top card goes to the bottom
    /// (CR 401.2 broken).
    LibraryReorderedOnJoin,
    /// A card put into a library from a graveyard keeps the view it had there,
    /// face up to every seat (CR 401.2 broken).
    LibraryCardKeepsPublicView,
    /// A destroyed token is taken off the battlefield with no `ZoneMove`, so
    /// it is not read as dying (CR 700.4 broken).
    DestroyedTokenSkipsDying,
    /// A resolved leave ability's source card is returned to its owner's hand
    /// from exile or a library, not only from the zone it first went to
    /// (CR 603.6c broken).
    LeaveAbilityFollowsCard,
    /// A mill of more cards than the library holds mills none (CR 609.3 broken).
    OversizedMillDoesNothing,
    /// A card put from a hand onto the battlefield needs its owner's land
    /// play: with one used, or outside its owner's turn, it goes back
    /// (CR 305.4 broken).
    PutLandNeedsLandPlay,
    /// A regenerated creature dies and returns: a new object (CR 614.8 broken).
    RegenerationMakesNewObject,
    /// A regeneration shield replaces an exile too (CR 614.8 broken).
    RegenerationReplacesExile,
    /// The state-based check is not repeated: the last creature its actions
    /// put into a graveyard, when more than one went, is back (CR 704.3 broken).
    SbaCheckNotRepeated,
}

/// This group declares no rule-wide row: each wrong engine is scoped.
pub const ALL: &[(M, &[&str])] = &[];

/// Scoped wrong engines: CR ids and the stems each kills on an `[expect]`.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::BorrowedCardToControllersZone,
        &["400.3"],
        &["a-borrowed-card-goes-to-its-owners-hand-library-or-graveyard"],
    ),
    (
        M::LibraryReorderedOnJoin,
        &["401.2"],
        &["a-card-put-into-a-library-leaves-the-rest-in-their-order"],
    ),
    (
        M::LibraryCardKeepsPublicView,
        &["401.2"],
        &["a-graveyard-card-put-into-a-library-is-hidden-from-every-seat"],
    ),
    (
        M::DestroyedTokenSkipsDying,
        &["700.4"],
        &["a-token-that-dies-is-a-creature-dying"],
    ),
    (
        M::LeaveAbilityFollowsCard,
        &["603.6c"],
        &[
            "a-dies-trigger-finds-its-card-only-in-the-graveyard",
            "a-real-creature-whose-card-was-exiled-in-answer-does-not-come-back",
        ],
    ),
    (
        M::OversizedMillDoesNothing,
        &["609.3"],
        &["milling-more-cards-than-the-library-holds-mills-them-all"],
    ),
    (
        M::PutLandNeedsLandPlay,
        &["305.4"],
        &[
            "a-land-put-onto-the-battlefield-ignores-the-used-land-play",
            "a-land-is-put-onto-the-battlefield-in-another-seats-turn",
        ],
    ),
    (
        M::RegenerationMakesNewObject,
        &["614.8"],
        &["a-regenerated-creature-never-leaves-the-battlefield"],
    ),
    (
        M::RegenerationReplacesExile,
        &["614.8"],
        &["regeneration-does-not-replace-an-exile"],
    ),
    (
        M::SbaCheckNotRepeated,
        &["704.3"],
        &["state-based-actions-are-checked-again-until-none-apply"],
    ),
];

/// This group's snapshot and hook plan (`HookPlan::of`).
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

/// The slots that moved in the action `b` saw: `(slot, old zone, new zone)`.
fn moved<G: Layout>(g: &mut Game<G>, b: &Before) -> Vec<(usize, u8, u8)> {
    let r = g.g.regions();
    b.slots
        .iter()
        .enumerate()
        .filter_map(|(i, old)| {
            let now = r.slots.get(i)?;
            (now.zone != old.zone).then_some((i, old.zone, now.zone))
        })
        .collect()
}

/// CR 400.3 broken: a hand or library card goes to its last controller's
/// (a seat's library, hand and graveyard are zones `3s`, `3s + 1`, `3s + 2`).
fn to_controller<G: Layout>(g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
    let n = g.n();
    for (i, from, to) in moved(g, b) {
        let ctl = b.slots[i].controller();
        let wrong = to % 3 + 3 * ctl;
        let kind = zone::kind(to, n);
        let shelf = matches!(kind, ZoneKind::Hand | ZoneKind::Library);
        if from == zone::battlefield(n) && shelf && wrong != to && usize::from(ctl) < n {
            g.move_slot_dirty(i, to, wrong, Pos::Top)?;
        }
    }
    Ok(())
}

/// CR 401.2 broken: a library that gained a card puts its top card last.
fn repile<G: Layout>(g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
    let n = g.n();
    for (_, _, to) in moved(g, b) {
        let r = g.g.regions();
        let top = zone::segment(r.order, r.zones, r.index, to)
            .first()
            .copied();
        if let (ZoneKind::Library, Some(top)) = (zone::kind(to, n), top) {
            g.move_slot_dirty(usize::from(top), to, to, Pos::Bottom)?;
        }
    }
    Ok(())
}

/// CR 401.2 broken: a graveyard card in a library keeps its public view.
fn keep_view<G: Layout>(g: &mut Game<G>, b: &Before) {
    let n = g.n();
    for (i, from, to) in moved(g, b) {
        let (k0, k1) = (zone::kind(from, n), zone::kind(to, n));
        if (k0, k1) == (ZoneKind::Graveyard, ZoneKind::Library) {
            let known = b.slots[i].known;
            g.write_slot(i, |x| x.known = known);
        }
    }
}

/// CR 305.4 broken: a card put from a hand onto the battlefield goes
/// back when its owner's land play is used or it is not its owner's turn.
fn land_play<G: Layout>(g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
    let n = g.n();
    for (i, from, to) in moved(g, b) {
        let s = usize::from(from) / 3;
        let r = g.g.regions();
        let used = r.seats.get(s).is_some_and(|x| x.lands_played > 0);
        let hand = zone::kind(from, n) == ZoneKind::Hand && to == zone::battlefield(n);
        if hand && (used || usize::from(r.turn_plan.active) != s) {
            g.move_slot_dirty(i, to, from, Pos::Top)?;
        }
    }
    Ok(())
}

/// CR 614.8 broken: a creature its shield tapped dies and comes back.
fn regen_anew<G: Layout>(g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
    if g.log.of(EventKind::ShieldUse as u8) <= b.shield_uses {
        return Ok(());
    }
    let n = g.n();
    let bf = zone::battlefield(n);
    for i in 0..b.slots.len() {
        let (old, now) = (b.slots[i], g.g.regions().slots[i]);
        let tapped = now.status & status::TAPPED != 0 && old.status & status::TAPPED == 0;
        if now.zone == bf && old.zone == bf && tapped {
            let yard = zone::graveyard(usize::from(now.owner()));
            g.move_slot_dirty(i, bf, yard, Pos::Top)?;
            g.move_slot_dirty(i, yard, bf, Pos::Top)?;
        }
    }
    Ok(())
}

/// CR 704.3 broken: of two or more creatures an action's checks put into
/// a graveyard, the last moved is put back.
fn one_check<G: Layout>(g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
    let n = g.n();
    let bf = zone::battlefield(n);
    let died: Vec<(usize, u8)> = moved(g, b)
        .into_iter()
        .filter(|&(_, from, to)| from == bf && zone::kind(to, n) == ZoneKind::Graveyard)
        .map(|(i, _, to)| (i, to))
        .collect();
    let last = g
        .log
        .last(EventKind::ZoneMove as u8)
        .map(|e| ObjRef::from_u32(e.a).slot);
    if died.len() < 2 {
        return Ok(());
    }
    if let Some(&(i, yard)) = died.iter().find(|(i, _)| Some(*i as u16) == last) {
        g.move_slot_dirty(i, yard, bf, Pos::Top)?;
    }
    Ok(())
}

/// CR 603.6c broken: an ability that left the stack this action finds its
/// source's card in exile or a library and returns it to its owner's hand.
fn follow_card<G: Layout>(g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
    let n = g.n();
    let stack = zone::stack(n);
    for (i, old) in b.slots.iter().enumerate() {
        let now = g.g.regions().slots[i];
        if old.zone != stack || old.stack_source == 0 || now.zone == stack {
            continue;
        }
        let src = usize::from(ObjRef::from_u32(old.stack_source).slot);
        let Some(card) = g.g.regions().slots.get(src).copied() else {
            continue;
        };
        let kind = zone::kind(card.zone, n);
        if matches!(kind, ZoneKind::Exile | ZoneKind::Library) {
            let hand = zone::hand(usize::from(card.owner()));
            g.move_slot_dirty(src, card.zone, hand, Pos::Top)?;
        }
    }
    Ok(())
}

impl Hooks for M {
    /// `OversizedMillDoesNothing`: the count reads 0 past the library.
    fn regs<G: Layout>(self, g: &mut Game<G>, code: Opcode, mut regs: [u32; 8]) -> [u32; 8] {
        let seat = regs[0] as usize;
        if self == M::OversizedMillDoesNothing
            && code == Opcode::Mill
            && seat < usize::from(g.seats)
        {
            let r = g.g.regions();
            let lib = zone::segment(r.order, r.zones, r.index, zone::library(seat)).len();
            if regs[1] as usize > lib {
                regs[1] = 0;
            }
        }
        regs
    }

    /// `DestroyedTokenSkipsDying` and `RegenerationReplacesExile`: the op the
    /// wrong engine answers itself, with no `ZoneMove`.
    fn op<G: Layout>(self, g: &mut Game<G>, code: Opcode, regs: &[u32; 8]) -> Option<u32> {
        let si = usize::from(ObjRef::from_u32(regs[0]).slot);
        let n = g.n();
        let s = g.g.regions().slots.get(si).copied()?;
        if s.zone != zone::battlefield(n) {
            return None;
        }
        match (self, code) {
            (M::DestroyedTokenSkipsDying, Opcode::Destroy) if s.status & status::TOKEN != 0 => {
                g.move_slot_dirty(si, s.zone, zone::exile(n), Pos::Top)
                    .ok()?;
                Some(1)
            }
            (M::RegenerationReplacesExile, Opcode::Exile) => {
                let r = g.g.regions();
                let k = (0..r.shields.len()).find(|&k| {
                    r.shields[k].recipient == regs[0]
                        && r.shields[k].flags & shield_flag::REGENERATION != 0
                        && r.shields[k].remaining > 0
                })?;
                r.shields[k].remaining = 0;
                g.write_slot(si, |x| x.status |= status::TAPPED);
                Some(1)
            }
            _ => None,
        }
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        match self {
            M::BorrowedCardToControllersZone => to_controller(g, b),
            M::LibraryReorderedOnJoin => repile(g, b),
            M::LibraryCardKeepsPublicView => {
                keep_view(g, b);
                Ok(())
            }
            M::PutLandNeedsLandPlay => land_play(g, b),
            M::LeaveAbilityFollowsCard => follow_card(g, b),
            M::RegenerationMakesNewObject => regen_anew(g, b),
            M::SbaCheckNotRepeated if b.decided => one_check(g, b),
            _ => Ok(()),
        }
    }
}
