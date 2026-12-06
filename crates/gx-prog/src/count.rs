//! `gx-prog::count`: the bit table of a count word, the `arg` of a counted P/T
//! part (`Op::SetPtCount` and `Op::ModPtCount` in `gx-view`) and of a filter's
//! count operand, and its second word `ext`.
//!
//! One copy, read by `gx-view`'s walk and written by `gx-compile`'s lowering
//! (06-layers.md, "Algorithms", counted parts). `arg` holds bits 0..16 the card
//! types counted, 16..18 the relation, then the flags below, 32..48 a subtype id
//! and 48..64 the types counted objects must not have. `ext` is the second word,
//! which costs no bytes (it sits in the padding of `Part` and `Operand`):
//! bits 0..8 are [`EXT_SUPERTYPES`], 8..16 are free. A reader tests `ext` only
//! when it is not zero.
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// Bits 16..18 of a count `arg`: the counted objects are the effect
/// controller's (CR 109.5).
pub const REL_YOU: u64 = 1 << 16;

/// Bits 16..18: the counted objects are an opponent's.
pub const REL_OPPONENT: u64 = 2 << 16;

/// Bit 18 of a count `arg`: count
/// cards in the effect controller's hand instead of battlefield permanents.
pub const COUNT_HAND: u64 = 1 << 18;

/// Bit 19 of a count `arg`: count cards in graveyards instead of battlefield
/// permanents (CR 604.3, 613.4a). The relation bits 16..18 are then the
/// counted card's owner's relation to the effect's controller, and only the
/// graveyard segments are walked.
pub const COUNT_YARD: u64 = 1 << 19;

/// Bit 20 of a count `arg`: count battlefield permanents and also graveyard
/// cards passing the same card types and subtype (CR 604.3, 613.4a, 107.1a).
pub const COUNT_PLUS_YARD: u64 = 1 << 20;

/// Bit 21 of a count `arg` (`Op::ModPtCount`): the amount is the greatest
/// mana value among the effect controller's commanders in whatever zone they
/// are (CR 202.3, 613.4c, 903.3, 903.3e). The walk reads the seat's `cmd_card`
/// ids and each commander's card, never its zone or the battlefield's slots.
pub const COUNT_CMDR_MV: u64 = 1 << 21;

/// Bit 22 of a count `arg`: under [`COUNT_CMDR_MV`], add the commanders'
/// mana values instead of taking the greatest. No lowering makes this bit;
/// the mutation `CommanderMvSums` sets it, so a partner scenario can show
/// that a sum and a maximum differ (CR 903.3c).
pub const COUNT_CMDR_MV_SUM: u64 = 1 << 22;

/// Bit 23 of a count `arg`: the counted objects must be untapped (CR 110.5,
/// "each untapped permanent your opponents control"): the walk tests the
/// signature's tapped bit, so `gx_view::ce::head::special::STATUS_SCOPE` is set
/// and a tap alone re-walks a board with such a count.
pub const COUNT_UNTAPPED: u64 = 1 << 23;

/// Bit 24 of a count `arg`: the count excludes the effect's source ("each
/// other creature you control with flying"; CR 611.3a, 109.2).
pub const COUNT_OTHER_SOURCE: u64 = 1 << 24;

/// Bit 25 of a count `arg`: the count excludes the object the source is
/// attached to (CR 301.5f, 303.4m; the "other" of an Aura's counted pump).
pub const COUNT_OTHER_ATTACHED: u64 = 1 << 25;

/// Bit 16 of a count `arg`: under [`COUNT_HAND`], whose hand is counted. Unset
/// is the effect controller's; set, the hand of the controller of the object
/// the source is attached to (CR 301.5f, 303.4m). The low relation bits carry
/// no other meaning under [`COUNT_HAND`].
pub const COUNT_HAND_HOST: u64 = 1 << 16;

/// Bits 26..32 of a count `arg`: a keyword bit index + 1 the counted objects
/// must have, 0 none (CR 702, "each creature you control with flying").
pub const COUNT_KEYWORD_SHIFT: u32 = 26;

/// Bits 48..64 of a count `arg`: card types the counted object must have none
/// of, 0 none (CR 205.2, "each noncreature, nonland card").
pub const COUNT_TYPES_NOT_SHIFT: u32 = 48;

/// The bits of a count `arg` that send the walk to graveyards.
pub const COUNT_YARDS: u64 = COUNT_YARD | COUNT_PLUS_YARD;

/// Bits 0..8 of a count `ext`: the supertypes the counted object must have, in
/// the signature's supertype byte (`docs/hld/layouts/02-signature.toml`: basic,
/// legendary, ongoing, snow, world); an object counts when it has every bit
/// set here. 0 none.
pub const EXT_SUPERTYPES: u16 = 0x00FF;

/// The `ext` bits no count uses yet.
pub const FREE_EXT: u16 = 0xFF00;
