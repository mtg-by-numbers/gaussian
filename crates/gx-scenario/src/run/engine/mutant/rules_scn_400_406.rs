//! `gx-scenario::run::engine::mutant::rules_scn_400_406`: the wrong engines of
//! the rules chunk for CR 400 to 406 (zones, library, stack, exile). Each breaks
//! one mechanism of `gx-core`, `gx-view` or `gx-state` (its `HOMES` row), scoped
//! to the scenarios that prove it.

use super::super::{Game, Layout};
use super::hooks::Hooks;
use crate::run::Refusal;
use gx_state::event::{Event, EventKind};
use gx_state::zone;
use std::any::Any;

group! {
    RulesScn400;
    /// One card of each deck stays out of the library at the deal: the deck
    /// does not become the library (CR 401.1 broken).
    DeckCardLeftOutOfLibrary,
    /// A sideboard card joins the game at the deal, in its owner's library
    /// (CR 400.11a broken).
    SideboardJoinsTheGame,
    /// A permanent forgets the kicker its spell paid: the carry from the stack
    /// to the battlefield drops the cast flags (CR 400.7d broken).
    PermanentForgetsItsKicks,
    /// A departing seat's `SeatLeaves` row is written but its objects stay
    /// (CR 405.6h broken).
    LeaverObjectsStay,
    /// A zone-wide action stops one card short: the last card a graveyard
    /// lost to exile is put back (CR 400.12 broken).
    ZoneActionSkipsLastCard,
    /// A concession is taken only on the conceding seat's own turn (CR 405.6g
    /// broken).
    ConcedeOnlyOnOwnTurn,
    /// A concession sets life to 0 instead of leaving: the seat leaves at the
    /// next state-based check, not at once (CR 405.6g broken).
    ConcedeLeavesAtNextCheck,
    /// The draw step's draw is undone as the step begins: the card is back in
    /// the library when priority is first given, as if the action waited for
    /// priority (CR 405.6e broken).
    DrawWaitsForPriority,
    /// The end step gives priority in the cleanup step before the next
    /// seat's upkeep: the actions that end a step are followed by a priority
    /// round (CR 405.6e broken).
    CleanupGivesPriority,
    /// A creature the state-based check put into the graveyard is on the
    /// battlefield again when priority is given: the check waits for priority
    /// (CR 405.6f broken).
    StateBasedActionWaitsForPriority,
}

/// `dsl::STEPS` indexes the turn wrong engines read.
const DRAW: u8 = 2;
const UPKEEP_STEP: u8 = 1;
const END: u8 = 10;
const CLEANUP: u8 = 11;

/// This group declares no rule-wide row: each wrong engine is scoped.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DeckCardLeftOutOfLibrary,
        &["401.1"],
        &["a-decks-become-the-libraries-at-the-deal"],
    ),
    (
        M::SideboardJoinsTheGame,
        &["400.11a"],
        &["a-sideboard-card-is-outside-the-game"],
    ),
    (
        M::PermanentForgetsItsKicks,
        &["400.7d"],
        &["a-permanent-reads-the-kicker-its-spell-paid"],
    ),
    (
        M::LeaverObjectsStay,
        &["405.6h"],
        &["a-seat-that-leaves-takes-its-objects-with-it"],
    ),
    (
        M::ZoneActionSkipsLastCard,
        &["400.12"],
        &["an-action-on-a-zone-acts-on-every-card-in-it"],
    ),
    (
        M::ConcedeOnlyOnOwnTurn,
        &["405.6g"],
        &["a-seat-concedes-while-another-seat-holds-priority"],
    ),
    (
        M::ConcedeLeavesAtNextCheck,
        &["405.6g"],
        &["a-conceding-seat-leaves-the-game-immediately"],
    ),
    (
        M::ConcedeLeavesAtNextCheck,
        &["405.6h"],
        &["a-seat-that-leaves-takes-its-objects-with-it"],
    ),
    (
        M::DrawWaitsForPriority,
        &["405.6e"],
        &["turn-based-actions-happen-when-a-step-begins-before-priority"],
    ),
    (
        M::CleanupGivesPriority,
        &["405.6e"],
        &["turn-based-actions-at-a-steps-end-give-no-priority"],
    ),
    (
        M::StateBasedActionWaitsForPriority,
        &["405.6f"],
        &[
            "a-state-based-action-puts-nothing-on-the-stack",
            "state-based-actions-are-done-before-a-player-receives-priority",
        ],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DeckCardLeftOutOfLibrary, "gx-core::control::game"),
    (M::SideboardJoinsTheGame, "gx-state::zone"),
    (M::PermanentForgetsItsKicks, "gx-state::zone"),
    (M::LeaverObjectsStay, "gx-core::control::game"),
    (M::ZoneActionSkipsLastCard, "gx-core::exec"),
    (M::ConcedeOnlyOnOwnTurn, "gx-core::control::game"),
    (M::ConcedeLeavesAtNextCheck, "gx-core::control::game"),
    (M::DrawWaitsForPriority, "gx-core::control::step"),
    (M::CleanupGivesPriority, "gx-core::control::step"),
    (M::StateBasedActionWaitsForPriority, "gx-core::control::sba"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): the `after` and `dealt` hooks only, and no snapshot.
pub(super) const fn plan(m: M) -> super::HookPlan {
    if matches!(
        m,
        M::DrawWaitsForPriority | M::CleanupGivesPriority | M::StateBasedActionWaitsForPriority
    ) {
        return super::HookPlan::LANE;
    }
    super::HookPlan::ext(matches!(m, M::ZoneActionSkipsLastCard), false, false)
}

/// One card of each seat's library, the last, put into exile at the deal.
fn leave_one_card_out<G: Layout>(g: &mut Game<G>) -> Result<(), Refusal> {
    let n = g.n();
    let moves: Vec<(u16, usize)> = {
        let r = g.g.regions();
        (0..n)
            .filter_map(|seat| {
                zone::segment(r.order, r.zones, r.index, zone::library(seat))
                    .last()
                    .map(|&s| (s, seat))
            })
            .collect()
    };
    for (slot, seat) in moves {
        g.move_slot_dirty(
            slot as usize,
            zone::library(seat),
            zone::exile(n),
            zone::Pos::Top,
        )?;
    }
    Ok(())
}

/// A copy of each seat's last library card is created at the bottom of its
/// library, as a sideboard card the deal wrongly brought in.
fn bring_in_sideboard<G: Layout>(g: &mut Game<G>) {
    let n = g.n();
    let mut adds: Vec<(u8, usize, u16)> = Vec::new();
    {
        let r = g.g.regions();
        for seat in 0..n as u8 {
            let lib = zone::library(usize::from(seat));
            let card = zone::segment(r.order, r.zones, r.index, lib)
                .last()
                .and_then(|&s| r.slots.get(s as usize))
                .map(|s| s.card);
            let free = (0..r.slots.len()).find(|&i| zone::bit(r.free, i));
            if let (Some(card), Some(free)) = (card, free) {
                adds.push((seat, free, card));
            }
        }
    }
    for (seat, slot, card) in adds {
        let lib = zone::library(usize::from(seat));
        let ev = Event::zone_move(
            0,
            slot as u32,
            zone::pack_dest(lib, zone::Pos::Bottom),
            zone::Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(seat) << 24);
        let _ = g.emit(ev);
    }
}

impl Hooks for M {
    /// CR 401.1 and 400.11a broken at the deal.
    fn dealt<G: Layout>(self, g: &mut Game<G>) -> Result<(), Refusal> {
        match self {
            M::DeckCardLeftOutOfLibrary => leave_one_card_out(g)?,
            M::SideboardJoinsTheGame => bring_in_sideboard(g),
            _ => {}
        }
        Ok(())
    }

    /// CR 405.6g and 405.6h broken: the concession the wrong engine answers.
    fn concede<G: Layout>(self, g: &mut Game<G>, seat: u8) -> Option<u32> {
        match self {
            M::ConcedeOnlyOnOwnTurn if g.g.regions().turn_plan.active != seat => Some(1),
            M::ConcedeLeavesAtNextCheck => {
                if let Some(s) = g.g.regions().seats.get_mut(usize::from(seat)) {
                    s.life = 0;
                }
                Some(1)
            }
            M::LeaverObjectsStay => {
                let ev = Event::new(EventKind::SeatLeaves, 0).with_b(1u32 << seat);
                let _ = g.emit(ev);
                Some(1)
            }
            _ => None,
        }
    }

    /// CR 400.7d and 406.6 broken: the store a module wrote, rewritten.
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        match self {
            M::PermanentForgetsItsKicks => {
                let bf = zone::battlefield(g.n());
                let len = g.g.regions().slots.len();
                for si in 0..len {
                    let s = g.g.regions().slots[si];
                    if s.zone == bf && s.cast_flags & gx_prog::casting::kick::MASK != 0 {
                        g.write_slot(si, |sl| sl.cast_flags &= !gx_prog::casting::kick::MASK);
                    }
                }
            }
            M::ZoneActionSkipsLastCard => {
                let n = g.n();
                let exiled: Vec<(usize, usize)> = b
                    .slots
                    .iter()
                    .enumerate()
                    .filter_map(|(si, old)| {
                        let now = g.g.regions().slots.get(si)?;
                        let yard = (0..n).find(|&k| old.zone == zone::graveyard(k))?;
                        (now.zone == zone::exile(n)).then_some((si, yard))
                    })
                    .collect();
                if let Some(&(si, yard)) = exiled.last() {
                    g.move_slot_dirty(
                        si,
                        zone::exile(n),
                        zone::graveyard(yard),
                        zone::Pos::Top,
                    )?;
                }
            }
            M::DrawWaitsForPriority => {
                let now = g.g.regions().turn_plan.cursor;
                if now == DRAW && b.cursor != DRAW {
                    let n = g.n();
                    let drawn: Vec<(usize, usize)> = b
                        .slots
                        .iter()
                        .enumerate()
                        .filter_map(|(si, old)| {
                            let is = g.g.regions().slots.get(si).copied()?;
                            let seat = (0..n).find(|&k| old.zone == zone::library(k))?;
                            (is.zone == zone::hand(seat)).then_some((si, seat))
                        })
                        .collect();
                    for (si, seat) in drawn {
                        g.move_slot_dirty(
                            si,
                            zone::hand(seat),
                            zone::library(seat),
                            zone::Pos::Top,
                        )?;
                    }
                }
            }
            M::CleanupGivesPriority => {
                let now = g.g.regions().turn_plan.cursor;
                if now == UPKEEP_STEP && b.cursor == END {
                    g.g.regions().turn_plan.cursor = CLEANUP;
                    g.touched(None, None, gx_state::event::facet::TURN_PLAN);
                }
            }
            M::StateBasedActionWaitsForPriority => {
                let n = g.n();
                let dead: Vec<(usize, usize)> = b
                    .slots
                    .iter()
                    .enumerate()
                    .filter_map(|(si, old)| {
                        let is = g.g.regions().slots.get(si).copied()?;
                        let owner = (0..n).find(|&k| is.zone == zone::graveyard(k))?;
                        (old.zone == zone::battlefield(n)).then_some((si, owner))
                    })
                    .collect();
                for (si, owner) in dead {
                    g.move_slot_dirty(si, zone::graveyard(owner), zone::battlefield(n), zone::Pos::Top)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

