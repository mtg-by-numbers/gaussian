//! `gx-scenario::run::engine::mutant::cr_701`: keyword-action mutations
//! (CR 701.3, 701.6, 701.8, 701.13, 701.17, 701.18, 701.26, 701.37): the store
//! broken after an action by moving cards back or elsewhere, restoring an
//! attachment the action moved, dropping a designation, or flipping the
//! tapped status, outside `emit`.

use super::super::{Game, Layout};
use super::{Before, Mutation};
use crate::run::Refusal;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, Pos, status};

group! {
    Cr701;
    /// A destroyed permanent stays on the battlefield (CR 701.8a).
    DestroyKept,
    /// A destroyed permanent goes to its controller's graveyard, not its
    /// owner's (CR 701.8a).
    DestroyToControllersYard,
    /// A mill that would empty the library stops one card short: the last
    /// card stays in the library (CR 701.17d).
    MillShortStops,
    /// An object exiled from a hand or a graveyard stays there (CR 701.13a).
    ExileOnlyFromPlay,
    /// A permanent exiled from the battlefield goes to its owner's
    /// graveyard instead (CR 701.13a).
    ExileToYard,
    /// A mill puts only the first card into the graveyard (CR 701.17a).
    MillOneCard,
    /// A permanent tapped to pay an ability's cost is untapped again as the
    /// ability goes on the stack (CR 701.2a).
    ActivationRefunded,
    /// A spell cast from a hand never leaves it: the card goes back to the
    /// hand as it goes on the stack (CR 701.5a).
    CastStaysInHand,
    /// A countered spell stays on the stack (CR 701.6a).
    CounterIgnored,
    /// A countered spell goes to exile, not its owner's graveyard (CR 701.6a).
    CounteredToExile,
    /// A mill that would empty the library mills nothing (CR 701.17b).
    MillShortDoesNothing,
    /// A tapped permanent is untapped again by the action that tapped it
    /// (CR 701.26a).
    TapIgnored,
    /// An untapped permanent is tapped again by the action that untapped it
    /// (CR 701.26b).
    UntapIgnored,
    /// Playing a card is always casting it as a spell: a land card played
    /// from a hand resolves into its owner's graveyard like a spell that is
    /// no permanent, and the turn's land play is not used (CR 701.18b).
    PlayAlwaysSpell,
    /// The monstrous designation is not recorded: a permanent that becomes
    /// monstrous is not monstrous afterwards (CR 701.37a).
    MonstrousNotDesignated,
    /// A countered spell goes to its controller's graveyard, not its owner's
    /// (CR 701.6b).
    CounterToControllersYard,
    /// An indestructible permanent is not sacrificed: a sacrifice that moves
    /// one leaves it on the battlefield (CR 701.8c).
    IndestructibleStopsSacrifice,
    /// Attaching a permanent to a host does not move it: the attachment the
    /// action changed is put back where it was (CR 701.3, 701.3a).
    AttachReverted,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::CounterIgnored, &["701.6"]),
    (M::UntapIgnored, &["701.26b"]),
    (M::ExileOnlyFromPlay, &["701.13a"]),
    (M::DestroyKept, &["701.8", "701.8a"]),
    (M::ExileOnlyFromPlay, &["701.13", "701.13a"]),
    (M::ExileToYard, &["701.13", "701.13a"]),
    (M::ActivationRefunded, &["701.2", "701.2a"]),
    (M::CastStaysInHand, &["701.5", "701.5a", "701.5b"]),
    (M::CounterIgnored, &["701.6", "701.6a"]),
    (M::CounteredToExile, &["701.6", "701.6a"]),
    (M::MillOneCard, &["701.17", "701.17a"]),
    (M::MillShortDoesNothing, &["701.17b"]),
    (M::MillShortStops, &["701.17d"]),
    (M::TapIgnored, &["701.26", "701.26a"]),
    (M::UntapIgnored, &["701.26", "701.26b"]),
    (M::PlayAlwaysSpell, &["701.18", "701.18b"]),
    (M::MonstrousNotDesignated, &["701.37a"]),
    (M::IndestructibleStopsSacrifice, &["701.8c"]),
    (M::AttachReverted, &["701.3", "701.3a"]),
];

/// Claim-scoped wrong engines for clauses that only trigger on a specific
/// setup (here a permanent whose controller differs from its owner).
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DestroyToControllersYard,
        &["701.8", "701.8a"],
        &["destroy-moves-to-the-owners-graveyard"],
    ),
    // Only the scenario whose countered spell is controlled by another seat
    // can see the wrong graveyard; the sibling counter scenario has the owner
    // and the controller as one seat and must stay unaffected.
    (
        M::CounterToControllersYard,
        &["701.6b"],
        &["a-countered-spell-goes-to-its-owners-graveyard"],
    ),
    (
        M::CounterToControllersYard,
        &["701.6", "701.6b"],
        &["a-countered-spell-goes-to-its-owners-graveyard"],
    ),
];

/// The zone a moved card ends in under the mutation: `now.zone` when the
/// mutation leaves the move alone. `milled` counts mill moves seen so far.
fn destination(m: Mutation, n: usize, old: &Slot, now: &Slot, ctx: &mut Moves) -> u8 {
    let (bf, stack, exile) = (zone::battlefield(n), zone::stack(n), zone::exile(n));
    let moved = now.zone != old.zone && old.zone != zone::NONE;
    let yard = is_yard(now.zone, n);
    let mill = moved && is_library(old.zone, n) && yard;
    let from_stack = moved && old.zone == stack && yard;
    let from_bf = moved && old.zone == bf && yard;
    if let Some(z) = played_or_milled(m, n, old, now, ctx) {
        return z;
    }
    match m {
        Mutation::DestroyKept | Mutation::CounterIgnored if from_bf || from_stack => old.zone,
        Mutation::DestroyToControllersYard
            if from_bf
                && now.zone == zone::graveyard(usize::from(now.owner()))
                && old.controller() != now.owner() =>
        {
            zone::graveyard(usize::from(old.controller()))
        }
        Mutation::ExileOnlyFromPlay
            if moved && now.zone == exile && old.zone != bf && old.zone != stack =>
        {
            old.zone
        }
        Mutation::ExileToYard if moved && old.zone == bf && now.zone == exile => {
            zone::graveyard(usize::from(now.owner()))
        }
        Mutation::CastStaysInHand if moved && now.zone == stack && is_hand(old.zone, n) => {
            old.zone
        }
        Mutation::CounteredToExile if from_stack => exile,
        Mutation::MillOneCard if mill => {
            ctx.milled += 1;
            if ctx.milled > 1 { old.zone } else { now.zone }
        }
        _ => now.zone,
    }
}

/// The destination under the play, counter, sacrifice and short-mill
/// mutations, or `None` for every other mutation.
fn played_or_milled(m: Mutation, n: usize, old: &Slot, now: &Slot, ctx: &mut Moves) -> Option<u8> {
    let (bf, stack) = (zone::battlefield(n), zone::stack(n));
    let moved = now.zone != old.zone && old.zone != zone::NONE;
    let yard = is_yard(now.zone, n);
    let mill = moved && is_library(old.zone, n) && yard;
    let from_stack = moved && old.zone == stack && yard;
    let from_bf = moved && old.zone == bf && yard;
    Some(match m {
        Mutation::PlayAlwaysSpell if moved && now.zone == bf && is_hand(old.zone, n) => {
            zone::graveyard(usize::from(now.owner()))
        }
        Mutation::CounterToControllersYard if from_stack => {
            zone::graveyard(usize::from(old.controller()))
        }
        Mutation::IndestructibleStopsSacrifice if from_bf => old.zone,
        Mutation::MillShortStops if mill && ctx.empties => {
            ctx.milled += 1;
            if ctx.milled == 1 { old.zone } else { now.zone }
        }
        Mutation::MillShortDoesNothing if mill && ctx.empties => old.zone,
        _ => return None,
    })
}

/// Facts a pass over the slots shares.
struct Moves {
    milled: u32,
    empties: bool,
}

impl<G: Layout> Game<G> {
    /// Breaks the store after an action under a `cr_701` mutation.
    pub(super) fn cr_701_after(&mut self, b: &Before) -> Result<(), Refusal> {
        let n = self.n();
        let empties = matches!(
            self.mutation,
            Mutation::MillShortDoesNothing | Mutation::MillShortStops
        ) && {
            let r = self.g.regions();
            (0..n).any(|s| {
                let lib = zone::library(s);
                b.slots.iter().any(|o| o.zone == lib) && !r.slots.iter().any(|x| x.zone == lib)
            })
        };
        let mut ctx = Moves {
            milled: 0,
            empties,
        };
        for (i, old) in b.slots.iter().enumerate() {
            let now = self.g.regions().slots.get(i).copied();
            let Some(now) = now else {
                continue;
            };
            let to = destination(self.mutation, n, old, &now, &mut ctx);
            if self.mutation == Mutation::PlayAlwaysSpell
                && now.zone == zone::battlefield(n)
                && is_hand(old.zone, n)
            {
                // The land play is a cast, so the turn's land play is not used.
                let seat = usize::from(now.owner());
                if let Some(x) = self.g.regions().seats.get_mut(seat) {
                    x.lands_played = x.lands_played.saturating_sub(1);
                }
            }
            if to != now.zone {
                self.move_slot_dirty(i, now.zone, to, Pos::Top)?;
            }
            let (was, is) = (old.status & status::TAPPED != 0, now.status & status::TAPPED != 0);
            let flip = match self.mutation {
                Mutation::TapIgnored => !was && is,
                Mutation::ActivationRefunded => b.decided && !was && is,
                Mutation::UntapIgnored => was && !is,
                _ => false,
            };
            if flip && now.zone == old.zone {
                self.write_slot(i, |s| s.status ^= status::TAPPED);
            }
            if self.mutation == Mutation::AttachReverted
                && now.zone == old.zone
                && now.attached != old.attached
            {
                self.write_slot(i, |s| s.attached = old.attached);
            }
        }
        if self.mutation == Mutation::MonstrousNotDesignated {
            self.clear_monstrous();
        }
        Ok(())
    }

    /// Drops the monstrous designation from every slot that carries it: the
    /// wrong engine that never records it (CR 701.37a).
    fn clear_monstrous(&mut self) {
        let marked: Vec<usize> = {
            let r = self.g.regions();
            (0..r.facts.len())
                .filter(|&i| gx_state::facts::get(r.facts[i], gx_state::facts::MONSTROUS) != 0)
                .collect()
        };
        for i in marked {
            {
                let r = self.g.regions();
                if let Some(w) = r.facts.get_mut(i) {
                    *w = gx_state::facts::put(*w, gx_state::facts::MONSTROUS, 0);
                }
            }
            self.touched(Some(i), None, gx_state::event::facet::DESIGNATION);
        }
    }
}

fn is_yard(z: u8, n: usize) -> bool {
    (0..n).any(|s| zone::graveyard(s) == z)
}

fn is_hand(z: u8, n: usize) -> bool {
    (0..n).any(|s| zone::hand(s) == z)
}

fn is_library(z: u8, n: usize) -> bool {
    (0..n).any(|s| zone::library(s) == z)
}
