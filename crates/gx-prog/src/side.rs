//! `gx-prog::side`: the side tables of a program: what a few cards need beside the
//! packed records every card has.
//!
//! A table holds one kind of row, found by a packed [`key`]. A program says which
//! tables have a row in one word (`gx_view::ce::part::Program::side_flags`, a
//! [`flag`] for each table), so a program with no such card pays one test. There is
//! one `Program` method for each kind of row, not one for each table: every table
//! of filters is read by `side_filter`. The real program builds them all in
//! `gx-bench::real::side`.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::casting::Casting;
use crate::filter::Filter;
use crate::spell::{Cond, CountRead, Leg};

/// Filters: the scope of part `b` of static routine `a` (CR 611.3a).
pub const PART: u8 = 0;
/// Filters: row `c` of the replacement definitions routine `a` makes (CR 611.2, 614.1, 615.1).
pub const SHIELD_ROW: u8 = 1;
/// Filters: the other object of the event of trigger routine `a` (CR 603.2).
pub const TRIGGER_OTHER: u8 = 2;
/// How many tables of filters there are: their numbers are below it.
pub const FILTERS: u8 = 3;
/// [`CastExtra`] of record `c` of card row `a` (CR 601.2f).
pub const CAST_EXTRA: u8 = 3;
/// [`PickRules`] of routine `a` (CR 601.2c).
pub const PICK_RULES: u8 = 4;
/// [`Permit`]s, by index: at most [`PERMIT_ROWS`], since a mark in play keeps the index
/// (CR 601.3). A permission a card prints and one a routine makes are found apart, as a
/// spell's routine id is its card row.
pub const PERMIT: u8 = 5;
/// What a given static has that is no layer part, in `Program::granted_static`: player rules (CR
/// 113.10, 402.2) or a way to cast its card (702.34a). The bit says that some has, so that a game where none has reads the printed ones alone.
pub const GIVEN_RULES: u8 = 6;
/// No table: some row asks whether a permanent was a target this turn (`spell::first_targeted`), so each
/// one that becomes a target is marked (CR 603.2).
pub const TARGET_WATCH: u8 = 7;
/// No table: some card, or token a card makes, has "enchant player" (CR 702.5d), and nothing else stays attached to
/// a player (CR 704.5m). Without it no Aura is looked for on a player with protection (CR 702.16c).
pub const PLAYER_AURA: u8 = 10;
/// No table: some filter asks whether a creature attacked in a player's last turn
/// ([`crate::filter::atom::ATTACKED_LAST_TURN`]), so each turn that ends marks its attackers (CR 508.1).
pub const LAST_ATTACKS: u8 = 11;
/// No table: some card may be cast from exile by its own permission (`casting::Casting::exile_own`; CR 601.3).
/// Without it nobody looks through the exile zone for one.
pub const EXILE_OWN: u8 = 12;
/// No table: the filter of some static's scope names a zone ([`Filter::reads_zone`]), printed, given or made by
/// an effect, so its members may lie off the battlefield (CR 611.3a). Without it a walk that widens looks for none.
pub const ZONE_SCOPE: u8 = 13;
/// No table: some routine asks whether an object is equipped, enchanted or modified (CR 700.9), so a permanent an
/// ability waits for keeps the answers as it leaves (CR 608.2h); or some replacement asks for the counters of a
/// source of damage, so that one that leaves keeps them for its own trigger that deals damage.
pub const WORN_KEPT: u8 = 14;
/// No table: some trigger hears an act that the engine writes for such a program alone: one of one object on another
/// (`act_kind::CREWS` and on), or a player's search of their library.
pub const ACTS_ON: u8 = 15;
/// No table: some filter asks whether a permanent has ever dealt damage
/// ([`crate::filter::atom::HAS_DEALT`]), so the first damage of each is kept on it (CR 120.2a).
pub const HAS_DEALT: u8 = 16;
/// The keywords a card row `a` names that no signature bit holds, a bit for each
/// ([`crate::filter::atom::family::word`]).
pub const WORDS: u8 = 17;
/// No table: some filter asks whether something happened to an object this turn
/// ([`crate::filter::atom::DONE_THIS_TURN`]), so each declared blocker is marked (CR 509.1g).
pub const DONE_THIS_TURN: u8 = 18;
/// No table: some filter asks which players its source has attacked this turn
/// ([`crate::filter::atom::seat_quality::ATTACKED_BY_SOURCE`]), so each declared attacker keeps them (CR 508.6).
pub const ATTACKED_PLAYERS: u8 = 19;
/// No table: some filter asks which creature blocked which, or what one did this combat
/// ([`crate::filter::atom::COMBAT_HISTORY`]), so each declared attacker, blocker and pair is marked (CR 508.1, 509.1g).
pub const COMBAT_HISTORY: u8 = 20;
/// No table: some cost modifier gives a spell a way to pay ([`crate::costmod::grant`]: convoke, improvise or delve;
/// CR 702.51a, 702.66a). Without it no payment looks through the battlefield for one.
pub const PAY_GRANT: u8 = 21;

/// The most rows table [`PERMIT`] holds: what 12 bits name.
pub const PERMIT_ROWS: usize = 1 << 12;

/// The bit of table `table` in the word of tables that have a row.
#[must_use]
pub const fn flag(table: u8) -> u32 {
    1 << table
}

/// The key of a row, from the three numbers that name it in its table.
#[inline]
#[must_use]
pub const fn key(a: u16, b: u8, c: u8) -> u32 {
    (a as u32) << 16 | (b as u32) << 8 | c as u32
}

/// The most cost parts a [`CastExtra`] holds.
pub const CAST_PARTS: usize = 3;

/// What a cost record of a spell says beyond its packed
/// [`Casting`](crate::casting::Casting) (CR 601.2b, 601.2f).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CastExtra {
    /// Its number, when the spell's routine counts it: how often a reduction counts, and any other
    /// record counts only while it is not 0.
    pub number: Option<CountRead>,
    /// Its parts beside the record's own, in printed order.
    pub parts: [Option<Leg>; CAST_PARTS],
}

/// Rules over the picks of a target or a choice made together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PickRules {
    /// Who chooses the targets ([`chooser`]; CR 601.2c, 603.3d). Whoever it is, each target is
    /// judged for the controller of the spell or ability.
    pub chooser: u8,
    /// The targets that player chooses, bit `i` for target `i`; the controller chooses the rest.
    pub places: u8,
}

/// Who chooses the targets of a routine ([`PickRules::chooser`]).
pub mod chooser {
    /// The controller of the spell or ability (CR 601.2c).
    pub const CONTROLLER: u8 = 0;
    /// The player the triggering event names: "target creature of their choice" (CR 603.2, 603.3d).
    pub const EVENT_PLAYER: u8 = 1;
    /// An opponent, whom the controller names first when there are several ("target creature of an
    /// opponent's choice").
    pub const AN_OPPONENT: u8 = 2;
    /// Nobody: each legal target is as likely ("target creature chosen at random").
    pub const AT_RANDOM: u8 = 3;
}

/// One permission to play a card (CR 601.3, 611.2a), all but who has it and which card it is: the
/// mark in play names those and this row (`gx-core`'s `origin::permit`). A new term of a permission
/// is a field here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Permit {
    /// How long it lasts ([`until`]).
    pub until: u8,
    /// It lets the card be cast, never played as a land (CR 601.2, 305.1).
    pub cast_only: bool,
    /// What the cast costs ([`price`]).
    pub price: u8,
    /// The cost that is paid rather than the mana cost, of a permission of [`price::COST`]
    /// ([`Casting::given`](crate::casting::Casting::given)).
    pub cost: Casting,
    /// The spells it covers; `None` for any.
    pub spells: Option<Filter>,
    /// It holds only while this does, with its player as "you"; [`Cond::NONE`] for always.
    pub cond: Cond,
    /// A spell cast by it is exiled instead of being put into a graveyard (CR 614.1a).
    pub into_exile: bool,
    /// A land played by it enters tapped (CR 614.1d).
    pub tapped: bool,
    /// It covers each card exiled with the object its mark names, now and later (CR 607.2a, 611.2c);
    /// else that object itself.
    pub exiled_with: bool,
    /// It is for one card of those it covers. Such a row stands [`ONE_ROWS`] times in a line, so that the
    /// permissions of one object given again before the first is used are marks apart.
    pub one: bool,
}

/// How many rows each [`Permit::one`] has: so many unused ones of one object and player can stand at a
/// time.
pub const ONE_ROWS: u16 = 16;

impl Permit {
    /// "You may play that card this turn."
    pub const PLAIN: Self = Self {
        until: until::END_OF_TURN,
        cast_only: false,
        price: price::OWN,
        cost: Casting::NONE,
        spells: None,
        cond: Cond::NONE,
        into_exile: false,
        tapped: false,
        exiled_with: false,
        one: false,
    };
}

/// How long a [`Permit`] lasts, in the words of its text (CR 611.2a). "You" is its player.
pub mod until {
    /// "This turn", "until end of turn": to the cleanup step (CR 514.2).
    pub const END_OF_TURN: u8 = 0;
    /// "Until the end of your next turn".
    pub const END_OF_YOUR_NEXT_TURN: u8 = 1;
    /// "Until your next end step": to its beginning, in this turn when it is still to come.
    pub const YOUR_NEXT_END_STEP: u8 = 2;
    /// "Until your next turn": nobody plays a card in an untap step (CR 502.4).
    pub const YOUR_NEXT_TURN: u8 = 3;
    /// "During your next turn": it opens as that turn begins and ends with it.
    pub const DURING_YOUR_NEXT_TURN: u8 = 4;
    /// "For as long as it remains exiled" (CR 400.7).
    pub const WHILE_THERE: u8 = 5;
    /// "Until the beginning of your next upkeep": a skipped one is not it (CR 500.11, 503.1).
    pub const YOUR_NEXT_UPKEEP: u8 = 6;
    /// "Until end of combat on your next turn": to the end of its first combat phase, or of the turn
    /// when it has none (CR 511.3).
    pub const END_OF_COMBAT_ON_YOUR_NEXT_TURN: u8 = 7;
    /// "Until you exile another card with this": `PERMIT` for the next card ends it (CR 607.2a).
    pub const ANOTHER_IS_EXILED: u8 = 8;
    /// "During any turn you attacked with this", over a card in exile: open from the attack of the
    /// creature that exiled it to the end of that turn (CR 508.1k, 607.2a).
    pub const TURNS_ITS_EXILER_ATTACKED: u8 = 9;
    /// "For as long as you control this", over a card in exile: while its seat controls the permanent whose
    /// ability exiled it; over for good once it doesn't (CR 611.2b, 607.2a).
    pub const ITS_EXILER_IS_CONTROLLED: u8 = 10;
}

/// What a cast by a [`Permit`] costs (CR 118.9, 601.2f, 609.4b).
pub mod price {
    /// The card's own mana cost.
    pub const OWN: u8 = 0;
    /// Its own, and mana of any type may be spent.
    pub const ANY_TYPE: u8 = 1;
    /// Its own, and mana may be spent as though it were mana of any colour.
    pub const ANY_COLOUR: u8 = 2;
    /// "Without paying its mana cost".
    pub const FREE: u8 = 3;
    /// "{2} rather than its mana cost" (CR 118.9, 701.65a).
    pub const TWO: u8 = 4;
    /// Its Adventure face's own mana cost, and as an Adventure alone (CR 716.3).
    pub const ADVENTURE: u8 = 5;
    /// Another cost rather than its mana cost ([`Permit::cost`](super::Permit::cost); CR 118.9).
    pub const COST: u8 = 6;
}
