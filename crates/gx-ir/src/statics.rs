//! `gx-ir::statics`: the typed IR: static abilities (CR 604).
//!
//! A static ability does its thing all the time while its source is on the
//! battlefield (CR 604.1, 604.2): here, a list of [`Change`]s over a scope.
//! The scope is the source itself, the object the source is attached to
//! ("enchanted", "equipped", CR 301.5f, 303.4m), or every object of a set
//! ([`ObjSet`], CR 611.3a: whatever its text indicates at each moment).
//!
//! [`Change`] (shared with the effects a spell makes) derives no order or
//! hash, so [`StaticAbility`] orders and hashes by [`key`], a total key
//! consistent with its equality.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md), [06-layers.md](../../../docs/hld/06-layers.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::arith::History;
use crate::change::{Amount, Change};
use crate::filter::{CardType, Filter, ObjSet};
use crate::keyword::Keyword;

/// Whom a static ability affects.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    /// Its source ("this creature").
    This,
    /// The object its source is attached to (CR 301.5f, 303.4m).
    Attached,
    /// Every object of the set, as it stands at each moment (CR 611.3a).
    Objects(ObjSet),
    /// Every player of the set (CR 102.1, 102.3): a rule that names a player
    /// rather than the battlefield (CR 402.2, 305.2, 601.3e, 702.11c).
    Players(crate::filter::PlayerSet),
    /// The cards that are not on the battlefield, in whatever other zone, and pass the filter ("creature
    /// cards you own that aren't on the battlefield"; CR 109.2a, 611.3a).
    Elsewhere(Filter),
}

/// A game-state condition on a static ability: when it does not hold, the
/// static's continuous effects do nothing.
///
/// Grown only by appending variants (additive IR).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StaticCond {
    /// Applies only while some player is the monarch (CR 726.5).
    Monarch,
    /// Ascend on a permanent: controller gets the city's blessing upon
    /// controlling ten or more permanents (CR 702.131b).
    TenPermanents,
    /// Applies only while the static's source is untapped (CR 110.5).
    SourceUntapped,
    /// Applies only while the static's controller controls at least `n`
    /// permanents of the card type (CR 611.3a).
    ControlsAtLeast(CardType, u8),
    /// Applies only while the static's controller controls a commander it
    /// owns (CR 903.3).
    ControlsCommander,
    /// Applies only while the static's controller has at least `n` life
    /// (CR 119.1).
    LifeAtLeast(u8),
    /// "Can't attack or block unless you control another creature with power
    /// `n` or greater": a lift on the static's own attack and block
    /// restrictions (CR 508.1c, 509.1b), checked by combat when a creature is
    /// declared against the finished characteristics, never at layer time.
    NoOtherPower(u8),
    /// Applies only while its source is an attacking creature (CR 506.4,
    /// 611.3a): read at a combat declaration, like [`Self::SourceUntapped`].
    SourceAttacking,
    /// Applies only while the static's controller has at least `n` more life
    /// than their starting life total (CR 611.3a, 119.1, 103.4).
    LifeOverStart(u8),
    /// Applies only during its controller's turn: the controller is the
    /// active player (CR 102.1, 500.1, 611.3a). "During your turn".
    DuringYourTurn,
    /// Applies only during combat (CR 506.1, 611.3a): kept by a ban on activating abilities.
    DuringCombat,
    /// Applies only during a named part of a turn (CR 500.1, 500.7, 506.8, 611.3a).
    DuringWindow(crate::casting::Period, crate::casting::Turns),
    // M1Z-4 (seam M1Z-3)
    /// Applies only while the controller of the object the static's source is
    /// attached to is the monarch (CR 726, 611.3a).
    HostControllerIsMonarch,
    /// Applies only while the controller of the object the static's source is
    /// attached to is not the monarch (CR 726, 611.3a).
    HostControllerNotMonarch,
    // M1Z-5 (seam M1Z-3)
    /// Applies only while a card exiled under link `n` by an ability of the
    /// source is a creature card (CR 607.2a, 611.3a).
    LinkedCreatureCard(u8),
    // SEAM-FILT-2 (D-FILT-3 (a)): a filter owns its subtype names, so this
    // enum is not `Copy`.
    /// Applies only while the static's controller controls at least `n`
    /// permanents the filter accepts (CR 611.3a, 109.4).
    ControlsWhere {
        /// The permanents counted.
        filter: Box<Filter>,
        /// The least count.
        n: u8,
    },
    /// Applies only while the permanents the filter accepts have at least `n` counters on them, of
    /// every kind and all of them together (CR 122.1, 611.3a).
    CountersAmong {
        /// The permanents whose counters count.
        filter: Box<Filter>,
        /// The least number of counters.
        n: u8,
    },
    // M1P-18b: a count of cards in a graveyard.
    /// Applies only while the static's controller has at least `n` cards the
    /// filter accepts in their own graveyard ("as long as seven or more cards
    /// are in your graveyard", threshold; CR 611.3a, 404.1, 207.2c).
    YardAtLeast {
        /// The cards counted ([`Filter::Any`]: every card).
        filter: Box<Filter>,
        /// The least count.
        n: u8,
    },
    // M1P-5c (#2365): a this-turn tally of the controller.
    /// Applies only while the static's controller's this-turn tally of the
    /// history is at least `n` ("as long as two or more nonland permanents
    /// entered the battlefield under your control this turn", celebration;
    /// CR 611.3a, 500.4, 110.1): read from the seat's tally row at each walk.
    TurnHistory(History, u8),
    // #2736 slice 1: a condition on the attached object.
    /// Applies only while the object the static's source is attached to
    /// passes the filter ("as long as enchanted creature is red", "as long as
    /// equipped creature is legendary"; CR 611.3a, 303.4, 301.5): never holds
    /// with no host. The filter reads characteristics only.
    HostMatches(Box<Filter>),
    // #3947 Max speed (D-LABEL append)
    /// Applies only while the static's controller has max speed (`speed >= 4`,
    /// CR 702.178a, 702.179e, 611.3a).
    MaxSpeed,
    // #3950 (D-LABEL append)
    /// Applies only while some living opponent of the static's controller
    /// has at least `u8` seat counters of kind `Counter` (CR 122.1f,
    /// 611.3a, 102.2, 800.4a; corrupted: `OpponentCountersAtLeast(Poison, 3)`).
    OpponentCountersAtLeast(crate::effect::Counter, u8),
    // fam-entering (D-LABEL append)
    /// Applies only while the word of this index is the one chosen as the static's source entered
    /// (CR 607.2f, 607.2m, 614.12b).
    ChosenWord(u8),
    // #2736 slice 2 (D-LABEL append)
    /// Applies only while the static's own source passes the filter ("as long
    /// as this has four or more charge counters", "as long as it is equipped";
    /// CR 611.3a, 122.1): never holds with the source gone. Where the filter
    /// reads a characteristic it must be final by the static's own layer
    /// (CR 613.8).
    SourceMatches(Box<Filter>),
    // #4582 PR 1 (D-LABEL append)
    /// Applies only while the condition inside does not hold ("can't attack
    /// unless you control three or more creatures", "as long as you don't
    /// control a commander"; CR 611.3a, 508.1c, 509.1b): one level, over a
    /// condition read in the layer walk. Where that condition cannot hold for
    /// want of a subject, its negation does not hold either.
    Not(Box<StaticCond>),
    // #4582 PR 2 (D-LABEL append)
    /// Applies only while the cards in the static's controller's own
    /// graveyard have at least `n` different card types among them ("as long
    /// as there are four or more card types among cards in your graveyard",
    /// delirium; CR 611.3a, 205.2a, 404.1, 709.4): the types printed on each
    /// card, a split card's two halves together, one count for each type.
    YardTypesAtLeast(u8),
    /// Applies only while the static's controller has at least `n` cards in
    /// their hand ("at most `k` cards in hand" is [`Self::Not`] of this with
    /// `k + 1`; CR 611.3a, 402.1).
    HandAtLeast(u8),
    // #4924 (506.5; D-LABEL append)
    /// Applies only while its source is attacking alone: no other creature
    /// is attacking, whomever it attacks ("can't be blocked as long as it's
    /// attacking alone"; CR 506.5, 611.3a). Read at a
    /// combat declaration like [`Self::SourceAttacking`], so it serves only a
    /// "can't be blocked" rule of its own source.
    SourceAttackingAlone,
    // #4924 (506.5; D-LABEL append)
    /// Applies only while the permanent its source is attached to is
    /// attacking alone ("enchanted creature can't be blocked as long
    /// as it's attacking alone"; CR 506.5, 303.4, 611.3a). Read at a combat
    /// declaration like [`Self::SourceAttackingAlone`], on the host.
    HostAttackingAlone,
    // SIGN: gx-4e1d ascend (D-LABEL append)
    /// Applies only while the static's controller has the city's blessing (CR
    /// 702.131c, 702.131d, 611.3a).
    CitysBlessing,
    // #7310 (D-LABEL append)
    /// The controller's devotion to the colours of the mask (WUBRG bits 0 to 4)
    /// is at least the number (CR 700.5, 611.3a).
    DevotionAtLeast(u8, u8),
    /// Applies only while this alternative cost of the source was paid and the inner
    /// condition holds (CR 118.9, 611.3a, 702.176a).
    AltCostPaid(crate::casting::AltCost, Box<StaticCond>),
    // fam-state-condition
    /// Applies only while every one of the conditions holds (CR 611.3a).
    All(Vec<StaticCond>),
    /// Applies only while one of the conditions holds (CR 611.3a).
    Any(Vec<StaticCond>),
    /// Applies only while the condition holds for some player of the set, that player being its
    /// "you" ("as long as an opponent has ten or less life"; CR 611.3a, 102.2). The
    /// players are those still in the game (CR 800.4a).
    SomePlayer(crate::filter::PlayerSet, Box<StaticCond>),
    // fam-records (D-LABEL append)
    /// Applies only while the controller's count of this turn's events of one kind, over the objects
    /// the filter accepts, is at least `n` (CR 611.3a, 500.4): an artifact that entered under your
    /// control this turn.
    Watched(crate::arith::WatchEdge, Box<Filter>, u8),
    // fam-keywords, appended
    /// Storied on a permanent (CR 702.195a): with no change of its own, like
    /// [`Self::TenPermanents`]; three artifacts, legendary permanents or Sagas give its
    /// controller an enduring story.
    Storied,
    /// The ability's controller has an enduring story (CR 702.195b).
    EnduringStory,
    /// Applies only while the static's controller is the monarch (CR 726.2, 611.3a).
    YouAreMonarch,
    /// Applies only while the defending player of its source controls at least `n` permanents
    /// the filter accepts, that player being the filter's "you" (CR 506.2, 509.1b, 611.3a):
    /// read as blockers are declared, so it serves only the source's own "can't be blocked".
    DefenderControls {
        /// The permanents counted.
        filter: Box<Filter>,
        /// The least count.
        n: u8,
    },
    // fam-numbers
    /// Applies only while the static's controller has at most half the life they started
    /// with, rounded down (CR 611.3a, 119.1, 103.4).
    LifeAtMostHalfStart,
    // fam-conditions
    /// Applies only while the defending player of its source has at least so many counters of the
    /// kind (CR 122.1, 506.2): read as [`Self::DefenderControls`] is.
    DefenderCounters(crate::effect::Counter, u8),
    /// Applies only while no other player controls more permanents the filter accepts than the
    /// defending player of its source does (CR 506.2, 611.3a): read as [`Self::DefenderControls`] is.
    DefenderControlsMost(Box<Filter>),
    /// Applies only while the static's controller has completed at least so many dungeons (CR
    /// 309.7, 611.3a).
    DungeonsCompleted(u8),
    /// Applies only while the static's controller has more cards in hand than each of their
    /// opponents (CR 402.3, 611.3a).
    MostCardsInHand,
    /// Applies only while the colour is the most common one among all permanents, or tied for it (CR
    /// 105.1, 611.3a): colourless is no colour, and with no coloured permanent none is.
    MostCommonColour(crate::filter::Colour),
    /// Applies only while there is a colour that every permanent the filter accepts has, and one permanent
    /// at least (CR 105.2, 611.3a).
    ShareColour(Box<Filter>),
    /// Applies only while the permanents the filter accepts have at least `n` different powers
    /// among them (CR 208.1, 611.3a): read of the finished characteristics, so it serves only a rule
    /// for players (CR 613.11).
    PowersAtLeast {
        /// The permanents whose powers are told apart.
        filter: Box<Filter>,
        /// The least number.
        n: u8,
    },
    /// Applies only while some opponent of the static's controller has more of what is measured
    /// than the controller (CR 102.2, 109.4, 611.3a): it serves only a rule for players.
    OpponentHasMore(crate::flow::Measure),
    // conditions, appended (D-LABEL append)
    /// At least `n` cards in exile that the filter accepts, whoever owns them unless it says so (CR
    /// 611.3a, 406.1).
    ExileAtLeast {
        /// The cards counted ([`Filter::Any`]: every card, face down too).
        filter: Box<Filter>,
        /// The least count.
        n: u8,
    },
    /// At least `n` cards exiled with the source under `link` (CR 611.3a, 607.2a).
    LinkedAtLeast {
        /// The link.
        link: u8,
        /// The least count.
        n: u8,
    },
    /// At least `n` cards in the static's controller's library (CR 611.3a, 401.3).
    LibraryAtLeast(u8),
    /// At least `n` unspent mana of the static's controller (CR 611.3a, 106.4).
    UnspentAtLeast(u8),
    /// At least `n` card types among the cards exiled with the source under `link` (CR 611.3a, 607.2a,
    /// 205.2a).
    LinkedTypes {
        /// The link.
        link: u8,
        /// The types there must be.
        n: u8,
    },
    /// Applies only while the permanents the filter accepts have at least `n` different kinds of
    /// counters among them, counted once for each kind (CR 122.1, 611.3a): read in the layer walk.
    CounterKindsAmong {
        /// The permanents whose counters' kinds count.
        filter: Box<Filter>,
        /// The least number of kinds.
        n: u8,
    },
    /// Applies only while the permanents the filter accepts have at least `n` unlocked doors among
    /// them: a Room with both doors unlocked has two (CR 709.5, 611.3a).
    DoorsAmong {
        /// The Rooms whose doors count.
        filter: Box<Filter>,
        /// The least number of doors.
        n: u8,
    },
    /// Applies only while the top card of the static's controller's library passes the filter
    /// (CR 401.5, 611.3a).
    LibraryTopMatches(Box<Filter>),
}

/// A static ability (CR 604.1): its scope, the changes it makes, and an
/// optional game-state condition ([`StaticCond`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaticAbility {
    /// Whom it affects.
    pub scope: Scope,
    /// What it does, in printed order.
    pub changes: Vec<Change>,
    /// Condition under which the static applies (`None`: always).
    pub cond: Option<StaticCond>,
}

/// A total order key of one change, consistent with its equality: the
/// variant, the two amounts (X above every fixed number) and the keyword.
/// Two changes whose payload has no bits in the key (`PumpExpr`'s values,
/// `BlockedBy`'s and `FlashFor`'s filters, `CopyOf`'s object) order alike.
pub fn key(c: &Change) -> (u8, i32, i32, Option<Keyword>) {
    let n = |a: Amount| match a {
        Amount::Fixed(n) => i32::from(n),
        Amount::X => i32::MAX,
    };
    let two = |a: &bool, b: &bool| i32::from(*a) | i32::from(*b) << 1;
    let cda = |(a, b): (i32, i32)| (3, a, b, None);
    match c {
        Change::Pump { power, toughness } => (0, n(*power), n(*toughness), None),
        Change::GrantKeyword(k) => (1, 0, 0, Some(k.clone())),
        Change::Control => (2, 0, 0, None),
        Change::MonarchControls => (2, 1, 0, None),
        // The `cda` family orders by `Cda::code`; the `rule` family by `Rule::key`.
        Change::Cda(x) => cda(x.code()),
        Change::Rule(x) => x.key(),
        Change::PumpExpr { .. } => (5, 0, 0, None),
        Change::Times { power, toughness } => (6, i32::from(*power), i32::from(*toughness), None),
        Change::FlashFor(_) => (8, 0, 0, None),
        Change::ProhibitGameEnd { win } => (9, i32::from(*win), 0, None),
        // The object reference holds no bits in the key, as the filters above.
        Change::CopyOf(..) => (11, 0, 0, None),
        // The granted ability holds no bits in the key, as the filters above.
        Change::GrantAbility(_) => (12, 0, 0, None),
        Change::SetPtFromLinked(n) => (13, i32::from(*n), 0, None),
        Change::AddTypesFromLinked(n) => (14, i32::from(*n), 0, None),
        // M1P-0b: the permission filters hold no bits in the key, as above.
        Change::PlayFromTop {
            look,
            any_mana_type,
            any_colour,
            ..
        } => (15, i32::from(*look), two(any_mana_type, any_colour), None),
        Change::CastFromHandFree(_) => (16, 0, 0, None),
        Change::PlayFromGraveyardPerType => (17, 0, 0, None),
        Change::RetainMana(c) => (18, *c as i32, 0, None),
        Change::NoLifeGain => (19, 0, 0, None),
        Change::NoLifeLoss => (19, 1, 0, None),
        Change::PlayFromTopGrant {
            look,
            any_mana_type,
            any_colour,
            grant,
            ..
        } => {
            let any = two(any_mana_type, any_colour);
            (21, i32::from(*look), any, Some(grant.clone()))
        }
        Change::LoseKeyword(k) => (22, 0, 0, Some(k.clone())),
        // The filter holds no bits in the key, as the other permissions'.
        Change::PlayLandsFromGraveyard(_) => (23, 0, 0, None),
        // `from`, `free` and `your_turn` hold no more than a few bits.
        Change::PlayLimited {
            from,
            free,
            your_turn,
            any_number,
            lands,
            ..
        } => (
            24,
            two(free, your_turn) | two(any_number, lands) << 2,
            match from {
                crate::filter::Zone::Graveyard => 0,
                crate::filter::Zone::Hand => 1,
                _ => 2,
            },
            None,
        ),
        Change::PlayFromYards { lands, .. } => (37, i32::from(*lands), 0, None),
        // The values hold no bits in the key, as `PumpExpr`'s.
        Change::SetBasePtExpr { .. } => (25, 0, 0, None),
        // The counted filter holds no bits in the key, as the permissions'.
        Change::BoastCostLess { generic, each } => {
            (26, i32::from(*generic), i32::from(each.is_some()), None)
        }
        Change::NoDraws(n) => (28, i32::from(*n), 0, None),
        // The set holds no bits in the key, as the filters above.
        Change::GainActivatedOf(_) => (29, 0, 0, None),
        Change::GainLoyaltyOf(_) => (37, 0, 0, None),
        Change::PlayRevealed { hand, alone } => (30, i32::from(*hand), i32::from(*alone), None),
        Change::PlayFromExile { .. } => (31, terms(c), 0, None),
        Change::CostInstead { .. } | Change::CastCost { .. } => (38, terms(c), 0, None),
        Change::LookFaceDown => (32, 0, 0, None),
        Change::CantHaveKeyword(k) => (33, 0, 0, Some(k.clone())),
        Change::CastEnters { .. } => (34, terms(c), 0, None),
        // The set and the list hold no bits in the key, as the filters above.
        Change::GainKeywordsOf(_) => (35, 0, 0, None),
        Change::LookExiled(_) => (36, 0, 0, None),
    }
}

/// The terms of a [`Change::PlayFromExile`], a [`Change::CastEnters`] or a [`Change::CostInstead`] as bits; the
/// cards, the cost and the spells hold none, as the filters of [`key`].
fn terms(c: &Change) -> i32 {
    let of = |bits: &[bool]| bits.iter().fold(0, |n, b| n << 1 | i32::from(*b));
    match c {
        Change::PlayFromExile {
            lands,
            casts,
            any_mana_type,
            flash,
            ..
        } => of(&[*lands, *casts, *any_mana_type, *flash]),
        Change::CastEnters {
            tapped,
            finality,
            plus,
            exiled,
            heard,
            flash,
        } => of(&[*flash, *heard, *tapped, *finality, *exiled, *plus]),
        Change::CostInstead {
            once,
            your_turn,
            first,
            ..
        } => of(&[*first, *once, *your_turn]),
        Change::CastCost { added, .. } => of(&[true, *added, false]),
        _ => 0,
    }
}

impl StaticAbility {
    fn keys(&self) -> impl Iterator<Item = (u8, i32, i32, Option<Keyword>)> + '_ {
        self.changes.iter().map(key)
    }
}

impl PartialOrd for StaticAbility {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for StaticAbility {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        self.scope
            .cmp(&other.scope)
            .then_with(|| self.cond.cmp(&other.cond))
            .then_with(|| self.keys().cmp(other.keys()))
    }
}

impl core::hash::Hash for StaticAbility {
    fn hash<H: core::hash::Hasher>(&self, h: &mut H) {
        self.scope.hash(h);
        self.cond.hash(h);
        self.changes.len().hash(h);
        for k in self.keys() {
            k.hash(h);
        }
    }
}
