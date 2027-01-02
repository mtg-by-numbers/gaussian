//! `gx-ir::rule`: the typed IR: rule-changing static effects, such as what may attack or block (CR 613.11, 508.1).
//!
//! A [`Rule`] is one change a static ability or a continuous effect makes
//! to a rule of the game, applied after the layers (CR 613.11): a
//! restriction on declaring attackers or blockers (CR 508.1c, 509.1b), an
//! attack requirement ("attacks each combat if able", "attacks enchanted
//! creature's controller each combat if able", CR 508.1d), a blocking
//! requirement ("must be blocked if able", "all creatures [matching filter]
//! able to block it do so", CR 509.1c), or a cost of declaring one
//! (CR 508.1g-508.1h, 509.1d). The affected set is the change's own, as for
//! any other [`crate::change::Change`].
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::cost::Cost;
use crate::effect::Counter;
use crate::filter::{Filter, ObjRef, PlayerRef};
use crate::keyword::Keyword;
use crate::value::Value;

/// What a creature that blocks [`Rule::BlocksDespite`] an evasion ability reads as other than it is
/// (CR 609.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AsThough {
    /// The attacker has no landwalk (CR 702.14c): of one kind, as
    /// [`Keyword::Landwalk`](crate::keyword::Keyword::Landwalk) writes it, or of any.
    NoWalk(Option<u8>),
    /// The attacker has no shadow (CR 702.28b): a blocker that has shadow can't block it.
    NoShadow,
    /// The blocker has shadow (CR 702.28b), as it may have.
    HasShadow,
    /// The blocker is untapped (CR 509.1a).
    Untapped,
}

/// What keeps a creature from attacking that a [`Rule::AttackDespite`] passes over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AttackBar {
    /// It came under its controller's control this turn (CR 302.6): "as though it had haste".
    Sickness,
    /// It has defender (CR 702.3b).
    Defender,
}

/// What of a player a [`Rule::CantAttackYou`] keeps creatures from attacking (CR 508.1b, 508.1c), or a
/// [`Rule::DeclareCost`] is about (CR 508.1h).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Attacked {
    /// That player.
    Player,
    /// That player and each planeswalker they control.
    PlayerOrPlaneswalkers,
    /// Each permanent they control, a planeswalker or a battle, and not that player (CR 310.9).
    Permanents,
    /// Each planeswalker they control, and not that player.
    Planeswalkers,
    /// Each permanent that passes the filter, read with that player as "you", and not that player.
    Matching(Filter),
}

impl Attacked {
    /// Its part of [`Rule::key`].
    fn key(&self) -> i32 {
        match self {
            Self::Player => 0,
            Self::PlayerOrPlaneswalkers => 1,
            Self::Permanents => 4,
            Self::Planeswalkers => 8,
            Self::Matching(f) => hash_of(f) << 5 | 16,
        }
    }
}

/// What a [`Rule::DeclareCost`] asks its cost for (CR 508.1g, 508.1h, 509.1d).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Declared {
    /// That the creature attacks: anyone, or what is named of the controller of the rule's source.
    Attack(Option<Attacked>),
    /// That it blocks a creature that passes the filter.
    Block(Filter),
    /// That a creature blocks it: the player who controls the blocker pays, once for each.
    BeBlocked,
}

/// One rule-changing effect.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rule {
    /// The objects can't attack (CR 508.1c).
    CantAttack,
    /// The objects can't block (CR 509.1b).
    CantBlock,
    /// The objects can't be blocked (CR 509.1b).
    CantBeBlocked,
    /// The objects can't attack, block or be blocked unless the player who declares it pays `cost` for each
    /// of them (CR 508.1g, 508.1h, 509.1d). A number in the cost is read as the total is determined, and
    /// [`ObjRef::Bound`] in it is the creature that is declared.
    DeclareCost {
        /// What is paid for.
        act: Declared,
        /// What is paid.
        cost: Cost,
    },
    /// No creature but the objects of the effect can attack while it lasts (CR 508.1c): one that comes later, or one
    /// of them that left and came back (CR 400.7), can't either.
    OnlyTheseAttack,
    /// No more than `n` creatures can attack this permanent each combat (CR 508.1c).
    MaxAttackersOnSelf(u8),
    /// The objects attack each combat if able (CR 508.1d).
    MustAttack,
    /// The objects attack in one combat phase if able, the one that ends the effect
    /// (`Duration::EndOfItsNextCombat`; CR 508.1d, 611.2a).
    MustAttackThatCombat,
    /// The objects do not untap during their controller's untap step (CR 502.3).
    CantUntap,
    /// The seat has no maximum hand size (CR 402.2).
    NoMaxHandSize,
    /// The seat may play `n` additional lands each turn (CR 305.2).
    ExtraLands(u8),
    /// The seat has hexproof: an opponent's spell or ability can't target it
    /// (CR 702.11c).
    Hexproof,
    /// The player has shroud (CR 702.18a).
    Shroud,
    /// The player has protection from the objects the filter passes, every one with
    /// [`Filter::Any`] (CR 702.16a, 702.16j).
    PlayerProtection(Filter),
    /// All creatures able to block the objects do so (CR 509.1c).
    MustBeBlockedByAll,
    /// The objects must be blocked by at least one creature if able (CR 509.1c).
    MustBeBlocked,
    /// The objects must be blocked by a creature that the filter passes if able (CR 509.1c).
    MustBeBlockedBy(Filter),
    /// The objects must be blocked by two or more creatures if able (CR 509.1c).
    MustBeBlockedByTwo,
    /// All creatures matching the filter that are able to block the objects do
    /// so (CR 509.1c).
    MustBeBlockedByAllMatching(Filter),
    /// The objects attack the controller of the permanent the source is
    /// attached to each combat if able (CR 508.1d).
    MustAttackHostController,
    /// The objects attack a player who is what the [`Filter::Player`] asks each combat if able (CR 508.1d).
    MustAttackOneOf(Filter),
    /// Creatures can't attack what `what` says of the source's controller, or with `owner` of its owner
    /// (CR 508.1c, 802.3a).
    CantAttackYou {
        /// The player, the permanents of that player, or both.
        what: Attacked,
        /// Whether that player is the source's owner and not its controller (CR 108.3).
        owner: bool,
    },
    /// Creatures can't attack a defending player who controls no permanent
    /// that passes the filter, read with that player as "you" (CR 508.1c,
    /// 802.3a), or who is not what a [`Filter::Player`] asks.
    CantAttackUnless(Filter),
    /// The objects attack only the opponent of their controller who sits nearest in the direction the source has
    /// chosen, or a planeswalker of that player's (CR 508.1c, 607.2d, 802.3a).
    AttackNearest,
    /// Creatures can attack as though `despite` did not keep them from it (CR 508.1a, 609.4): anyone and anything, or
    /// with a [`Filter::Player`] only a player who is what it asks, and with `walkers` their planeswalkers.
    AttackDespite {
        /// What does not keep them from it.
        despite: AttackBar,
        /// Whom they can attack so.
        whom: Filter,
        /// Their planeswalkers too.
        walkers: bool,
    },
    /// The objects are goaded by the controller of the effect that made this, or
    /// of the source of the static that does: each attacks each combat if able and
    /// attacks a player other than that controller if able (CR 701.15a, 701.15b).
    /// An effect's lasts as the effect says; a static's, as long as the static.
    Goad,
    /// The objects may attack although they have defender; they keep the
    /// keyword (CR 702.3b, 609.4, 508.1a).
    IgnoreDefender,
    /// The objects assign combat damage equal to their toughness rather than
    /// their power (CR 510.1c, 609.4).
    ToughnessDamage,
    // SIGN: #5223 PR 2 (detain), appended
    /// The objects' activated abilities can't be activated, mana abilities
    /// and loyalty abilities among them (CR 701.35a).
    CantActivate,
    /// The objects' mana abilities can't be activated (CR 602.5, 605.1a).
    CantMakeMana,
    /// Optional attack cost: the attacking player may exert this creature as
    /// it attacks (CR 701.43d, 508.1g).
    MayExert,
    // SIGN: #5159 deck 117 (appended)
    /// The objects crew Vehicles as though their power were `n` greater
    /// (CR 702.122a, 609.4).
    CrewBonus(u8),
    /// [`Self::CrewBonus`] of a saddle cost (CR 702.171a).
    SaddleBonus(u8),
    /// The static's controller's creatures untap during each other player's untap step
    /// (CR 502.3, 611.3a): a rule of the seat, served as a player rule.
    UntapEachOtherStep,
    // #2732: appended
    /// The seat may cast spells that pass the filter as though they had flash
    /// (CR 601.3e, 702.8a): given for the turn by `Effect::TurnRule`, or as a
    /// static's change through `Change::FlashFor`.
    FlashSpells(Filter),
    // SIGN: #5152 (appended)
    /// The seat may cast spells that pass the filter from its graveyard
    /// (CR 601.3, 611.2a): given for the turn by `Effect::TurnRule`.
    CastFromGraveyard(Filter),
    /// Objects can't be blocked by objects passing the filter (CR 509.1b).
    /// A [`Filter::Player`], or `Not` of one, asks the defending player and not the blocker.
    BlockedBy(Filter),
    /// Objects can't be blocked by more than `n` creatures (CR 509.1b).
    MaxBlockers(u8),
    /// Objects can't block objects passing the filter (CR 509.1b), mirror of [`Rule::BlockedBy`].
    CantBlockMatching(Filter),
    /// Objects can't be blocked except by `n` or more creatures (CR 509.1b, 702.111a; `n >= 2`).
    MinBlockers(u8),
    /// Creatures can block `n` additional creatures (CR 509.1a; `u8::MAX` is any number).
    BlockExtra(u8),
    /// The same with a number read as blockers are declared.
    BlockExtraEach(Value),
    /// Objects assign no combat damage (CR 510.1a).
    NoCombatDamage,
    // SIGN: #7294 (RequireCombat), appended
    /// The objects block each combat if able (CR 509.1c).
    MustBlock,
    /// The objects block the named attacker if able (CR 509.1c).
    MustBlockObject(ObjRef),
    /// The objects attack the named player if able (CR 508.1d).
    MustAttackPlayer(PlayerRef),
    // fam-mechanics
    /// The attacker's controller may tap another creature as it attacks, and
    /// then it gets that creature's power (CR 702.154a, 508.1g).
    MayEnlist,
    // fam-combat
    /// Each object assigns its combat damage as though it weren't blocked (CR 510.1c, 609.4); with
    /// `may`, its controller chooses that as the damage is assigned.
    AssignAsUnblocked { may: bool },
    // fam-conditions (append)
    /// Creatures can't attack a defending player who controls a permanent that passes the
    /// filter, read with that player as "you" (CR 508.1c, 802.3a).
    ///
    /// Of a [`Filter::Player`]: it can't attack such a player, and may attack their planeswalkers and the battles
    /// they protect (CR 508.1b).
    CantAttackIf(Filter),
    // fam-untap
    /// The object's controller may choose not to untap it during their untap step (CR 502.3).
    MayStayTapped,
    // rules of players and of the counter action
    /// The spells can't be countered (CR 101.2, 701.6a).
    CantBeCountered,
    /// The spells can't be countered by spells of any colour in the WUBRG bitmask (CR 101.2, 701.6a).
    CantBeCounteredBySpells(u8),
    /// The permanents, or the seat's opponents, can be the targets of the spells and abilities of the rule's
    /// controller as though they didn't have hexproof (CR 609.4, 702.11b, 702.11c).
    DespiteHexproof,
    /// The "legend rule" doesn't apply to the permanents (CR 704.5j).
    NoLegendRule,
    /// The seat can't play lands (CR 305.2, 101.2): putting one onto the battlefield is no play (305.4).
    CantPlayLands,
    /// The seat's maximum hand size is this much larger, or smaller when negative (CR 402.2).
    HandSizeBy(i8),
    /// The seat's maximum hand size is this number, as it is at each moment (CR 402.2, 613.11).
    HandSizeIs(Value),
    /// The seat doesn't lose the game for having 0 or less life (CR 704.5a, 101.2). It still loses for
    /// any other reason.
    KeepsAtZeroLife,
    /// The object can't be the target of the spells and abilities the filter passes (CR 115.1, 101.2).
    CantBeTargeted(Filter),
    /// Damage that would leave the seat with less life than this leaves it with this much instead (CR
    /// 614.1, 120.3a). Loss and payment of life are not damage.
    DamageFloor(u8),
    /// The seat can't untap more than this many of the permanents during its untap step (CR 502.3).
    UntapLimit(u8, Filter),
    /// The objects can't be regenerated (CR 701.19c).
    CantBeRegenerated,
    /// The event can't happen to the objects, or to the players a static of players names (CR 614.17).
    CantHappen(Happening),
    /// Each object is declared as an attacker, or as a blocker, only together with others (CR 506.5,
    /// 508.1c, 509.1b).
    Company {
        /// Whether it is about blockers and not attackers.
        blocks: bool,
        /// At least so many others that pass `others`.
        least: u8,
        /// At most so many others of any kind.
        most: Option<u8>,
        /// Which others are company; the source is the object itself.
        others: Filter,
    },
    /// Some activated abilities of the objects, or of the sources the filter passes that the players
    /// would activate, can't be activated (CR 101.2, 602.5).
    CantActivateSome(Activated, Filter),
    /// It can't crew Vehicles (CR 702.122d).
    CantCrew,
    /// It can't be returned to pay that part of a beam me up cost (CR 702.196b).
    CantBeamUp,
    /// Its toughness counts for its power as it is tapped for a crew cost, or for a saddle cost
    /// (CR 702.122a, 702.171a).
    CrewsByToughness,
    /// [`Self::CrewsByToughness`] of a saddle cost.
    SaddlesByToughness,
    /// The objects station permanents using their toughness rather than their power (CR 702.184c).
    StationsByToughness,
    /// It can't be enchanted by other Auras, or can't be equipped; what is on it already is illegal
    /// too (CR 101.2, 704.5m, 704.5n).
    CantBeAttached(Attachment),
    /// The spells its controller casts that pass the filter can't be countered this turn (CR 101.2,
    /// 611.2a): all of them, or (`true`) only the next one cast (CR 601.2i). Given by
    /// `Effect::TurnRule`.
    SpellsCantBeCountered(Filter, bool),
    /// The creatures can block an attacker "as though" one evasion ability were not in the way (CR
    /// 509.1b, 609.4). Every other bar on the block stays.
    BlocksDespite(AsThough),
    /// The creatures can't block unless the attacking player is what the filter asks
    /// ([`Filter::Player`]; CR 506.2, 509.1b).
    CantBlockUnless(Filter),
    /// The player may activate loyalty abilities of the permanents that pass the filter more freely
    /// (CR 606.3).
    LoyaltyMay(Loyalty, Filter),
    /// The player chooses which creatures of the other players block, and how (CR 509.1a, 101.1).
    DecidesBlocks,
    /// The player may cast the next spell they cast this turn as though it had flash, if it passes the
    /// filter; the first such spell uses the rule up, at whatever time it is cast (CR 601.3e, 611.2a).
    /// Given by `Effect::TurnRule`.
    NextSpellFlash(Filter),
    /// Unspent mana the player would lose becomes mana of this colour instead, colourless for none
    /// (CR 106.4, 500.5, 614.1a).
    ManaBecomes(Option<crate::filter::Colour>),
    /// The player loses 1 life for each unspent mana they lose (CR 106.4, 119.3).
    ManaCostsLife,
    /// The player gains the life that the ability of rad counters would have them lose (CR 122.1i, 729.1).
    RadiationGainsLife,
    /// The player looks at that many more cards each time they surveil (CR 701.25b).
    SurveilMore(u8),
    /// The player reveals the first card they draw each turn as they draw it (CR 121.2, 701.20a).
    RevealFirstDraw {
        /// Only on each of their own turns.
        own_turn: bool,
        /// They may; without it they do.
        may: bool,
    },
    /// The player attacks with at least one creature each combat if able (CR 508.1d): the controller of the
    /// rule or a planeswalker they control if `you`, or else anybody.
    AttacksWithOne {
        /// Only an attack on the rule's controller or a planeswalker of theirs does.
        you: bool,
    },
    /// The player may plot the top card of their library when it passes the filter (CR 116.2k, 702.170a); with none,
    /// that card has plot, for a cost equal to its mana cost (CR 702.170a, 202.1).
    PlotsTop(Option<Filter>),
    /// While voting the player has one more vote, which they may cast (`true`) or must (CR 701.38d).
    AdditionalVote(bool),
    /// The player can't search a library, their own or another (CR 101.2, 701.23a).
    CantSearch,
    /// A library a player searches is searched by looking only at its top `n` cards (CR 701.23, 614.1a).
    SearchTop(u8),
    /// The player can't become the monarch (CR 101.2, 726.1).
    CantBecomeMonarch,
    /// The spells and abilities that a player controls, those of the filter if there is one, can't cause
    /// the player to do this (CR 101.2, 614.17). What the player pays is caused by what it is paid for.
    CantBeCaused(Act, crate::flow::CausedBy, Option<Filter>),
    /// The damage marked on the permanent isn't removed as a turn is cleaned up (CR 514.2, 120.6).
    DamageStays,
    /// The planeswalker isn't put into its owner's graveyard for having loyalty 0 (CR 306.9, 704.5i).
    KeepsAtZeroLoyalty,
    /// While its power is below 0 the creature assigns combat damage as though it were as far above 0 (CR 510.1a,
    /// 609.4). Its power stays what it is.
    PositivePower,
    /// The spells and abilities of every player can target the permanents as though they had no hexproof (CR 609.4,
    /// 702.11b); [`Rule::DespiteHexproof`] is of one player's.
    DespiteHexproofByAll,
    /// Ward abilities of the permanents don't trigger (CR 101.2, 603.2, 702.21a).
    NoWardTriggers,
    /// Exactly one creature blocks it if able (CR 509.1c).
    MustBeBlockedByExactlyOne,
    /// It can't be blocked unless every creature the defending player controls blocks it (CR 509.1b).
    BlockedOnlyByAll,
    /// The next matching spell the player casts this turn gets these riders and uses the rule up
    /// (CR 601.2i, 611.2a, 608.2n, 614.1a, 614.1c). Given by `Effect::TurnRule`.
    NextSpell {
        /// Which spells the rule covers.
        filter: Filter,
        /// May be cast as though it had flash (CR 601.3e).
        flash: bool,
        /// Can't be countered (CR 101.2).
        uncounterable: bool,
        /// Enters with an additional +1/+1 counter on it (CR 614.1c).
        plus_one: bool,
        /// Only from hand; resolves into its owner's hand instead of graveyard (CR 608.2n, 614.1a).
        from_hand_to_hand: bool,
    },
    /// The seat can't play lands from their hand (CR 305.1, 101.2); lands from other zones stay playable.
    CantPlayLandsFromHand,
    /// An ability of the objects triggers an additional time (CR 603.2d, 611.2b): a rule made by a
    /// continuous effect (a card's `CreateTriggerRule`); printed extra-trigger abilities are
    /// `Ability::TriggersAgain`. A marker rules part (`p` = `gx_core::control::combat::require::TRIGGERS_AGAIN`)
    /// with no view bit and no rule bit.
    TriggersAgain(Box<crate::again::TriggersAgain>),
}

/// What [`Rule::LoyaltyMay`] lifts; every other limit stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Loyalty {
    /// The timing: any time the player could cast an instant.
    AnyTime,
    /// The limit of one a turn for each permanent: two, however many such rules there are.
    Twice,
    /// The timing of equip abilities, not of loyalty abilities (CR 702.6a).
    EquipAnyTime,
    /// The one use there is of each power-up ability: one more (CR 702.193a, 602.5b).
    PowerUpAgain,
    /// The one use there is of each exhaust ability, as though it had not been activated (CR 702.177a, 602.5b).
    ExhaustUnused,
    /// Not of loyalty abilities: every ability with `{T}` or `{Q}` in its cost, as though the permanent had haste
    /// (CR 302.6, 609.4).
    AsThoughHaste,
}

/// What some spells and abilities can't make the player do ([`Rule::CantBeCaused`]).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Act {
    /// Sacrifice the permanents that pass the filter (CR 701.21a).
    Sacrifice(Filter),
    /// Discard cards (CR 701.9a).
    Discard,
    /// Exile the permanents that pass the filter (CR 701.13a).
    Exile(Filter),
}

/// Which attachments [`Rule::CantBeAttached`] keeps off (CR 301.5, 303.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Attachment {
    /// Auras other than the source of the rule.
    Aura,
    /// Equipment.
    Equipment,
}

/// The activated abilities a [`Rule::CantActivateSome`] is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Activated {
    /// All of them, mana abilities too (CR 602.1).
    Every,
    /// All but mana abilities (CR 605.1a).
    NotMana,
    /// Loyalty abilities (CR 606.1).
    Loyalty,
    /// Cycling abilities, typecycling among them (CR 702.29a, 702.29e).
    Cycling,
    /// All but mana abilities and loyalty abilities (CR 605.1a, 606.1).
    NotManaOrLoyalty,
    /// Power-up abilities (CR 702.193a).
    PowerUp,
}

/// An event that a [`Rule::CantHappen`] forbids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Happening {
    /// Counters of the kind are put on it, or of any kind (CR 122.6).
    ReceiveCounters(Option<Counter>),
    /// It becomes untapped (CR 701.26b).
    Untap,
    /// It is turned face up (CR 708.7).
    TurnFaceUp,
    /// It phases in (CR 702.26c).
    PhaseIn,
    /// It becomes suspected (CR 701.60a).
    BecomeSuspected,
    /// It is sacrificed (CR 701.21a).
    Sacrificed,
}

/// Deterministic FNV-1a fold of `x`'s derived [`core::hash::Hash`] into `i32`.
fn hash_of<T: core::hash::Hash>(x: &T) -> i32 {
    struct Bytes(u64);
    impl core::hash::Hasher for Bytes {
        fn finish(&self) -> u64 {
            self.0
        }
        fn write(&mut self, bytes: &[u8]) {
            for &b in bytes {
                self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
            }
        }
    }
    let mut sink = Bytes(0xcbf2_9ce4_8422_2325);
    core::hash::Hash::hash(x, &mut sink);
    (sink.0 ^ (sink.0 >> 32)) as i32
}

/// Two answers in one number: `low` in bit 0, `high` in bit 1.
fn two(high: bool, low: bool) -> i32 {
    i32::from(high) << 1 | i32::from(low)
}

impl Rule {
    /// Pre-consolidation keys for the combat rules so static order and digests stay unchanged.
    fn combat_key(&self) -> Option<(u8, i32, i32, Option<Keyword>)> {
        Some(match self {
            Self::BlockedBy(_) => (7, 0, 0, None),
            Self::MaxBlockers(n) => (10, i32::from(*n), 0, None),
            Self::CantBlockMatching(_) => (20, 0, 0, None),
            Self::MinBlockers(n) => (27, i32::from(*n), 0, None),
            Self::BlockExtra(n) => (29, i32::from(*n), 0, None),
            Self::NoCombatDamage => (30, 0, 0, None),
            Self::DeclareCost { .. } => (4, hash_of(self), 0, None),
            _ => return None,
        })
    }

    /// The rule's part of the order of changes (`crate::statics::key`).
    pub(crate) fn key(&self) -> (u8, i32, i32, Option<Keyword>) {
        if let Some(k) = self.combat_key() {
            return k;
        }
        let (a, b) = match self {
            Self::CantAttack => (0, 0),
            Self::CantBlock => (1, 0),
            Self::CantBeBlocked => (2, 0),
            Self::MustAttack => (5, 0),
            Self::CantUntap => (6, 0),
            Self::NoMaxHandSize => (7, 0),
            Self::ExtraLands(n) => (8, i32::from(*n)),
            Self::Hexproof => (9, 0),
            Self::Shroud
            | Self::PlayerProtection(_)
            | Self::NoWardTriggers
            | Self::TriggersAgain(_) => (9, hash_of(self)),
            Self::MustBeBlockedByAll => (10, 0),
            Self::MustBeBlocked => (11, 0),
            Self::MustBeBlockedByAllMatching(f) => (12, hash_of(f)),
            Self::MustAttackHostController => (13, 0),
            Self::CantAttackYou { what, owner } => (14, what.key() | i32::from(*owner) << 1),
            Self::CantAttackUnless(f) => (15, hash_of(f)),
            Self::AttackNearest => (15, 0),
            Self::Goad => (16, 0),
            Self::IgnoreDefender => (17, 0),
            Self::ToughnessDamage => (18, 0),
            Self::CantActivate => (19, 0),
            Self::CantMakeMana => (19, 1),
            Self::CantActivateSome(..) | Self::CantBeAttached(_) => (19, hash_of(self)),
            Self::CantBeCaused(..) | Self::DespiteHexproofByAll => (19, hash_of(self)),
            Self::MayExert => (20, 0),
            Self::CrewBonus(n) => (21, i32::from(*n)),
            Self::SaddleBonus(n) => (53, i32::from(*n)),
            Self::CantCrew | Self::CantBeamUp | Self::OnlyTheseAttack => (21, hash_of(self)),
            Self::MaxAttackersOnSelf(n) => (22, i32::from(*n)),
            Self::UntapEachOtherStep => (22, 0),
            Self::FlashSpells(f) => (23, hash_of(f)),
            Self::CastFromGraveyard(f) => (24, hash_of(f)),
            Self::MustBlock => (25, 0),
            Self::MustBlockObject(o) => (26, hash_of(o)),
            Self::MustAttackPlayer(p) => (27, hash_of(p)),
            Self::MayEnlist => (28, 0),
            Self::AssignAsUnblocked { may } => (29, i32::from(*may)),
            Self::CantAttackIf(f) => (30, hash_of(f)),
            Self::MayStayTapped => (31, 0),
            Self::CantBeCountered => (32, 0),
            Self::NoLegendRule => (33, 0),
            Self::CantPlayLands => (34, 0),
            Self::CantPlayLandsFromHand => (34, 1),
            Self::HandSizeBy(n) => (35, i32::from(*n)),
            Self::HandSizeIs(_) | Self::AttackDespite { .. } => (35, hash_of(self)),
            Self::CantBeTargeted(_) => (36, 0),
            _ => return self.extra_key(),
        };
        (4, a, b, None)
    }

    /// Second half of [`Self::key`].
    fn extra_key(&self) -> (u8, i32, i32, Option<Keyword>) {
        let (a, b) = match self {
            Self::DespiteHexproof => (59, 0),
            Self::DamageFloor(n) => (37, i32::from(*n)),
            Self::UntapLimit(..) => (38, 0),
            Self::CantBeRegenerated => (39, 0),
            Self::CantHappen(h) => (40, hash_of(h)),
            Self::Company { .. } | Self::MustAttackOneOf(_) => (41, hash_of(self)),
            Self::SpellsCantBeCountered(f, next) => (42, hash_of(&(f, next))),
            Self::BlocksDespite(w) => (43, hash_of(w)),
            Self::CantBlockUnless(f) => (44, hash_of(f)),
            Self::LoyaltyMay(..) | Self::BlockExtraEach(_) => (45, hash_of(self)),
            Self::MustAttackThatCombat => (46, 0),
            Self::DecidesBlocks => (47, 0),
            Self::MustBeBlockedBy(f) => (48, hash_of(f)),
            Self::MustBeBlockedByTwo => (49, 0),
            Self::MustBeBlockedByExactlyOne | Self::BlockedOnlyByAll => (49, hash_of(self)),
            Self::CrewsByToughness => (50, 0),
            Self::SaddlesByToughness => (51, 0),
            Self::StationsByToughness => (66, 0),
            Self::KeepsAtZeroLife => (52, 0),
            Self::NextSpellFlash(_) | Self::NextSpell { .. } => (53, hash_of(self)),
            Self::ManaBecomes(c) => (54, hash_of(c)),
            Self::RadiationGainsLife => (55, 0),
            Self::SurveilMore(n) => (56, i32::from(*n)),
            Self::ManaCostsLife => (61, 0),
            Self::RevealFirstDraw { own_turn, may } => (57, two(*own_turn, *may)),
            Self::AttacksWithOne { you } => (58, i32::from(*you)),
            Self::PlotsTop(f) => (60, hash_of(f)),
            Self::AdditionalVote(may) => (64, i32::from(*may)),
            Self::CantBeCounteredBySpells(m) => (65, i32::from(*m)),
            Self::CantSearch | Self::CantBecomeMonarch | Self::DamageStays => (62, hash_of(self)),
            Self::SearchTop(n) => (63, i32::from(*n)),
            Self::KeepsAtZeroLoyalty | Self::PositivePower => (62, hash_of(self)),
            _ => unreachable!(),
        };
        (4, a, b, None)
    }
}
