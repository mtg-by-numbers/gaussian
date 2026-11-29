//! `gx-prog::spell`: what casting and resolving read of a card's spell
//! ability: its mana cost, additional cost, target specification, timing
//! and effect routine (05 "Data"; 02 `AbilityRec` `cost`, `effect`,
//! `targets`, `timing`).
//!
//! This is the compiled program's view for `gx-core::control::cast` and
//! `::resolve`, handed out by `gx_view::derive::Program::spell`. Pip order is
//! the pip vector's (05-pip-vector.toml): W, U, B, R, G, C, S, generic.
//! Two-colour hybrid pips are not carried yet (left in the w4-cast handoff).

use crate::op::d02_ir_program_filters::Op;

/// Pip counts in pip-vector order: W, U, B, R, G, C, `{S}`, generic.
pub type Pips = [u8; 8];

/// Index of the snow pip in [`Pips`].
pub const SNOW: usize = 6;
/// Index of the generic pip in [`Pips`].
pub const GENERIC: usize = 7;

/// A target specification (CR 115.1): what one target may be.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Target {
    /// Zone codes the target may be in, bit per `exec::zone_code`
    /// (battlefield is bit 2); 0 for a player-only target.
    pub zones: u8,
    /// Card types, any of which the object must have (02-signature bit
    /// order); 0 for any object.
    pub types: u16,
    /// Players may be chosen (CR 115.1, "any target").
    pub players: bool,
}

/// Timing of a spell (CR 304.5, 307.5): instant speed or sorcery speed.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Timing {
    /// Any time the caster has priority (CR 117.1a).
    #[default]
    Instant,
    /// Main phase, own turn, empty stack (CR 307.5).
    Sorcery,
}

/// One card face's spell ability as casting reads it.
#[derive(Clone, Copy, Debug)]
pub struct Spell<'a> {
    /// The mana cost (CR 118.1, 202.1).
    pub cost: Pips,
    /// A mandatory additional cost's mana part (CR 118.8, 601.2b).
    pub additional: Pips,
    /// Its targets, one spec for every target (CR 601.2c); at most 8.
    pub targets: &'a [Target],
    /// Its timing.
    pub timing: Timing,
    /// The effect routine's ops (02-routine `op_first`, `op_count`).
    pub ops: &'a [Op],
    /// The routine's constant pool.
    pub consts: &'a [u32],
    /// The routine's `regs` byte: low nibble scalar registers, high nibble
    /// set registers k (02 "Set registers").
    pub regs: u8,
    /// The routine id written into the stack object (`PushSpell` `b`).
    pub routine: u16,
}
