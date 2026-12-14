//! [`Features`]: the program-wide facts a [`Program`] states once, read as one
//! value through [`Program::features`] instead of one default-false `has_*`
//! method each (#447). A fact a program omits is `false`, so it is read, never
//! guessed. The remaining `has_*` flags move here in later slices.

use super::{COUNT_HAND, Op, Program, static_cond, zone_bit};

/// What the whole program contains, so a reader skips the per-card work when
/// a fact is false. Every field is false by default ([`Features::NONE`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Features {
    /// Some card has a non-normal layout or a face-down cast (11 "Built
    /// decisions"; the flag [`Program::has_faces`] names).
    pub faces: bool,
    /// Some card has a triggered ability (08; [`Program::has_triggers`]).
    pub triggers: bool,
    /// Some card has two or more `{T}`-only mana abilities, so false counts only
    /// each source's first ability (05 "Mana potential"; [`Program::has_flex_mana`]).
    pub flex_mana: bool,
}

impl Features {
    /// No feature: the value of a program with no cards.
    pub const NONE: Self = Self {
        faces: false,
        triggers: false,
        flex_mana: false,
    };

    /// The features `prog` states through its old `has_*` flags: the body of
    /// [`Program::features`] when a program does not set it.
    pub fn of<P: Program + ?Sized>(prog: &P) -> Self {
        Self {
            faces: prog.has_faces(),
            triggers: prog.has_triggers(),
            flex_mana: prog.has_flex_mana(),
        }
    }
}

/// Whether a static part of op `op` and argument `arg`, under condition `cond`
/// ([`static_cond`], `NONE` for none), may read cards in a hand or on the stack
/// (CR 604.3, 611.3a): a counted size of a hand, or a condition that reads
/// either zone (a code with no arm of [`static_cond::zones`] reads every zone).
/// The program-wide fact [`Program::has_hand_stack_reads`] is the `or` of it over
/// every static, a superset of what `ce`'s build records as read.
pub const fn static_reads_hand_or_stack(op: Op, arg: u64, cond: u8) -> bool {
    const ZONES: u8 = zone_bit::HAND | zone_bit::STACK;
    (op.is_pt_count() && arg & COUNT_HAND != 0)
        || (cond != static_cond::NONE && static_cond::zones(cond) & ZONES != 0)
}
