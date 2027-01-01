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

use crate::filter::host_ref::share;
use crate::sticker::Measure;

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
/// which `Op::GrantActivatedOf` reads where [`SET_NON_LINKED`] is clear.
#[must_use]
pub const fn set_arg(types: u16, link: u8) -> u64 {
    types as u64 | ((link as u64) << 32)
}

/// The link of [`set_arg`].
#[must_use]
pub const fn set_link(arg: u64) -> u8 {
    (arg >> 32) as u8
}

/// Bit 24 of a `GrantActivatedOf` word: grant only loyalty abilities (CR 606.2, 613.1f).
pub const SET_LOYALTY: u64 = 1 << 24;
/// Bit 25 of a `GrantActivatedOf` word: read abilities of the effect's own source permanent.
pub const SET_SOURCE: u64 = 1 << 25;
/// Bit 26 of a `GrantActivatedOf` word: read abilities of battlefield permanents matching the count word.
pub const SET_BATTLEFIELD: u64 = 1 << 26;
/// Bit 27 of a `GrantActivatedOf` word: with [`SET_BATTLEFIELD`], exclude the effect's own source.
pub const SET_OTHER: u64 = 1 << 27;
/// Bit 28 of a `GrantActivatedOf` word: read abilities of the top card of the controller's library (CR 401.5).
pub const SET_TOP_LIBRARY: u64 = 1 << 28;
/// Bit 29 of a `GrantActivatedOf` word: with [`SET_BATTLEFIELD`], only the permanents that share no name with the
/// effect's source (CR 201.2a).
pub const SET_OTHER_NAME: u64 = 1 << 29;
/// Bit 30 of a `GrantActivatedOf` word: with [`SET_BATTLEFIELD`], only the permanents with a +1/+1 counter (CR 122.1).
pub const SET_P1P1: u64 = 1 << 30;
/// Where the supertypes are that a permanent of a [`SET_BATTLEFIELD`] word must have (CR 205.4a), as bits of
/// [`EXT_SUPERTYPES`].
pub const SET_SUPERS_SHIFT: u32 = 48;
/// Any `GrantActivatedOf` mode bit that does not read cards exiled with the source.
pub const SET_NON_LINKED: u64 = COUNT_YARD | SET_SOURCE | SET_BATTLEFIELD | SET_TOP_LIBRARY;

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
/// (CR 122.1), or with [`COUNT_OPPONENTS`] its opponents' together, and the entry records
/// `OPPONENT_SEAT_COUNTERS`.
pub const COUNT_CMDR_CASTS: u64 = 1 << 16;

/// Bit 8 of a count `arg`, beside a seat counter kind under [`COUNT_CMDR_CASTS`]: the counters of
/// that kind the effect controller's opponents have, added up ("for each poison counter your
/// opponents have"; CR 122.1). A player who left the game is no opponent (CR 800.4a, 102.3).
pub const COUNT_OPPONENTS: u64 = 1 << 8;

/// Bits 9..13 of a count `arg` under [`COUNT_CMDR_CASTS`], without [`COUNT_TURN_TALLY`]: which
/// other amount this is ([`amount`]), 0 none. Bits 0..8 are then that amount's own number, and
/// [`COUNT_OPPONENTS`] makes it one of the effect controller's opponents.
pub const COUNT_AMOUNT_SHIFT: u32 = 9;

/// The amounts of [`COUNT_AMOUNT_SHIFT`]. A player who left the game is no player here (CR 800.4a).
pub mod amount {
    /// The controller's life total (CR 119.1).
    pub const LIFE: u8 = 1;
    /// Bits 0..8 less the greatest life total among the players (CR 107.1b, 119.1): "20 minus".
    pub const LESS_MOST_LIFE: u8 = 2;
    /// The most cards any one opponent has in hand (CR 402.1); only the number is read (402.3).
    pub const HAND_MOST: u8 = 3;
    /// The cards in all the opponents' hands (CR 402.1).
    pub const HANDS: u8 = 4;
    /// The players, or the opponents (CR 102.1, 102.3). With a number in bits 0..8, that number for
    /// each player who has lost the game instead (CR 104.3, 800.4a).
    pub const PLAYERS: u8 = 5;
    /// The players, or the opponents, with at least bits 0..8 cards in their graveyard (CR 404.1).
    pub const YARDS: u8 = 6;
    /// The size of the controller's party (CR 700.8).
    pub const PARTY: u8 = 7;
    /// The cards exiled with the source under link bits 0..8 (CR 607.2a).
    pub const LINKED: u8 = 8;
    /// The power of those cards together (CR 208.3a).
    pub const LINKED_POWER: u8 = 9;
    /// The toughness of those cards together.
    pub const LINKED_TOUGHNESS: u8 = 10;
    /// The power of the creature cards among them together.
    pub const LINKED_CREATURE_POWER: u8 = 11;
    /// The toughness of the creature cards among them together.
    pub const LINKED_CREATURE_TOUGHNESS: u8 = 12;
    /// The permanents attached to what the source is attached to (CR 301.5, 303.4) that have the
    /// subtype in `arg` bits 32..48, or the one in bits 48..64 (0 none).
    pub const ON_HOST: u8 = 13;
    /// The counters of kind bits 0..8 on the object the part changes (CR 122.1): one number for
    /// each object, as [`OF_IT`] is.
    pub const COUNTERS_ON_IT: u8 = 14;
    /// Another amount of the object the part changes: bits 0..8 say which ([`super::of_it`]).
    pub const OF_IT: u8 = 15;
}

/// The amounts of [`amount::OF_IT`]; 7 and up are free. [`FILTERED`](of_it::FILTERED) is no amount of
/// the object, but one number for them all.
pub mod of_it {
    /// Its creature types, ten at most (CR 205.3m, 702.73a).
    pub const CREATURE_TYPES: u8 = 0;
    /// The other creatures that share a creature type with it (CR 205.3m, 702.73a).
    pub const SHARING_TYPE: u8 = 1;
    /// Its mana value (CR 202.3).
    pub const MANA_VALUE: u8 = 2;
    /// How many colours it is (CR 105.2): colourless is 0.
    pub const COLOURS: u8 = 3;
    /// The permanents that pass the filter beside the static (`Program::static_cond_filter`, whose
    /// condition is then `NONE`), as "as long as you control a [filter]" counts them (CR 107.1a,
    /// 604.3, 611.3a). Program data; the word names no filter of its own. Bits 32..40 of the word say
    /// what each of them adds ([`EACH_ONE`]).
    pub const FILTERED: u8 = 4;
    /// The other creatures that have a property in common with it (CR 109.3, 201.2a): bits 32..40 of
    /// the word are the property ([`share`](crate::filter::host_ref::share)), bit 40 says "you control".
    /// [`SHARING_TYPE`] is the creature types of everybody's.
    pub const SHARING: u8 = 5;
    /// The unspent mana of the effect's controller (CR 106.4): one number for all the objects, as [`FILTERED`] is.
    pub const UNSPENT: u8 = 6;
    /// Bits 32..40 of a [`FILTERED`] word: each permanent adds 1.
    pub const EACH_ONE: u8 = 0;
    /// Each adds its mana value (CR 202.3).
    pub const EACH_MANA_VALUE: u8 = 1;
    /// Each adds the counters on it of the kind bits 40..48 name, or of every kind (CR 122.1).
    pub const EACH_COUNTERS: u8 = 2;
}

/// The word of the count by the filter beside the static ([`of_it::FILTERED`]) in which each
/// permanent adds `each`, `kind` the counters' id.
#[must_use]
pub const fn filtered_word(each: u8, kind: u8) -> u64 {
    amount_word(amount::OF_IT, of_it::FILTERED) | (each as u64) << 32 | (kind as u64) << 40
}

/// The word of the other creatures that share `property` with the object the part changes
/// ([`of_it::SHARING`]), `yours` those its controller controls.
#[must_use]
pub const fn sharing_word(property: u8, yours: bool) -> u64 {
    if property == share::CREATURE_TYPE && !yours {
        return amount_word(amount::OF_IT, of_it::SHARING_TYPE);
    }
    amount_word(amount::OF_IT, of_it::SHARING) | (property as u64) << 32 | (yours as u64) << 40
}

/// The property and "you control" of a [`sharing_word`].
#[must_use]
pub const fn sharing_of(arg: u64) -> (u8, bool) {
    if arg as u8 == of_it::SHARING_TYPE {
        return (share::CREATURE_TYPE, false);
    }
    ((arg >> 32) as u8, arg >> 40 & 1 != 0)
}

/// Whether the word `arg` names one number for each object the part changes, not one for them all.
#[must_use]
pub const fn amount_each(arg: u64) -> bool {
    amount_of(arg) >= amount::COUNTERS_ON_IT && !counts_filter(arg) && !counts_unspent(arg)
}

/// Whether the word `arg` is the controller's unspent mana ([`of_it::UNSPENT`]).
#[must_use]
pub const fn counts_unspent(arg: u64) -> bool {
    amount_of(arg) == amount::OF_IT && arg as u8 == of_it::UNSPENT
}

/// Whether the word `arg` counts by the filter beside the static ([`of_it::FILTERED`]).
#[must_use]
pub const fn counts_filter(arg: u64) -> bool {
    amount_of(arg) == amount::OF_IT && arg as u8 == of_it::FILTERED
}

/// The word of amount `what` ([`amount`]) with its number `n`.
#[must_use]
pub const fn amount_word(what: u8, n: u8) -> u64 {
    COUNT_CMDR_MV | COUNT_CMDR_CASTS | (what as u64) << COUNT_AMOUNT_SHIFT | n as u64
}

/// Which [`amount`] the word `arg` names, 0 for any other count.
#[must_use]
pub const fn amount_of(arg: u64) -> u8 {
    const FORM: u64 = COUNT_CMDR_MV | COUNT_CMDR_CASTS;
    if arg & (FORM | COUNT_TURN_TALLY) == FORM {
        (arg >> COUNT_AMOUNT_SHIFT) as u8 & 0xF
    } else {
        0
    }
}

/// Whether `what` is about the cards exiled with the source (CR 607.2a).
#[must_use]
pub const fn amount_linked(what: u8) -> bool {
    matches!(what, amount::LINKED..=amount::LINKED_CREATURE_TOUGHNESS)
}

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

/// The greatest power (CR 208.1) among the counted objects, as [`AGG_MAX_MV`] is their greatest mana
/// value; 0 for an empty set and when every power is below 0 (CR 107.1b, [`COUNT_DISTINCT_SHIFT`]).
pub const AGG_MAX_POWER: u64 = 7;

/// Sum of battlefield permanent counts over 2 subtype ids packed in `arg`
/// (`0..16`, `32..48`), so a permanent with both subtypes counts twice
/// (CR 107.1a, 205.3m, 604.3, [`COUNT_DISTINCT_SHIFT`]).
pub const COUNT_SUBTYPES_SUM: u64 = 13;

/// Battlefield permanents that are face down (`sig::STATUS` bit
/// [`crate::filter::status::FACE_DOWN`]; CR 708.2, 604.3,
/// [`COUNT_DISTINCT_SHIFT`]).
pub const COUNT_FACE_DOWN: u64 = 14;

/// Two counts added up (CR 107.1a): graveyard cards matching `(types_any, owner rel, extra)`, and the cards
/// with flashback (CR 702.34a) in exile that the same players own, whatever their types. Also carries
/// [`COUNT_YARD`], as [`COUNT_EXILE_PLUS_YARD`] does (CR 404.1, 406.1, 604.3, [`COUNT_DISTINCT_SHIFT`]).
pub const COUNT_YARD_PLUS_EXILE_FLASHBACK: u64 = 16;

/// The rest of the word is a count of its own, whose "you" is the player the source chose as it
/// entered (CR 607.2d), 0 when none was chosen or that player left (CR 800.4a,
/// [`COUNT_DISTINCT_SHIFT`]). The rest names no keyword, no other number of this field and no
/// relation: they are that player's objects.
pub const COUNT_CHOSEN_PLAYER: u64 = 15;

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

/// Whether the count `(arg, ext)` is one of the player the source chose ([`COUNT_CHOSEN_PLAYER`]).
/// An amount has no such code, and a counter count's `arg` is a kind.
#[must_use]
#[inline]
pub const fn of_chosen_player(arg: u64, ext: u16) -> bool {
    ext & EXT_DISTINCT_TYPES != 0
        && (arg >> COUNT_DISTINCT_SHIFT) & 0x3F == COUNT_CHOSEN_PLAYER
        && arg & COUNT_CMDR_MV == 0
}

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
/// 604.3; "for each charge counter on it"), or with `crate::filter::atom::ANY_COUNTER` there the
/// counters of every kind. `arg` bits 24..32 hold the multipliers
/// ([`scale_word`]), bits 32..48 what is counted of the source's stickers instead ([`stickers_arg`]), and
/// no other `arg` bit is read.
pub const EXT_COUNTERS: u16 = 1 << 15;

/// Bit 5 of a count `ext` under [`COUNT_YARD`]: the count is the number of
/// different card types among the counted graveyard cards (CR 205.2a, 604.3),
/// not the number of cards. Without [`COUNT_YARD`] it counts the different
/// values of the property in `arg` bits 26..32 ([`COUNT_DISTINCT_SHIFT`]) among
/// the counted battlefield permanents.
pub const EXT_DISTINCT_TYPES: u16 = 1 << 5;

/// Bit 6 of a count `ext`: `arg` bits 48..57 are a second form in place of
/// [`COUNT_TYPES_NOT_SHIFT`]'s mask: a [`form`] code in the low 4, its value in the other 5.
/// The other bits from 57 up are 0.
pub const EXT_FORM: u16 = 1 << 6;

/// The forms of a count word under [`EXT_FORM`].
pub mod form {
    /// The count is divided by the value's low 4 bits, rounded up when its fifth is set and down
    /// when not, before it is multiplied (CR 107.1a).
    pub const DIVIDED: u8 = 0;
    /// The codes no count uses, a bit each.
    pub const FREE: u16 = 0xFFFE;
}

/// `arg`, whose bits from 48 up are 0, divided by `by` (`2..=15`), rounded `up` or down.
#[must_use]
pub const fn divided_word(arg: u64, by: u8, up: bool) -> u64 {
    let value = (by & 0xF) | (up as u8) << 4;
    arg | (form::DIVIDED as u64 | (value as u64) << 4) << COUNT_TYPES_NOT_SHIFT
}

/// The number a count word under [`EXT_FORM`] stands for, `n` the count of the rest of it.
#[must_use]
pub const fn formed(arg: u64, n: i32) -> i32 {
    let bits = arg >> COUNT_TYPES_NOT_SHIFT;
    let (by, up) = ((bits >> 4 & 0xF) as i32, bits >> 8 & 1 != 0);
    if bits as u8 & 0xF != form::DIVIDED || by == 0 {
        return 0;
    }
    // CR 107.1a: down is toward the lesser number, up toward the greater, below 0 too.
    let down = n.div_euclid(by);
    if up && n.rem_euclid(by) != 0 {
        down + 1
    } else {
        down
    }
}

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

/// Bit 47 of the counters form's `arg`: it counts stickers, by the measure in bits 32..47 (CR 123.6d).
const STICKERS: u64 = 1 << 47;

/// The counters form's `arg` for a count of the source's stickers.
pub const fn stickers_arg(m: Measure) -> u64 {
    STICKERS | (m.code() as u64) << 32
}

/// What the counters form's `arg` counts of the source's stickers; `None` when it counts its counters.
pub const fn stickers_of(arg: u64) -> Option<Measure> {
    if arg & STICKERS == 0 {
        return None;
    }
    Measure::of(((arg & !STICKERS) >> 32) as u16)
}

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
