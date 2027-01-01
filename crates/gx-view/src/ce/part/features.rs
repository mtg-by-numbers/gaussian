//! [`Features`]: the program-wide facts a [`Program`](super::Program) states
//! once, read as one value through [`Program::features`](super::Program::features)
//! instead of one default-false `has_*` method each (#447). A fact a program
//! omits is `false`, so it is read, never guessed. The remaining `has_*` flags
//! move here in later slices.

use super::{COUNT_HAND, Op, static_cond, zone_bit};
use gx_prog::count::{amount, amount_of};

/// What the whole program contains, so a reader skips the per-card work when
/// a fact is false. Every field is false by default ([`Features::NONE`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Features {
    /// Some card has a non-normal layout or a face-down cast (11 "Built
    /// decisions").
    pub faces: bool,
    /// Some card has a triggered ability (08).
    pub triggers: bool,
    /// Some card has two or more `{T}`-only mana abilities, so false counts only
    /// each source's first ability (05 "Mana potential").
    pub flex_mana: bool,
}

impl Features {
    /// No feature: the value of a program with no cards.
    pub const NONE: Self = Self {
        faces: false,
        triggers: false,
        flex_mana: false,
    };
}

/// Whether a static part of op `op` and argument `arg`, under condition `cond`
/// ([`static_cond`], `NONE` for none), may read cards in a hand or on the stack
/// (CR 604.3, 611.3a): a counted size of a hand, or a condition that reads
/// either zone (a code with no arm of [`static_cond::zones`] reads every zone).
/// The program-wide fact [`Program::has_hand_stack_reads`](super::Program::has_hand_stack_reads) is the `or` of it over
/// every static, a superset of what `ce`'s build records as read.
pub const fn static_reads_hand_or_stack(op: Op, arg: u64, cond: u8) -> bool {
    const ZONES: u8 = zone_bit::HAND | zone_bit::STACK;
    let hand = arg & COUNT_HAND != 0 || matches!(amount_of(arg), amount::HAND_MOST | amount::HANDS);
    (op.is_pt_count() && hand)
        || (cond != static_cond::NONE && static_cond::zones(cond) & ZONES != 0)
}
