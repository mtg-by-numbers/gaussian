//! `gx-scenario::run::engine::mutant::cr_609_impossible`: deliberately wrong
//! engines for CR 609.3 ("do as much as possible"). Only this group's hooks
//! run while one of its mutations is active.

use crate::run::engine::{Game, Layout};
use gx_prog::op::Opcode;
use gx_state::zone;

group! {
    Cr609Impossible;
    /// A discard larger than the hand discards nothing, CR 609.3.
    ImpossibleDiscardDoesNothing,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[(M::ImpossibleDiscardDoesNothing, &["609.3"])];

impl super::hooks::Hooks for M {
    fn regs<G: Layout>(self, g: &mut Game<G>, code: Opcode, mut regs: [u32; 8]) -> [u32; 8] {
        if self == M::ImpossibleDiscardDoesNothing && code == Opcode::Discard {
            let seat = regs[0] as usize;
            if seat < g.seats as usize {
                let r = g.g.regions();
                let hand = zone::segment(r.order, r.zones, r.index, zone::hand(seat)).len();
                if (regs[1] as usize) > hand {
                    regs[1] = 0;
                }
            }
        }
        regs
    }
}
