//! `gx-bench::prog`: the benches' one program, built from public API only.
//!
//! Every card is a 3/3 creature whose spell is `{R}{1}` plus an additional
//! `{1}`, targets one player and makes that player lose 1 life, as `Book` in
//! gx-core's `tests/cast_resolve.rs` (05 "Flow"). Trigger and replacement
//! stub cards (`trig_index::stub`, `repl_index::stub`) keep their stub rows.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_view::ce::part::{Face, Part, Program, Static};

/// "Creature" in the signature's type bits (02-signature).
pub const CREATURE: u16 = 1 << 3;

/// The routine id of the one spell.
pub const ROUTINE: u16 = 7;

const PLAYER: [Target; 1] = [Target {
    zones: 0,
    types: 0,
    players: true,
    filter: gx_prog::filter::Filter::ANY,
    gift_only: false,
    kicked_only: false,
    unkicked_only: false,
}];

/// The benches' program.
pub struct Book {
    ops: [Op; 8],
    n: usize,
}

impl Book {
    /// Assembles the spell's routine.
    pub fn new() -> Result<Self, crate::suite::Error> {
        let mut ops = [Op::ZERO; 8];
        let n = assemble("LOSE_LIFE r0, #1\nRET", &mut ops)
            .map_err(crate::suite::Error::of("assemble"))?
            + 1;
        Ok(Self { ops, n })
    }

    fn row(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 1],
            additional: [0, 0, 0, 0, 0, 0, 0, 1],
            targets: &PLAYER,
            timing: Timing::Instant,
            ops: self.ops.get(..self.n).unwrap_or(&[]),
            consts: &[],
            regs: 1,
            routine: ROUTINE,
            modes: 0,
            x: 0,
            divide: 0,
            gift: false,
        }
    }
}

impl Program for Book {
    /// No part of the program is rare (`gx_prog::rare`): no dungeon, Saga, state trigger and the like.
    fn rare(&self) -> u32 {
        0
    }
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: CREATURE,
            power: 3,
            toughness: 3,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    /// No static, so none reads a hand or the stack.
    fn has_hand_stack_reads(&self) -> bool {
        false
    }
    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> {
        Some(self.row())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.row())
    }
}
