//! `gx-prog::count`: the bit table of a count word, the `arg` of a counted P/T
//! part (`Op::SetPtCount` and `Op::ModPtCount` in `gx-view`) and of a filter's
//! count operand, and its second word `ext`.
//!
//! One copy, read by `gx-view`'s walk and written by `gx-compile`'s lowering
//! (06-layers.md, "Algorithms", counted parts). `arg` holds bits 0..16 the card
//! types counted, 16..18 the relation, then the flags below, 32..48 a subtype id
//! and 48..64 the types counted objects must not have. `ext` is the second word,
//! which costs no bytes (it sits in the padding of `Part` and `Operand`):
//! bits 0..5 are [`EXT_SUPERTYPES`], bit 7 is [`EXT_FLAGS`] (set, bits 8..16 are
//! the colour, token, attachment and counters tests below; clear, bits 8..16 are the
//! `ModPtCount` multipliers of [`pack_scale`]), bit 5 is [`EXT_DISTINCT_TYPES`] (graveyard card types, or with a property in `arg` bits 26..32 the different values among permanents), bit 6 is free. A
//! reader tests `ext` only when it is not zero.
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// Bits 16..18 of a count `arg`: the counted objects are the effect
/// controller's (CR 109.5).
pub const REL_YOU: u64 = 1 << 16;

/// Bits 16..18: the counted objects are an opponent's.
pub const REL_OPPONENT: u64 = 2 << 16;

/// Bits 16..18: the counted objects belong to the controller of the permanent
/// the effect's source is attached to (CR 301.5f, 303.4m).
pub const REL_HOST: u64 = 3 << 16;

/// Bit 18 of a count `arg`: count
/// cards in the effect controller's hand instead of battlefield permanents.
pub const COUNT_HAND: u64 = 1 << 18;

/// Bit 19 of a count `arg`: count cards in graveyards instead of battlefield
/// permanents (CR 604.3, 613.4a). The relation bits 16..18 are then the
/// counted card's owner's relation to the effect's controller, and only the
/// graveyard segments are walked.
pub const COUNT_YARD: u64 = 1 << 19;

/// The word of the cards of `types` (0: any) exiled with a source under link `link` (CR 607.2a),
/// which `Op::GrantActivatedOf` reads where [`COUNT_YARD`] is clear.
#[must_use]
pub const fn set_arg(types: u16, link: u8) -> u64 {
    types as u64 | ((link as u64) << 32)
}

/// The link of [`set_arg`].
#[must_use]
pub const fn set_link(arg: u64) -> u8 {
    (arg >> 32) as u8
}

/// Bit 20 of a count `arg`: count battlefield permanents and also graveyard
/// cards passing the same card types and subtype (CR 604.3, 613.4a, 107.1a).
pub const COUNT_PLUS_YARD: u64 = 1 << 20;

/// Bit 21 of a count `arg` (`Op::ModPtCount`): the amount is the greatest
/// mana value among the effect controller's commanders in whatever zone they
/// are (CR 202.3, 613.4c, 903.3, 903.3e). The walk reads the seat's `cmd_card`
/// ids and each commander's card, never its zone or the battlefield's slots.
pub const COUNT_CMDR_MV: u64 = 1 << 21;

/// Bit 22 of a count `arg`: under [`COUNT_CMDR_MV`] (else it is
/// [`COUNT_HOST_CREATURE`]), add the commanders'
/// mana values instead of taking the greatest. No lowering makes this bit;
/// the mutation `CommanderMvSums` sets it, so a partner scenario can show
/// that a sum and a maximum differ (CR 903.3c).
pub const COUNT_CMDR_MV_SUM: u64 = 1 << 22;

/// Bit 16 of a count `arg`: under [`COUNT_CMDR_MV`], the amount is the number
/// of times the effect controller cast a commander of theirs from the command
/// zone this game (CR 903.8, 601.2i), not a mana value. The seat's casts are
/// read from the seat record, a cause the walk must rebuild for: the entry
/// records `TURN_HISTORY` (`gx_view::ce::head::dyn_code`). With a seat counter
/// kind (`gx_state::event::counter`, never 0) in bits 0..8 and without
/// [`COUNT_TURN_TALLY`], the amount is the controller's counters of that kind
/// (CR 122.1), and the entry records `OPPONENT_SEAT_COUNTERS`.
pub const COUNT_CMDR_CASTS: u64 = 1 << 16;

/// Bit 17 of a count `arg`, under [`COUNT_CMDR_MV`] and [`COUNT_CMDR_CASTS`]:
/// the amount is the effect controller's this-turn tally whose id is in bits
/// 0..8 (CR 500.4, 604.3, 613.4c: "+1/+1 for each card you've drawn this
/// turn"), read from the seat's `history` row. The walk rebuilds for it as for
/// the commander casts: the entry records `TURN_HISTORY`.
pub const COUNT_TURN_TALLY: u64 = 1 << 17;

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

/// Bit 22 of a count `arg`, when [`COUNT_CMDR_MV`] is clear: the counted
/// objects must be attached to a creature (CR 301.5, 303.4, 613.1d; "each Aura
/// you control attached to a creature"). The test reads the host's walked
/// card types, so a land made a creature counts and a creature that stopped
/// being one does not; an unattached object never passes.
pub const COUNT_HOST_CREATURE: u64 = 1 << 22;

/// Bit 16 of a count `arg`: under [`COUNT_HAND`], whose hand is counted. Unset
/// is the effect controller's; set, the hand of the controller of the object
/// the source is attached to (CR 301.5f, 303.4m).
pub const COUNT_HAND_HOST: u64 = 1 << 16;

/// Bit 17 of a count `arg`: under [`COUNT_HAND`], count cards in all living
/// players' hands combined (CR 402.1, 604.3, 800.4a).
pub const COUNT_HAND_ALL: u64 = 1 << 17;

/// Bits 26..32 of a count `arg`: a keyword bit index + 1 the counted objects
/// must have, 0 none (CR 702, "each creature you control with flying").
pub const COUNT_KEYWORD_SHIFT: u32 = 26;

/// Bits 26..32 of a count `arg` under [`EXT_DISTINCT_TYPES`] without
/// [`COUNT_YARD`]: the property whose different values among the counted
/// battlefield permanents are counted, not the permanents (the keyword test
/// shares these bits and is not read then). 0 none; [`DISTINCT_LAND_TYPES`] or
/// [`DISTINCT_COLOURS`].
pub const COUNT_DISTINCT_SHIFT: u32 = COUNT_KEYWORD_SHIFT;

/// The basic land types (CR 305.6) among the counted permanents, one land
/// counting each it has ([`COUNT_DISTINCT_SHIFT`]).
pub const DISTINCT_LAND_TYPES: u64 = 1;

/// The colours, 0 to 5 (CR 105.2), among the counted permanents; colourless is
/// none ([`COUNT_DISTINCT_SHIFT`]).
pub const DISTINCT_COLOURS: u64 = 2;

/// The different names (CR 201.2) among the counted permanents; a nameless
/// object (name id 0) adds none ([`COUNT_DISTINCT_SHIFT`]).
pub const DISTINCT_NAMES: u64 = 3;

/// The greatest mana value (CR 202.3) among the counted objects (battlefield,
/// graveyards, or both via [`COUNT_YARD`]/[`COUNT_PLUS_YARD`]); 0 for an empty
/// set ([`COUNT_DISTINCT_SHIFT`]).
pub const AGG_MAX_MV: u64 = 4;

/// Cards in exile matching `(types_any, owner rel, subtype, extra)`
/// (CR 406.1, 604.3, [`COUNT_DISTINCT_SHIFT`]).
pub const COUNT_EXILE: u64 = 5;

/// Cards in exile plus graveyards matching `(types_any, owner rel, subtype, extra)`;
/// also carries [`COUNT_YARD`] so graveyard changes invalidate the walk
/// (CR 404.1, 406.1, 604.3, [`COUNT_DISTINCT_SHIFT`]).
pub const COUNT_EXILE_PLUS_YARD: u64 = 6;

/// Battlefield permanents that have **all** card types in `types_any` rather
/// than any of them (CR 205.2a, 604.3, [`COUNT_DISTINCT_SHIFT`]).
pub const COUNT_ALL_TYPES: u64 = 7;

/// Battlefield permanents that have **none** of the supertypes in
/// `ext & EXT_SUPERTYPES` (CR 205.4, 604.3: "nonbasic lands",
/// [`COUNT_DISTINCT_SHIFT`]).
pub const COUNT_NOT_SUPERTYPES: u64 = 8;

/// Battlefield permanents that do **not** have subtype `arg >> 32` (CR 205.3m,
/// 604.3: "non-Wall creatures", [`COUNT_DISTINCT_SHIFT`]).
pub const COUNT_NOT_SUBTYPE: u64 = 9;

/// Battlefield permanents whose name id equals `(arg >> 32) as u16` (CR 201.2,
/// 604.3: "creatures named X", [`COUNT_DISTINCT_SHIFT`]).
pub const COUNT_NAMED: u64 = 10;

/// Battlefield permanents that have the colour the effect's source chose as it
/// entered; 0 when no colour was chosen (CR 105.3, 607.2d, 604.3,
/// [`COUNT_DISTINCT_SHIFT`]).
pub const COUNT_CHOSEN_COLOUR: u64 = 11;

/// Battlefield permanents having **any** of up to 3 subtype ids packed in `arg`
/// (`0..16`, `32..48`, `48..64`; `types_any` and `not_types` are unused,
/// CR 205.3m, 604.3, [`COUNT_DISTINCT_SHIFT`]).
pub const COUNT_SUBTYPES_ANY: u64 = 12;

/// Sum of battlefield permanent counts over 2 subtype ids packed in `arg`
/// (`0..16`, `32..48`), so a permanent with both subtypes counts twice
/// (CR 107.1a, 205.3m, 604.3, [`COUNT_DISTINCT_SHIFT`]).
pub const COUNT_SUBTYPES_SUM: u64 = 13;

/// Battlefield permanents that are face down (`sig::STATUS` bit
/// [`crate::filter::status::FACE_DOWN`]; CR 708.2, 604.3,
/// [`COUNT_DISTINCT_SHIFT`]).
pub const COUNT_FACE_DOWN: u64 = 14;

/// Bit 5 of the 6-bit [`COUNT_DISTINCT_SHIFT`] field (values `0x20..=0x3F`):
/// the low 5 bits hold a WUBRG colour mask (1..=31) and the count is the total
/// number of mana symbols of those colours in the mana costs of the counted
/// objects (CR 700.5; battlefield or graveyards via [`COUNT_YARD`]).
pub const AGG_MANA_SYMBOLS_BIT: u64 = 0x20;

/// Bits 48..64 of a count `arg`: card types the counted object must have none
/// of, 0 none (CR 205.2, "each noncreature, nonland card").
pub const COUNT_TYPES_NOT_SHIFT: u32 = 48;

/// The bits of a count `arg` that send the walk to graveyards.
pub const COUNT_YARDS: u64 = COUNT_YARD | COUNT_PLUS_YARD;

/// Bits 0..5 of a count `ext`: the supertypes the counted object must have, in
/// the signature's supertype byte (`docs/hld/layouts/02-signature.toml`: basic,
/// legendary, ongoing, snow, world); an object counts when it has every bit
/// set here. 0 none.
pub const EXT_SUPERTYPES: u16 = 0x001F;

/// Bit 7 of a count `ext`: bits 8..16 hold the tests below, not the signed
/// multipliers of [`pack_scale`] (a count with a non-default multiplier and one
/// of these tests is not one `ext` can carry).
pub const EXT_FLAGS: u16 = 1 << 7;

/// Bits 8..13 of a count `ext` under [`EXT_FLAGS`]: the colours (CR 105.1) the
/// counted object must have any of, in the signature's colour byte (W, U, B,
/// R, G). 0 none.
pub const EXT_COLOURS: u16 = 0x1F00;

/// Shift of [`EXT_COLOURS`].
pub const EXT_COLOURS_SHIFT: u32 = 8;

/// Bit 13 of a count `ext` under [`EXT_FLAGS`]: the counted objects are
/// attached to the effect's source ("each Aura attached to it"; CR 301.5,
/// 303.4, 301.5f).
pub const EXT_ATTACHED_SOURCE: u16 = 1 << 13;

/// Bit 14 of a count `ext` under [`EXT_FLAGS`]: the counted objects are tokens
/// (CR 111.1).
pub const EXT_TOKEN: u16 = 1 << 14;

/// Bit 15 of a count `ext` under [`EXT_FLAGS`]: the count is the number of
/// counters of the kind in `arg` bits 0..8 on the effect's source (CR 122.1,
/// 604.3; "for each charge counter on it"). `arg` bits 24..32 hold the multipliers
/// ([`scale_word`]), and no other `arg` bit is read.
pub const EXT_COUNTERS: u16 = 1 << 15;

/// Bit 5 of a count `ext` under [`COUNT_YARD`]: the count is the number of
/// different card types among the counted graveyard cards (CR 205.2a, 604.3),
/// not the number of cards. Without [`COUNT_YARD`] it counts the different
/// values of the property in `arg` bits 26..32 ([`COUNT_DISTINCT_SHIFT`]) among
/// the counted battlefield permanents.
pub const EXT_DISTINCT_TYPES: u16 = 1 << 5;

/// The `ext` bits no count uses: bit 6.
pub const FREE_EXT: u16 = 0x0040;

/// The `ext` bits that hold [`pack_scale`]'s multipliers when [`EXT_FLAGS`] is
/// clear.
pub const SCALE_EXT: u16 = 0xFF00;

/// Smallest signed multiplier packed into `ext`'s high byte.
pub const SCALE_MIN: i32 = -8;
/// Largest signed multiplier packed into `ext`'s high byte.
pub const SCALE_MAX: i32 = 7;

/// Packs signed `(p, t)` multipliers (`-8..=7`, not both 0) into `ext`'s high
/// byte; `(+1, +1)` returns `0` so plain `+1/+1` counts keep `ext & SCALE_EXT == 0`.
pub const fn pack_scale(p: i8, t: i8) -> u16 {
    if p == 1 && t == 1 {
        0
    } else {
        (((p as u8 & 0x0F) as u16) << 8) | (((t as u8 & 0x0F) as u16) << 12)
    }
}

/// Where the counters form ([`EXT_COUNTERS`]) keeps [`pack_scale`]'s byte: `arg` shifted by this.
pub const COUNTERS_SCALE_SHIFT: u32 = 16;

/// The word [`unpack_scale`] reads for a count `(arg, ext)`: `ext`, but the counters form keeps its
/// multipliers in `arg`, since its `ext` has the flags there.
pub const fn scale_word(arg: u64, ext: u16) -> u16 {
    const FORM: u16 = EXT_FLAGS | EXT_COUNTERS;
    if ext & FORM == FORM {
        (arg >> COUNTERS_SCALE_SHIFT) as u16 & SCALE_EXT
    } else {
        ext
    }
}

/// Unpacks signed `(p, t)` multipliers from `ext`'s high byte when non-zero,
/// else returns `(default_p, default_t)`.
pub const fn unpack_scale(ext: u16, default_p: i16, default_t: i16) -> (i16, i16) {
    const fn sext(n: u16) -> i16 {
        let v = (n & 0x0F) as i16;
        if v & 8 != 0 { v - 16 } else { v }
    }
    if ext & SCALE_EXT == 0 || ext & EXT_FLAGS != 0 {
        return (default_p, default_t);
    }
    (sext(ext >> 8), sext(ext >> 12))
}
