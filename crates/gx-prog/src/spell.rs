//! `gx-prog::spell`: what casting and resolving read of a card's spell
//! ability: its mana cost, additional cost, target specification, timing
//! and effect routine (05 "Data"; 02 `AbilityRec` `cost`, `effect`,
//! `targets`, `timing`).
//!
//! This is the compiled program's view for `gx-core::control::cast` and
//! `::resolve`, handed out by `gx_view::derive::Program::spell`. Pip order is
//! the pip vector's (05-pip-vector.toml): W, U, B, R, G, C, S, generic.
//! Two-colour hybrid pips are not carried yet (left in the w4-cast handoff).

use crate::filter::Filter;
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
    /// What an object target must also be (CR 115.1, 109.2, 109.5), tested
    /// after the zone and type tests; [`Filter::ANY`] for none.
    pub filter: Filter,
}

impl Target {
    /// A spec with no filter beyond its zones and types.
    pub const fn plain(zones: u8, types: u16, players: bool) -> Self {
        Self {
            zones,
            types,
            players,
            filter: Filter::ANY,
        }
    }
}

impl Target {
    /// A `zones` bit no zone code uses (codes are 0 to 6): the object must
    /// be controlled by the spell's or ability's controller ("creature you
    /// control", CR 702.6a, 115.1). Kept in `zones` so the record's size
    /// and every literal of it stay as they are (02 "Target specs").
    pub const YOURS: u8 = 0x80;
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
    /// Modes to choose one from at 601.2b (CR 700.2a); 0 for a spell that
    /// is not modal.
    pub modes: u8,
    /// Its cost has `{X}`, announced at 601.2b (CR 107.3, 601.2f).
    pub x: bool,
    /// The amount divided among its targets at 601.2d (CR 601.2d); 0 for
    /// none.
    pub divide: u16,
}

impl Spell<'_> {
    /// A spell with no cost and no effect: what an ability with no routine
    /// resolves as.
    pub const EMPTY: Spell<'static> = Spell {
        cost: [0; 8],
        additional: [0; 8],
        targets: &[],
        timing: Timing::Instant,
        ops: &[],
        consts: &[],
        regs: 0,
        routine: 0,
        modes: 0,
        x: false,
        divide: 0,
    };
}

/// Whether an activated ability is a mana ability (CR 605.1a): it has no
/// target, it could add mana, it is not a loyalty ability, and neither its
/// cost nor its effect moves a card to or from a library. The compiler sets
/// [`Ability::mana`] from this; until it exists, tests set the bit.
pub const fn mana_bit(targets: bool, adds_mana: bool, loyalty: bool, library: bool) -> bool {
    !targets && adds_mana && !loyalty && !library
}

/// One activated ability of a card face as activating reads it (CR 602.1;
/// 02 `AbilityRec`).
#[derive(Clone, Copy, Debug)]
pub struct Ability<'a> {
    /// The mana part of its cost (CR 602.1a).
    pub cost: Pips,
    /// `{T}` is part of its cost (CR 107.5, 602.5a).
    pub tap: bool,
    /// The compile-time mana-ability bit (CR 605.1a, [`mana_bit`]): only
    /// abilities with it skip the stack (605.3b) and may be activated while
    /// paying a cost (605.3a, 601.2g).
    pub mana: bool,
    /// Its effect: targets, ops, constants, registers and routine id; the
    /// spell fields `cost`, `additional` and `timing` are unused.
    pub effect: Spell<'a>,
}
