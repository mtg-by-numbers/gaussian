//! [`Features`]: the program-wide facts a [`Program`] states once, read as one
//! value through [`Program::features`] instead of one default-false `has_*`
//! method each (#447). A fact a program omits is `false`, so it is read, never
//! guessed. The remaining `has_*` flags move here in later slices.

use super::Program;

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
