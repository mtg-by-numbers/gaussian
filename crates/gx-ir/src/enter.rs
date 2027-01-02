//! `gx-ir::enter`: the typed IR: how a permanent enters the battlefield (CR 614.1c, 614.1d, 614.12).
//!
//! An [`Entry`] is a permanent's own entry modifiers: it enters tapped, or
//! with counters, by its own ability (CR 614.1d, 614.1c). It is a self-replacement
//! that reads the permanent as it would exist (614.12); "tapped" and "with N
//! counters" commute with every other replacement, so no CR 616.1 order
//! arises among them.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::continuous::Continuous;
use crate::cost::CostPart;
use crate::effect::Counter;
use crate::filter::{CardType, Colour, Filter};
use crate::flow::{Cond, DayNight};
use crate::keyword::Keyword;
use crate::value::Value;

/// A permanent's replacement on how other objects its controller will control
/// enter, CR 614.1c: each object matching `who` enters with `amount` counters;
/// `amount` is a constant or the count of a set taken before the batch,
/// CR 614.12.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Grant {
    /// Which entering objects receive the counters.
    pub who: Filter,
    /// The kind of counter added as each matching object enters (CR 122.6).
    pub counter: Counter,
    /// The number of counters: a constant or the count of a set taken before
    /// the batch (CR 614.12).
    pub amount: Value,
}

/// "Each other creature you control enters as a Mutant in addition to its other types" (CR 614.1c, 614.12):
/// what a permanent makes of the others that enter.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Becomes {
    /// Which entering objects.
    pub who: Filter,
    /// What they are besides, for as long as they are there.
    pub effect: Continuous,
}

/// "If it's a creature, it enters with a +1/+1 counter on it", said by the effect that puts the
/// permanent onto the battlefield (CR 614.1c, 614.1d, 614.12).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntersWhen {
    /// What it must be as it enters, not where it was (CR 614.12).
    pub test: Filter,
    /// It enters tapped (CR 614.1d).
    pub tapped: bool,
    /// It enters with these counters (CR 122.6).
    pub counters: Vec<(Counter, Value)>,
}

/// A choice its controller makes as it enters (CR 614.1c, 614.12); the
/// abilities that read "the chosen type" or "the chosen colour" read it
/// (CR 607.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Choose {
    /// A creature type (CR 205.3m).
    CreatureType,
    /// A colour (CR 105.1).
    Colour,
    /// A choice between `n` words with no rules meaning, made as it enters
    /// (CR 614.1c, 614.12b, 607.2f); the answer is the word's index, 0 first.
    /// The abilities that refer to the choice are [`Anchored`]
    /// (CR 607.2m, 614.12b).
    ///
    /// [`Anchored`]: crate::ability::Ability::Anchored
    Word(u8),
    /// Riot (CR 702.136a): its controller chooses whether it enters with an
    /// additional +1/+1 counter; if they don't, it gains haste. The choice is
    /// made as it enters, before the replacements that modify the counters it
    /// enters with (CR 614.12, 616.1); the haste is an effect of its own,
    /// not an ability of the permanent, so it lasts as long as the permanent
    /// does. Each instance chooses separately (CR 702.136b).
    Riot,
    /// Unleash (CR 702.98a): its controller chooses whether it enters with an
    /// additional +1/+1 counter. The choice is made as it enters, before the
    /// replacements that modify the counters it enters with (CR 614.12,
    /// 616.1), and is kept as a mark on the permanent: the restriction it
    /// carries (it can't block while it has a +1/+1 counter) reads the mark,
    /// not the choice's answer.
    Unleash,
    /// A colour other than the one named (CR 105.1): "as it enters, choose a
    /// colour other than black". Made as it enters like [`Choose::Colour`]
    /// (CR 614.1c, 614.12) and read the same way (CR 607.2); the named colour
    /// is not offered.
    ColourExcept(Colour),
    /// Devour N (CR 702.82a): as it enters, its controller may sacrifice any
    /// number of creatures (one pick list, made before it enters, CR 614.12a);
    /// it enters with N +1/+1 counters for each. The number sacrificed is kept
    /// on the permanent for the abilities that read it (CR 702.82b).
    Devour(u8),
    /// Amplify N (CR 702.38a): as it enters, its controller may reveal any
    /// number of cards from their hand that share a creature type with it (one
    /// pick list, made before it enters, CR 614.12a); it enters with N +1/+1
    /// counters for each card revealed.
    Amplify(u8),
    /// Tribute N (CR 702.104a): as it enters, its controller chooses an
    /// opponent, who may have it enter with N additional +1/+1 counters. Made
    /// before it enters (CR 614.12a); whether the opponent did is kept on the
    /// permanent for the abilities that ask whether tribute was paid
    /// (CR 702.104b, [`crate::flow::Cond::TributeNotPaid`]).
    Tribute(u8),
    // fam-chosen
    /// A player (CR 614.1c, 614.12, 607.2), kept on the permanent for the
    /// abilities that read "the chosen player".
    Player,
    /// An opponent of its controller (CR 102.3), kept like [`Choose::Player`].
    Opponent,
    /// A card name (CR 201.4), one of these, kept on the permanent for the abilities that read
    /// "the chosen name".
    CardName(CardNames),
    /// An opponent of the player it would enter under, who controls it from the moment it is on the
    /// battlefield (CR 614.1c, 616.1b, 110.2). Settled before the rest of its entry; nothing is kept.
    Under,
    // counters, appended (D-LABEL append)
    /// A number from the first to the second (CR 107.1, 614.12), kept on the permanent and read as
    /// [`crate::arith::Expr::ChosenNumber`] (CR 607.2d).
    Number(u8, u8),
    // choices as it enters, appended
    /// A land type (CR 205.3i), kept like a creature type: a basic one of this mask (Plains, Island,
    /// Swamp, Mountain, Forest are bits 0 to 4; CR 305.6), or any with [`Choose::ANY_LAND_TYPE`].
    LandType(u8),
    /// A card type (CR 205.2a) of this mask, one bit each in [`CardType`]'s order.
    CardType(u16),
    /// Odd or even (CR 107.1; zero is even).
    Parity,
    /// One of the creature types that this list of [`Choose::TYPE_LISTS`] names (CR 205.3m), kept like
    /// any creature type.
    TypeAmong(u8),
    /// One of the colours in this 5-bit WUBRG mask (CR 105.1: e.g. "choose black or red"),
    /// kept like [`Choose::Colour`].
    ColourMask(u8),
    /// Any amount of life, paid as it enters (CR 119.4, 614.1c, 614.12): a number from 0 to what its
    /// controller can pay, kept and read like a [`Choose::Number`] (CR 607.2d).
    AnyLife,
}

impl Choose {
    /// The lists of creature types that cards offer, each in the order of the text.
    pub const TYPE_LISTS: [&[&str]; 1] = [&[
        "Elemental",
        "Elf",
        "Faerie",
        "Giant",
        "Goblin",
        "Kithkin",
        "Merfolk",
        "Treefolk",
    ]];
    /// The mask of a choice of any land type.
    pub const ANY_LAND_TYPE: u8 = 0x20;
    /// The mask of a choice of any of the five basic land types.
    pub const BASIC_LAND_TYPES: u8 = 0x1F;
}

/// The names a player may choose from, by what the card with the name is ("a nonland card name"),
/// not by what an object with it is in play (CR 201.4a). The default is any card name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CardNames {
    /// The card has this type.
    pub is: Option<CardType>,
    /// The card has none of these types.
    pub is_not: [Option<CardType>; 2],
    /// The card is no basic land.
    pub no_basic_land: bool,
}

/// "As this enters, you may have it enter as a copy of a permanent on the battlefield, or of a card in
/// a graveyard, that passes `filter`" (CR 614.1c, 614.12, 707.2, 707.5): its controller chooses one, not a
/// target, or none; the copy takes its copiable values and enters as the card they name (CR 707.6, 614.12).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CopyEntry {
    /// What it may copy, read as it is now: cards in graveyards when it asks for that zone, else permanents.
    pub filter: Filter,
    /// It enters tapped when it is a copy (the same replacement says so, CR 614.1d); it does not
    /// when its controller copies nothing.
    pub tapped: bool,
    /// The counters the same replacement adds when it is a copy (CR 614.1c, 122.6).
    pub with: Vec<CopyCounters>,
    /// The same replacement adds the counters that the copied object has, as many of each kind (CR 122.1, 614.1c).
    pub counters_of: bool,
    /// "If you do, it gains haste until end of turn": what it has besides, no part of the copy (CR 611.2a, 614.1c).
    pub gains: Vec<Keyword>,
    /// "When you do, ...": its reflexive trigger, whose event names the copied object (CR 603.12, 707.9e).
    pub then: Option<Box<crate::effect::Body>>,
    /// The exceptions of the same replacement, part of what the copy is (CR 707.9a, 707.9b).
    pub except: crate::tokens::CopyExcept,
    /// It is a copy only until end of turn; then it is the printed card again (CR 611.2a, 707.2).
    pub until_end_of_turn: bool,
    /// A test of the entering creature: when it does not hold, the copy has no exceptions
    /// (CR 614.1c, 707.9b): "except if this creature was embalmed".
    pub except_if: Option<Filter>,
}

impl CopyEntry {
    /// A copy of what passes `filter`, and nothing else.
    #[must_use]
    pub fn of(filter: Filter) -> Self {
        Self {
            filter,
            tapped: false,
            with: Vec::new(),
            counters_of: false,
            gains: Vec::new(),
            then: None,
            except: crate::tokens::CopyExcept::default(),
            until_end_of_turn: false,
            except_if: None,
        }
    }
}

/// Counters a permanent enters with only as a copy (CR 614.1c, 614.12): `n` of `kind` when `test` holds.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CopyCounters {
    pub kind: Counter,
    pub n: crate::value::Value,
    pub test: CopyTest,
}

/// When a permanent that enters as a copy has [`CopyCounters`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CopyTest {
    /// Whatever it copies.
    Always,
    /// It is such an object as it enters, the copy with its exceptions (CR 614.12).
    Result(Filter),
    /// The permanent it copies is such an object.
    Copied(Filter),
}

/// What a replacement effect of something else changes about an object that enters (CR 614.1c, 614.1d,
/// 614.12): said by a permanent, or by a spell or ability for a time.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Changed {
    /// What enters, read as it would exist on the battlefield (CR 614.12).
    pub objects: Filter,
    /// Where it has to come from.
    pub came: Came,
    /// What is changed.
    pub to: Entering,
}

/// Where the objects of a [`Changed`] come from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Came {
    /// From anywhere.
    #[default]
    Anywhere,
    /// It wasn't cast (CR 601.2, 707.10).
    Uncast,
    /// It enters from exile, or after being cast from exile (CR 601.2a).
    FromExile,
}

impl Changed {
    /// "Objects passing the filter enter tapped", or untapped, as a replacement.
    #[must_use]
    pub fn plain(objects: Filter, to: Entering) -> crate::ability::Repl {
        crate::ability::Repl::Entering(Box::new(Self {
            objects,
            came: Came::Anywhere,
            to,
        }))
    }
}

/// The change of a [`Changed`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Entering {
    /// It enters tapped (CR 614.1d).
    Tapped,
    /// It enters untapped (CR 614.1d).
    Untapped,
    /// It enters with so many more counters of the kind (CR 122.6).
    With(Counter, u8),
    /// It is exiled instead (CR 614.1a).
    Exiled,
    /// It is shuffled into its owner's library instead (CR 614.1a, 701.24a).
    Shuffled,
    /// It enters tapped and attacking; its controller chooses whom or what (CR 508.4, 614.1d).
    Attacking,
    /// It enters under the replacement's controller's control instead (CR 614.1c, 616.1b).
    UnderYou,
}

/// "As this enters, you may pay this" (CR 614.1c, 614.12a, 118.12), and what hangs on it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Price {
    /// What is paid.
    pub part: CostPart,
    /// What hangs on it.
    pub then: Priced,
    /// "If you revealed one this way or you control one": a permanent of theirs that passes the part's
    /// filter is as good as the payment.
    pub or_control: bool,
    /// It is no choice: who can pay it does (CR 118.12).
    pub must: bool,
}

/// What hangs on a [`Price`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Priced {
    /// Unpaid, it enters tapped (CR 614.1d).
    Tapped,
    /// Unpaid, it is put into its owner's graveyard instead (CR 614.1a).
    Buried,
    /// Paid, it enters with so many +1/+1 counters (CR 122.6).
    Counters(u8),
    /// It enters with so many +1/+1 counters for each object paid.
    Each(u8),
}

/// "As this enters [or is turned face up], it becomes your choice of..." (CR 614.1c, 613.2a, 707.2):
/// each option is a copiable set of characteristics (`CopyExcept`). With `coin`, an uncalled coin flip
/// picks option 0 (heads) or option 1 (tails) instead of asking its controller (CR 705.2).
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BecomesChoice {
    /// Two or three copiable options, in printed order.
    pub options: Vec<crate::tokens::CopyExcept>,
    /// Uncalled coin flip picks option 0 (heads) or 1 (tails) (CR 705.2).
    pub coin: bool,
}

/// The event of a permanent that an [`Entry`] modifies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum When {
    /// As it enters (CR 614.1c).
    #[default]
    Enters,
    /// As it is turned face up (CR 708.11), not as it enters.
    TurnedUp,
    /// As it enters or is turned face up (CR 614.1c, 708.11).
    EntersOrTurnedUp,
    /// As it transforms into the face that says so (CR 701.27i), not as it enters.
    Transforms,
}

/// What a permanent's own replacement effects change as it enters (CR 614.1c), or as the other event
/// of [`Entry::when`] happens to it.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Entry {
    /// The event that all of it is about.
    pub when: When,
    /// It enters tapped (CR 614.1d).
    pub tapped: bool,
    /// It enters tapped when this condition holds, tested as the permanent
    /// would enter, before it is on the battlefield ("enters tapped unless
    /// you control ..." is `Not` of the condition; CR 614.1c, 614.12).
    pub tapped_if: Option<Cond>,
    /// It enters with these counters (CR 122.6): a kind and an amount, a
    /// constant or the X its spell was cast with (CR 107.3m).
    pub counters: Vec<(Counter, Value)>,
    /// Replacements on how other objects its controller puts onto the
    /// battlefield enter with counters (CR 614.1c, 614.12).
    pub grants: Vec<Grant>,
    /// What the others its controller puts onto the battlefield are besides as they enter.
    pub becomes: Vec<Becomes>,
    /// The choice it makes as it enters; `None` when it makes none
    /// (CR 614.1c, 614.12).
    pub choose: Option<Choose>,
    /// A second choice of a distinct kind made as it enters (CR 614.1c, 614.12),
    /// e.g. a colour and a creature type or a colour and an opponent.
    pub choose_also: Option<Choose>,
    /// What its controller may pay as it enters.
    pub price: Option<Price>,
    /// It may enter as a copy of a permanent on the battlefield (CR 614.1c, 707.2); `None` when
    /// it may not.
    pub copy: Option<CopyEntry>,
    /// "If it's neither day nor night, it becomes day (night) as this enters"
    /// (CR 732.1, 614.1c): the game's designation named in the batch that
    /// makes the permanent, when the game has neither.
    pub neither_becomes: Option<DayNight>,
    /// "If it was kicked, it enters with [counters] and with flying": the keyword it has besides the
    /// counters of its one conditional amount ([`Value::When`]), for as long as it is there (CR 614.1c,
    /// 702.33d). No ability of the card, so a copy of the permanent does not have it (CR 707.2).
    pub gives: Option<Keyword>,
    /// "It enters with ... and with '[ability]'": the ability it has for as long as it is there, and the test that
    /// stands under if any (CR 614.1c, 702.33d, 702.138c). No ability of the card either.
    pub with: Option<(Option<crate::flow::Cond>, Box<crate::ability::Ability>)>,
    /// "It enters with your choice of a flying counter or a first strike counter" (CR 614.1c, 614.12a).
    pub either: Option<CounterChoice>,
    /// What its [`Choose::Devour`] sacrifices when that isn't creatures (devour [quality], CR 702.82c).
    pub devours: Option<Filter>,
    /// As it enters, its controller first looks at an opponent's hand, then makes its entry choice
    /// (CR 701.20e, 402.3, 614.1c).
    pub look_at_hand: bool,
    /// Copiable entry choice (or coin flip) setting base P/T and optional types/keywords
    /// (CR 614.1c, 613.2a, 707.2, 708.11).
    pub becomes_choice: Option<BecomesChoice>,
}

/// "It enters with your choice of" one counter of these kinds (CR 614.1c, 614.12a, 122.1).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CounterChoice {
    /// The kinds to choose from.
    pub kinds: Vec<Counter>,
    /// One counter each of as many different kinds as this; the choice is the kinds it goes without
    /// when that is one less than all of them.
    pub take: u8,
    /// Only if this holds as it enters ("this escapes with", CR 702.138c).
    pub when: Option<Cond>,
}
