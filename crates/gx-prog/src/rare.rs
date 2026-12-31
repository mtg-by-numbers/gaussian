//! The rare-parts word of a program (`Program::rare`).
//!
//! One bit for each part of a program that only a few cards bring: a rule that
//! costs the hot path a test when it is asked for on its own. The word is made
//! once with the program, and the hot path (`act::commit`, the priority loop)
//! tests it once; whatever needs the store's state as well is asked behind it.
//! A new rare rule takes a bit here and never a test of its own on the hot path
//! (`docs/hld/14-speed-alloc.md`, "The rare-parts word").

/// The program has a dungeon (CR 309; also what a Room is read from, CR 709.5).
pub const DUNGEON: u32 = 1 << 0;
/// The program has a dungeon only a venture by name begins (CR 701.49d).
pub const NAMED: u32 = 1 << 1;
/// Some face has a day and night keyword (CR 702.145).
pub const BOUND: u32 = 1 << 2;
/// Some trigger is a state trigger (CR 603.8), or the program cannot say.
pub const STATE: u32 = 1 << 3;
/// Some face has a chapter ability (CR 715.2).
pub const SAGA: u32 = 1 << 4;
/// The program names a Siege subtype (CR 310).
pub const SIEGE: u32 = 1 << 5;
/// Some card has madness or rebound (CR 702.35, 702.88): the mark both leave.
pub const MADNESS: u32 = 1 << 6;
/// Some card has suspend (CR 702.62).
pub const SUSPEND: u32 = 1 << 7;
/// Some card is a Room (CR 709.5): its door triggers and unlock action.
pub const ROOM: u32 = 1 << 8;
/// Some permanent says that players can't cast some spells or activate some abilities (CR 101.2, 601.3, 602.5), or
/// the program has player rules and cannot say which.
pub const CAST_BAN: u32 = 1 << 9;
/// Some card has a player choose a source of damage (CR 609.7a).
pub const SOURCE_PICK: u32 = 1 << 10;
/// Some permanent skips a step for players (CR 614.10), or the program has
/// player rules and cannot say which.
pub const SKIP_STEP: u32 = 1 << 11;
/// Some card has a triggered mana ability (CR 605.1b): one that hears a tap can hear that of a source
/// that is gone by then.
pub const MANA_TRIGGER: u32 = 1 << 12;
/// Some card itself says that players can't cast some spells or activate some abilities, or the program
/// cannot say which do. Without it a [`CAST_BAN`] stands only where an effect gave one (CR 611.2a, 113.10).
pub const PRINTED_BAN: u32 = 1 << 13;
/// Some card has miracle (CR 702.94), or a rule that has a player reveal the first card they draw in a turn
/// (CR 121.2): that card can ask, or be shown.
pub const MIRACLE: u32 = 1 << 14;
/// Some card asks who put counters on an object this turn (CR 122.6): each put is marked
/// ([`crate::spell::tally::COUNTERS_PUT`]).
pub const COUNTERS_PUT: u32 = 1 << 17;

/// Some card reads excess damage (CR 120.10), or the program cannot say.
pub const EXCESS: u32 = 1 << 16;

/// Some ability makes an effect for as long as its source remains tapped, controlled or phased in (CR
/// 611.2b): such a duration can end before the effect begins.
pub const SOURCE_WHILE: u32 = 1 << 15;
/// Some row asks whether this is the first time a permanent became tapped this turn
/// ([`crate::spell::first_tapped`]; CR 603.2), so each one that becomes tapped is marked.
pub const FIRST_TAP: u32 = 1 << 20;
/// Some row asks whether this is the first time counters were put on a permanent this turn
/// ([`crate::spell::first_time`]; CR 603.2, 122.6), so each one that gets counters is marked.
pub const FIRST_COUNTER: u32 = 1 << 22;
/// Some trigger hears an ability that is activated ([`crate::spell::On::Activated`]; CR 602.2).
pub const ACTIVATED: u32 = 1 << 24;

/// Some card asks whether a creature is paired (CR 702.95), or for the cards exiled with an object (CR
/// 607.2a): the pairs and the links that have ended are looked for.
pub const LINKED: u32 = 1 << 27;

/// Some permanent has a rule about players that also binds players who do not control it (CR 402.2,
/// 305.2): a seat's rules are then looked for on every permanent. Or some card or effect says that a player
/// can't play lands: the one flag a seat's first land of a turn is asked with.
pub const WIDE_RULE: u32 = 1 << 18;
/// Some spell or ability has two targets that must share a creature type (CR 205.3m, 608.2h), so what
/// either last had is kept when it leaves.
pub const LEFT_TYPES: u32 = 1 << 21;
/// Some permanent says that objects can't be the targets of some spells or abilities (CR 115.1), or the
/// program has player rules and cannot say which.
pub const TARGET_BAN: u32 = 1 << 19;

/// Some permanent lets a player play cards from exile ([`crate::player_rule::kind::PLAY_FROM_EXILE`];
/// CR 601.3, 305.1), or the program has player rules and cannot say which.
pub const PLAY_EXILE: u32 = 1 << 23;

/// Some permanent, or a permission that an effect gives ([`crate::side::price::COST`]), lets a player pay another cost
/// than the mana cost of spells ([`crate::player_rule::kind::COST_INSTEAD`]; CR 118.9), or the program has player rules and cannot say which.
pub const COST_INSTEAD: u32 = 1 << 31;

/// Some filter asks what blocks the source of its ability, or what that source blocks (CR 509.1g,
/// 509.1h): what blocked an attacker as it left is kept only then (CR 608.2h).
pub const FOUGHT: u32 = 1 << 28;

/// Some filter asks what crewed or saddled a permanent this turn (CR 702.122c, 702.171c): the
/// creatures tapped for such a cost are noted only then.
pub const CREWED: u32 = 1 << 30;
/// Some filter asks for an object's base power or toughness (CR 208.4b): the layer walk keeps it only
/// then, where it is not what the copied face prints.
pub const BASE_SIZE: u32 = 1 << 29;
/// Some filter asks whether an object was cast ([`crate::filter::atom::WAS_CAST`]; CR 601.2a), so
/// the cast of every card spell writes where it was cast from.
pub const WAS_CAST: u32 = 1 << 25;

/// Some delayed triggered ability reads its source (CR 603.7d): the source is remembered as it
/// leaves (CR 608.2h).
pub const DELAYED_SOURCE: u32 = 1 << 26;

/// The bits whose rule reads the rows of a batch.
pub const ROWS: u32 = DUNGEON | NAMED | SIEGE | MADNESS | SUSPEND | ROOM | MANA_TRIGGER;
