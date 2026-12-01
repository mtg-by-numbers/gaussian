//! `gx-scenario::run::engine::mutant::cr2_choose`: the wrong engines of the
//! wave-2 `choose` lane. Each reads a card's routine wrongly in
//! `program::cr2_choose` (a fixture, never a game); only this group's
//! mutations are active while one of them is.

use super::super::{Game, Layout};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};

group! {
    Cr2Choose;
    /// `CHOOSE_OBJ` asks the first seat alone: the other seats never choose
    /// (CR 101.4: every player chooses, the active player first).
    ApnapOneSeat,
    /// An optional step runs without asking its controller (CR 121.3, 608.2d).
    OptionalForced,
    /// A vote leaves out the player who started it: every other seat votes
    /// (CR 701.38a: each player votes, starting with a specified player).
    VoteSkipsStarter,
    /// A choice between two options is ignored: the first is always
    /// performed (CR 701.55a: the chosen option is performed).
    ChoiceIgnored,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::ApnapOneSeat, &["101.4a"]),
    (M::OptionalForced, &["121.3", "121.3a"]),
    (M::VoteSkipsStarter, &["701.38", "701.38a"]),
    (M::ChoiceIgnored, &["701.55", "701.55a"]),
];

impl super::hooks::Hooks for M {
    /// [`M::OptionalForced`]: `op DRAW ... may` draws without asking its
    /// seat (the card-table routines are rewritten in `program::cr2_choose`).
    fn op<G: Layout>(self, g: &mut Game<G>, code: Opcode, regs: &[u32; 8]) -> Option<u32> {
        if self != M::OptionalForced || code != Opcode::Draw {
            return None;
        }
        let op = Instr::new(code, Arg::Reg(0), Arg::Reg(1), Arg::None)
            .encode()
            .ok()?;
        g.exec(regs[0] as u8, *regs, &[op, Op::ZERO]).ok()?.ok()?;
        Some(1)
    }
}
