//! `gx-core::control::activate` constants: the `Activate` frame's flag bits and stage numbers (moved verbatim from `activate.rs`, which re-exports them, to keep it under its cap).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

/// `Activate` frame flag bits (05-cast-frame.toml `flags`).
pub mod flag {
    /// A mana ability: no stack (CR 605.3b); no undo mark unless
    /// [`MARKED`].
    pub const NO_STACK: u8 = 1;
    /// A mana ability with a cost part past mana and `{T}` (life, a
    /// sacrifice, a discard): it pays under an undo mark, so a part that
    /// fails after `{T}` or another part is paid rolls the whole activation
    /// back (CR 734.1, 602.2b); so does one begun with priority whose mana
    /// cost gets a window. Any other mana ability
    /// with no such part writes nothing before its last check, so it needs
    /// none.
    pub const MARKED: u8 = 2;
    /// Reserved for the pay family: the frame pays a cost an instruction
    /// makes, with no ability of its own (`activate/cost_only.rs`; CR
    /// 118.1, 608.2c).
    pub const COST_ONLY: u8 = 4;
    /// A mana ability whose source carried the Snow supertype in layered
    /// `chars` before costs were paid (CR 107.4h, 205.4g, 113.7a).
    pub const SOURCE_SNOW: u8 = 8;
    /// A mana ability that is one step of a plan (`control::real`): what it asks is answered from the
    /// plan, which mana pays for it too (CR 118.3a), also under automatic payment.
    pub const PLANNED: u8 = 16;
    /// A cost-only frame whose one object pick may be declined, `DONE` rolling
    /// the payment back (CR 608.2d, 701.4a: "you may behold").
    pub const DECLINE: u8 = 32;

    /// Whether an `Activate` frame with flags `fl` pays under an undo
    /// mark: every stack ability's, and a [`MARKED`] mana ability's.
    pub const fn marked(fl: u8) -> bool {
        fl & NO_STACK == 0 || fl & MARKED != 0
    }
}

/// Stage numbers in the frame header's pc.
pub mod stage {
    /// 602.2a.
    pub const PROPOSE: u16 = 0;
    /// 602.2b, 601.2c: the targets, one `Choose` decision each.
    pub const TARGETS: u16 = 2;
    /// 602.2b, 601.2f.
    pub const TOTAL: u16 = 5;
    /// 602.2b, 601.2g: the mana window, for a non-mana ability whose total
    /// the pool does not pay ([`super::pay`], shared with the `Cast` frame).
    /// A new number, so no earlier frame changes meaning.
    pub const MANA: u16 = 9;
    /// 602.2b, 601.2h: cost parts past mana and `{T}`, a `Choose` decision
    /// per chosen object ([`super::costs`]); it runs after [`PAY`] (the
    /// number predates it).
    pub const COSTS: u16 = 6;
    /// 602.2b, 601.2h.
    pub const PAY: u16 = 7;
    /// 602.2b, 601.2b: how each hybrid or Phyrexian symbol of the cost is
    /// paid, a `Choose` decision each ([`super::flex`]), before the targets.
    /// A new number, so no earlier frame changes meaning.
    pub const ANNOUNCE: u16 = 10;
    /// 602.2b, 601.2b, 700.2a: the mode of a modal ability, chosen before
    /// its costs are announced and its targets chosen ([`super::modes`]).
    /// A new number, so no earlier frame changes meaning.
    pub const MODE: u16 = 11;
    /// 602.2b, 601.2i (605.3b: a mana ability's effect).
    pub const COMMIT: u16 = 8;
    /// 106.12a, 605.4a: the "tapped for mana" rows that heard a mana ability's
    /// tap, run in order after its effect; a row that chooses a mana type
    /// stops here for the option and runs on from it. A new number, so no
    /// earlier frame changes meaning.
    pub const FOR_MANA: u16 = 12;
    /// 602.2b, 601.2d: the shares of a divided ability's amount, one `Choose`
    /// decision per chosen target ([`super::divide`]), after its targets. A
    /// new number, so no earlier frame changes meaning.
    pub const DIVIDE: u16 = 13;
}
