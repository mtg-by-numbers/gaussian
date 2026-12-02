//! `gx-scenario::run::engine::mutant::cr_701`: keyword-action mutations
//! (CR 701.8, 701.13, 701.17, 701.26): the store broken after an action by
//! moving cards back or elsewhere, or flipping the tapped status, outside
//! `emit`.

use super::super::{Game, Layout, refused};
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
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::DestroyKept, &["701.8", "701.8a"]),
    (M::ExileOnlyFromPlay, &["701.13", "701.13a"]),
    (M::ExileToYard, &["701.13", "701.13a"]),
    (M::ActivationRefunded, &["701.2", "701.2a"]),
    (M::CastStaysInHand, &["701.5", "701.5a", "701.5b"]),
    (M::CounterIgnored, &["701.6", "701.6a"]),
    (M::CounteredToExile, &["701.6", "701.6a"]),
    (M::MillOneCard, &["701.17", "701.17a"]),
    (M::MillShortDoesNothing, &["701.17b"]),
    (M::TapIgnored, &["701.26", "701.26a"]),
    (M::UntapIgnored, &["701.26", "701.26b"]),
];

/// Claim-scoped wrong engines for clauses that only trigger on a specific
/// setup (here a permanent whose controller differs from its owner).
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::DestroyToControllersYard,
    &["701.8", "701.8a"],
    &["destroy-moves-to-the-owners-graveyard"],
)];

/// The zone a moved card ends in under the mutation: `now.zone` when the
/// mutation leaves the move alone. `milled` counts mill moves seen so far.
fn destination(m: Mutation, n: usize, old: &Slot, now: &Slot, ctx: &mut Moves) -> u8 {
    let (bf, stack, exile) = (zone::battlefield(n), zone::stack(n), zone::exile(n));
    let moved = now.zone != old.zone && old.zone != zone::NONE;
    let yard = is_yard(now.zone, n);
    let mill = moved && is_library(old.zone, n) && yard;
    let from_stack = moved && old.zone == stack && yard;
    let from_bf = moved && old.zone == bf && yard;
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
        Mutation::MillShortDoesNothing if mill && ctx.empties => old.zone,
        _ => now.zone,
    }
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
        let empties = self.mutation == Mutation::MillShortDoesNothing && {
            let r = self.g.regions();
            (0..n).any(|s| {
                let lib = zone::library(s);
                b.slots.iter().any(|o| o.zone == lib) && !r.slots.iter().any(|x| x.zone == lib)
            })
        };
        let mut ctx = Moves { milled: 0, empties };
        for (i, old) in b.slots.iter().enumerate() {
            let mut r = self.g.regions();
            let Some(now) = r.slots.get(i).copied() else {
                continue;
            };
            let to = destination(self.mutation, n, old, &now, &mut ctx);
            if to != now.zone {
                r.parts()
                    .move_slot(i as u16, now.zone, to, Pos::Top)
                    .map_err(|e| refused(format!("{e:?}")))?;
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
        }
        Ok(())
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
