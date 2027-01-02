//! `gx-ir::ability`: the typed IR: abilities (CR 113).
//!
//! The ability kinds lowered so far: keywords (CR 702), a spell's ability
//! (CR 113.3a), activated abilities with their costs (CR 113.3b, 602.1),
//! and triggered abilities with their trigger events (CR 113.3c, 603.1). A land's intrinsic mana ability (CR 305.6) is an ordinary
//! activated ability here. A presentation label (an ability word, CR
//! 207.2c) has no rules meaning and is not kept.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::arith::History;
use crate::cost::{Cost, ManaCost};
use crate::effect::Body;
use crate::filter::{Filter, PlayerSet, Zone};
use crate::keyword::Keyword;
pub use crate::shield::{CounterRider, DamageClass, DamageThen, FromThen, RedirectTo};
use crate::value::Cmp;

/// A step or main phase whose beginning a trigger waits for (CR 500.1,
/// 503.1, 513.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Step {
    /// The upkeep step (CR 503).
    Upkeep,
    /// The draw step (CR 504).
    Draw,
    /// The precombat main phase (CR 505).
    PrecombatMain,
    /// The beginning of combat step (CR 507).
    BeginCombat,
    /// The postcombat main phase (CR 505).
    PostcombatMain,
    /// The end step (CR 513).
    End,
    // M1Z-8 (seam M1-combat)
    /// The declare attackers step (CR 508).
    DeclareAttackers,
    /// The end of combat step (CR 511).
    EndCombat,
    // SIGN (gx-a4e7, #7324): appended last.
    /// The untap step (CR 502).
    Untap,
    // fam-periods
    /// The declare blockers step (CR 509).
    DeclareBlockers,
    /// Either main phase (CR 505.1): only a delayed trigger that waits for the next one.
    NextMain,
    // SIGN (gx-b70e, #7927): appended last.
    /// The second main phase of the turn, by count (CR 505.1b).
    SecondMain,
    // given abilities (D-LABEL append)
    /// The cleanup step (CR 514).
    Cleanup,
}

mod trigger_event;
pub use trigger_event::{
    Alone, ObjectDeed, PlayedFrom, PlayerDeed, StickerKind, TriggerEvent, WholeAttack,
};

/// An activation condition (CR 602.5b): the ability may be begun only while
/// it holds.
///
/// Grown only by appending variants (additive IR).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ActCond {
    // M1T-2 (re-land of #1647, D-M4)
    /// The activator controls at least `n` permanents that pass `filter`.
    /// `filter` never names the controller or the zone: the activation leg
    /// adds both.
    Controls {
        /// How many permanents the activator must control.
        n: u8,
        /// What each counted permanent must be.
        filter: Filter,
    },
    // M1R-7
    /// The activator controls at least `n` permanents passing `filter` that
    /// all have the same name (CR 602.5b, 201.2).
    SharedName {
        /// How many permanents of one name.
        n: u8,
        /// What each counted permanent must be.
        filter: Filter,
    },
    // M1L-17
    /// The activator's life total is at least `n` greater than their starting
    /// life total (CR 602.5b, 903.7, 119.1).
    LifeAtLeastAboveStart(u8),
    /// "Activate only during your turn": the activator is the active player
    /// (CR 602.5b, 102.1).
    YourTurn,
    /// The activator has at least `n` cards (exactly `n` when `exact`) in
    /// their own `zone`, a graveyard or a hand: "activate only if seven or
    /// more cards are in your graveyard", "only if you have no cards in hand"
    /// (CR 602.5b, 404.1, 402.1).
    CardsIn {
        /// The activator's zone counted: `Zone::Graveyard` or `Zone::Hand`.
        zone: Zone,
        /// The count.
        n: u8,
        /// The count must equal `n`, not reach it.
        exact: bool,
    },
    /// The ability's own source passes `filter` as the ability is begun:
    /// "activate only if this is a creature", "only if this creature's power
    /// is 4 or greater" (CR 602.5b). `filter` names neither a controller nor
    /// a zone.
    SourceMatches(Filter),
    /// A this-turn tally compared with a constant when the ability is begun:
    /// "activate only if a creature died this turn", "only if you gained life
    /// this turn" (CR 602.5b, 500.4). `who` is the controller's own tally or
    /// every player's sum.
    TurnHistory {
        /// Whose tally is read.
        who: PlayerSet,
        /// Which tally.
        history: History,
        /// How the tally compares with `n`.
        cmp: Cmp,
        /// The constant.
        n: u8,
    },
    // #3947 Max speed (D-LABEL append)
    /// "Max speed — ...": activate only while the activator has max speed
    /// (`speed >= 4`, CR 702.178a, 702.179e, 602.5b).
    MaxSpeed,
    // #3240 Boast (D-LABEL append)
    /// "Boast — ...": activate only if this creature attacked this turn
    /// (CR 702.142a, 602.5b); paired with `once_each_turn` on [`Limits`].
    Boast,
    // #3616 (D-LABEL append)
    /// "Activate only during your upkeep": the activator is the active player
    /// and the step is the upkeep (CR 602.5b, 503.1).
    YourUpkeep,
    // #2366 (D-LABEL append)
    /// "Any type that a permanent passing `filter` could produce": a mana
    /// ability that adds one mana of a fixed type is offered only while some
    /// permanent passing `filter` (its controller named by the filter, as an
    /// opponent's lands or the activator's) has a mana ability that could add
    /// that type, costs, timing and tapped state ignored (CR 106.7, 602.5b).
    /// The compiler gives one ability per type, the type being the one mana
    /// the body adds.
    CouldProduce(Filter),
    // #2729 (D-LABEL append)
    /// The activator's creatures (or other permanents) passing `filter` have a
    /// total power of at least `n`, each power as it is, a negative one
    /// lowering the total (CR 602.5b, 208.1, 107.1b). `filter` names neither a
    /// controller nor a zone.
    TotalPower {
        /// The total power wanted.
        n: u16,
        /// What each summed permanent must be.
        filter: Filter,
    },
    /// The activator controls permanents passing `filter` that show at least
    /// `n` different power values (CR 602.5b, 208.1). `filter` names neither
    /// a controller nor a zone.
    DifferentPowers {
        /// How many different powers.
        n: u8,
        /// What each counted permanent must be.
        filter: Filter,
    },
    /// The activator's permanents passing `filter` have at least `n` counters of a kind among them
    /// (CR 602.5b, 122.1). `filter` names neither a controller nor a zone.
    CountersAmong {
        /// The kind of counter.
        kind: crate::effect::Counter,
        /// How many of them together.
        n: u8,
        /// What each permanent must be.
        filter: Filter,
    },
    /// The activator's graveyard holds at least `n` cards passing `filter`
    /// (CR 602.5b, 404.1). `filter` names neither an owner nor a zone.
    YardWhere {
        /// How many cards.
        n: u8,
        /// What each counted card must be.
        filter: Filter,
    },
    /// Activate only during this combat timing window (CR 506.8, 506.8g; #4924 D-LABEL).
    CombatWindow(crate::casting::CombatWindow),
    // #2729 (D-LABEL append)
    /// "Activate no more than `n` times each turn": the ability, as one
    /// object has it, was activated fewer than `n` times this turn, by anyone
    /// (CR 602.5, 602.5b). Counted on the object, so a change of controller
    /// keeps the count and a new object starts at none (CR 400.7). `n` is 1 to
    /// 8.
    MaxPerTurn(u8),
    // #2729 (D-LABEL append)
    /// "Activate only if enchanted (or equipped) permanent is untapped": the
    /// permanent the source is attached to resolves and is untapped as the
    /// ability is begun (CR 602.5, 303.4b, 701.26a).
    HostUntapped,
    // SIGN: #2729 (D-LABEL append)
    /// "Activate only if an opponent ...": some opponent of the activator
    /// still in the game passes the condition, written as a trigger's or a
    /// spell's opponent condition is (CR 602.5b, 102.2, 800.4a).
    Opponent(crate::flow::Cond),
    // SIGN: #2729 (D-LABEL append)
    /// "Activate only if there are `n` or more [card or permanent] types
    /// among cards in your graveyard" (delirium): the cards of the activator's
    /// own graveyard show at least `n` different types of `prop` among them as
    /// the ability is begun, each type counted once however many cards have it
    /// (CR 602.5b, 205.2a, 110.4, 404.1).
    YardTypes {
        /// `CardTypes` (all card types) or `PermanentTypes` (the six permanent
        /// types, CR 110.4).
        prop: crate::arith::DistinctProp,
        /// How many different types.
        n: u8,
    },
    // SIGN: #2729 (D-LABEL append)
    /// The activator's permanents passing `filter` show at least `n`
    /// different values of `prop` among them as the ability is begun: names
    /// (CR 201.2) or colours (CR 105.2), a nameless or colourless object
    /// adding none (CR 602.5b). `filter` names neither a controller nor a
    /// zone.
    DifferentAmong {
        /// The property counted: `Names` or `Colours`.
        prop: crate::arith::DistinctProp,
        /// How many different values.
        n: u8,
        /// What each counted permanent must be.
        filter: Filter,
    },
    // SIGN: #2729 (D-LABEL append)
    /// The activator's permanents passing `filter` and the cards of their own
    /// graveyard passing it number at least `n` together as the ability is
    /// begun (CR 602.5b, 404.1). `filter` names neither a controller, an owner
    /// nor a zone.
    YardAndBoard {
        /// How many objects, both zones counted.
        n: u8,
        /// What each counted object must be.
        filter: Filter,
    },
    // SIGN: #2729 (D-LABEL append)
    /// Every condition holds as the ability is begun (CR 602.5b): "activate
    /// only during your turn and only if ...".
    AllOf(Vec<ActCond>),
    // SIGN: #2729 (D-LABEL append)
    /// The condition does not hold as the ability is begun (CR 602.5b): "only
    /// if you control no creatures", "only if you have one or fewer cards in
    /// hand".
    Not(Box<ActCond>),
    // SIGN: #2729 (D-LABEL append)
    /// The activator's life total is at least `n` as the ability is begun
    /// (CR 602.5b, 119.1).
    LifeAtLeast(u16),
    // SIGN: #2729 (D-LABEL append)
    /// The activator owns at least `n` cards in exile as the ability is begun
    /// (CR 602.5b, 406.1, 108.3): each exiled card they own counts, face up or
    /// face down, whoever exiled it.
    ExileOwned(u8),
    // SIGN: #2729 (D-LABEL append)
    /// The permanent the source is attached to passes `filter` as the ability
    /// is begun (CR 602.5b, 301.5, 303.4), as a colour asked of an enchanted
    /// creature. Its controller need not be the activator; the
    /// condition never holds while the source is attached to nothing.
    /// `filter` names neither a controller nor a zone.
    HostMatches(Filter),
    // SIGN: #2729 (D-LABEL append)
    /// A per-turn use limit that is a count: [`ActCond::MaxPerTurn`] whose
    /// maximum is the number of the activator's
    /// permanents passing `filter` as the ability is begun (CR 602.5,
    /// 602.5b). `filter` names neither a controller nor a zone.
    MaxPerTurnCount(Filter),
    // fam-records (D-LABEL append)
    /// This turn's count of the events of one kind over the objects `filter` accepts, compared with
    /// a constant when the ability is begun (CR 602.5b, 500.4).
    Watched {
        /// The controller's own count or every player's sum.
        who: PlayerSet,
        /// The kind of event.
        edge: crate::arith::WatchEdge,
        /// What each object counted was.
        filter: Box<Filter>,
        /// How the count compares with `n`.
        cmp: Cmp,
        /// The constant.
        n: u8,
    },
    // fam-powerup (D-LABEL append)
    /// "Power-up — ...": no condition on the activation, but the ability costs less by the
    /// source's own mana cost, type by type, while the source entered this turn (CR 702.193a,
    /// 702.193b); paired with `once` on [`Limits`].
    PowerUp,
    // fam-conditions (D-LABEL append)
    /// Only if the activator has the city's blessing (CR 702.131c, 602.5b).
    CitysBlessing,
    /// Only for a player who does not control the source: "only your opponents may activate this
    /// ability" (CR 602.2, 102.3), with [`Limits::any_player`].
    ByAnOpponent,
    // conditions, appended (D-LABEL append)
    /// At least one of two counts of this turn's events passes (CR 602.5, 500.4), each a
    /// [`ActCond::TurnHistory`] or an [`ActCond::Watched`]: "if you've scried or surveilled this turn".
    Either(Box<ActCond>, Box<ActCond>),
    /// Some player still in the game, the activator among them, passes the count of the cards in a hand or
    /// a graveyard, written as the activator's own ([`ActCond::CardsIn`] or its [`ActCond::Not`]; CR 602.5,
    /// 102.1).
    SomePlayer(Box<ActCond>),
    /// An opponent controls permanents passing `filter`, more than `by` more of them than the activator does
    /// (CR 602.5, 102.2, 109.5). `filter` names neither a controller nor a zone.
    OpponentLeads {
        /// The lead that is not enough.
        by: u8,
        /// What each counted permanent must be.
        filter: Filter,
    },
    /// The activator has completed a dungeon in this game (CR 602.5, 309.7).
    DungeonCompleted,
    /// "One mana of any colour among" the objects passing `filter`: the activator's permanents, the cards
    /// of their graveyard, or the cards in exile linked to the source (CR 105.2, 106.1). The compiler gives one
    /// ability for each colour, offered while it is there, and one that adds nothing while none is (CR
    /// 106.5). `filter` names neither a controller, an owner nor a zone.
    ColourAmong {
        /// The battlefield, a graveyard or exile.
        zone: Zone,
        /// What each object must be.
        filter: Filter,
    },
    /// Only as an instant: when the activator has priority, which nobody has who pays a cost (CR 602.5e,
    /// 605.3a).
    AsInstant,
}

/// Timing limits of an activated ability (CR 602.5).
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Limits {
    /// Only as a sorcery (CR 602.5d).
    pub sorcery: bool,
    /// Only once each turn (CR 602.5b).
    pub once_each_turn: bool,
    /// Only while the condition holds (CR 602.5b; M1T-2, D-M4).
    pub cond: Option<ActCond>,
    /// Any player may activate it, not only its controller; the activator
    /// pays the cost and controls the ability on the stack (CR 602.2, 602.2a,
    /// 113.8).
    pub any_player: bool,
    /// Only once, for the object's life (CR 602.5b, 400.7).
    pub once: bool,
    /// The keyword the ability is printed as, which a trigger may name.
    pub sort: Option<AbilitySort>,
}

/// A sort of activated ability that a trigger or a cost change may name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AbilitySort {
    /// Its cost has a loyalty symbol (CR 606.1); never on [`Limits`], the cost says it.
    Loyalty,
    /// Boast (CR 702.142a).
    Boast,
    /// Exhaust (CR 702.177a).
    Exhaust,
    /// Power-up (CR 702.193a).
    PowerUp,
    /// Outlast (CR 702.107a).
    Outlast,
    /// A mana ability with `{T}` in its cost that made mana, "taps it for mana" (CR 106.12, 106.12a); never on
    /// [`Limits`].
    TappedForMana,
    /// Equip (CR 702.6a); never on [`Limits`], the keyword says it.
    Equip,
    /// Ninjutsu, commander ninjutsu among it (CR 702.49a, 702.49d).
    Ninjutsu,
    /// Plotting a card from a hand, a special action and no ability (CR 116.2k, 702.170a): named by a cost change alone.
    Plot,
    /// Unlocking a door, a special action as well (CR 116.2m, 709.5e): named by a cost change alone.
    Unlock,
    /// It says it can't be copied (CR 101.2, 707.10): on [`Limits`] alone, asked as a copy is made.
    Uncopiable,
}

/// What a player would do that [`Repl::Deed`] replaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Deed {
    /// Get energy counters (CR 107.14, 122.1).
    GetEnergy,
    /// Mill cards (CR 701.17a).
    Mill,
    /// Begin an extra turn (CR 500.7).
    ExtraTurn,
}

/// The number that takes the place of a deed's own (CR 614.1a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Another {
    /// That many times as many.
    Times(u8),
    /// So many more.
    Plus(u8),
    /// None: it doesn't happen (CR 614.6, 614.10).
    None,
}

/// A replacement or prevention effect on the battlefield that is not how a
/// permanent enters (CR 614.1, 614.1a, 615.1).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Repl {
    /// "If you would gain life, you gain that much plus `n` instead": the
    /// event's amount plus `n`, to the same player (CR 614.1a).
    GainLifePlus(u8),
    /// "If an object passing `objects` would be put into a graveyard from the
    /// battlefield, exile it instead and its controller-of-this creates
    /// `token`": the destination becomes exile and the creation is part of
    /// the same modified event (CR 614.1a, 614.6, 111.1), not a trigger.
    DiesExileInstead {
        /// The objects it applies to.
        objects: Filter,
        /// The token made as the object is exiled.
        token: Box<crate::tokens::CreateTokens>,
    },
    /// "If a source passing `sources` would deal damage to an object passing
    /// `objects` or a player in `players`, it deals `factor` times that
    /// damage instead" (CR 614.1a); several apply in the order the affected
    /// player or controller chooses (CR 616.1). M1P-0d.
    DamageMultiply {
        /// The sources whose damage is multiplied.
        sources: Filter,
        /// The objects it applies to as recipients.
        objects: Filter,
        /// The players it applies to as recipients.
        players: PlayerSet,
        /// The multiplier.
        factor: u8,
    },
    /// "Prevent all damage of `kind` that a source passing `sources` would
    /// deal to an object passing `objects` (or a player in `players`)"
    /// (CR 615.1a, 120.2). "To and by this" lowers to two rows. M1P-0d.
    PreventDamage {
        /// The sources whose damage is prevented.
        sources: Filter,
        /// The objects it applies to as recipients.
        objects: Filter,
        /// The players it applies to as recipients, if any.
        players: Option<PlayerSet>,
        /// Combat damage, noncombat damage or both (CR 120.2).
        kind: DamageClass,
    },
    /// What enters is changed: tapped, with more counters, exiled instead (CR 614.1, 614.12).
    Entering(Box<crate::enter::Changed>),
    /// "If an object passing `objects` would be put into a graveyard from
    /// anywhere, put it into `to` instead" (CR 614.1a). M1P-0d.
    ToGraveyardInstead {
        /// The objects it applies to.
        objects: Filter,
        /// Where it goes instead.
        to: crate::effect::Destination,
        /// Not a card discarded to pay for its own cycling: "and it wasn't cycled" (CR 702.29a).
        uncycled: bool,
    },
    /// "If this would be put into a graveyard from anywhere, (reveal it and)
    /// shuffle it into its owner's library instead" (CR 614.1a, 113.6,
    /// 401.3): it functions in every zone. M1P-0d.
    SelfToLibraryShuffled {
        /// It is revealed first (CR 701.20a).
        reveal: bool,
    },
    // RS-701-19b-LOW (D-LABEL append)
    /// "If this would be destroyed, regenerate it": a static regeneration of
    /// the permanent itself, which replaces each of its destructions with no
    /// shield to use up (CR 701.19b, 614.8).
    RegenerateSelf,
    // RS-615-10-IR (D-LABEL append)
    /// "If a source passing `sources` would deal damage of `kind` to an object
    /// passing `objects` (or a player in `players`), prevent `amount` of that
    /// damage": a static prevention of a specific amount, applied separately
    /// to each damage event (CR 615.10, 615.1a).
    PreventDamageAmount {
        /// The sources whose damage is prevented.
        sources: Filter,
        /// The objects it applies to as recipients, if any.
        objects: Option<Filter>,
        /// The players it applies to as recipients, if any.
        players: Option<PlayerSet>,
        /// Combat damage, noncombat damage or both (CR 120.2).
        kind: DamageClass,
        /// How much of each damage event is prevented.
        amount: u8,
    },
    // sb-run16 (D-LABEL append, IR_VERSION 208)
    /// "If an object passing `objects` would die (be put into a graveyard
    /// from the battlefield), put it into `to` instead" (CR 614.1a, 700.4),
    /// with no rider: "if this creature would die, exile it instead".
    DiesInstead {
        /// The objects it applies to.
        objects: Filter,
        /// Where it goes instead.
        to: crate::effect::Destination,
    },
    /// "If you would gain life, you gain `n` times that much life instead":
    /// the event's amount times `n`, to the same player (CR 614.1a, 119.9).
    GainLifeTimes(u8),
    /// Umbra armor (CR 702.89a, 614.1a): "If enchanted permanent would be
    /// destroyed, instead remove all damage marked on it and destroy this
    /// Aura."
    UmbraArmor,
    // #3752 (D-LABEL append)
    /// "If a source passing `sources` would deal damage of `kind` to an object
    /// passing `objects` or a player in `players`, it deals that much damage
    /// plus `amount` instead" (CR 614.1a); several apply in the order the
    /// affected player or controller chooses (CR 616.1).
    DamagePlus {
        /// The sources whose damage is increased.
        sources: Filter,
        /// The objects it applies to as recipients.
        objects: Filter,
        /// The players it applies to as recipients.
        players: PlayerSet,
        /// Combat damage, noncombat damage or both (CR 120.2).
        kind: DamageClass,
        /// How much extra damage is dealt.
        amount: u8,
    },
    // #3479 (D-LABEL append)
    /// "If a source passing `sources` would deal damage of `kind` to an object
    /// passing `objects` or a player in `players`, it deals that damage to
    /// `to` instead": the whole amount takes a new recipient (CR 614.9,
    /// 614.5); a prevention or doubling of the new recipient still applies
    /// to the changed event (CR 616.1f).
    RedirectDamage {
        /// The sources whose damage is redirected.
        sources: Filter,
        /// The objects it applies to as recipients.
        objects: Filter,
        /// The players it applies to as recipients, if any.
        players: Option<PlayerSet>,
        /// Combat damage, noncombat damage or both (CR 120.2).
        kind: DamageClass,
        /// Where the damage goes.
        to: RedirectTo,
    },
    // #2726 (D-LABEL append)
    /// "If damage would be dealt to an object passing `objects`, prevent that
    /// damage" and change the +1/+1 counters on that object (`rider`): one
    /// replacement, so the counters change even when nothing is left to
    /// prevent, and one damage event changes them once (CR 615.1, 615.5,
    /// 615.12, 122.1).
    PreventDamageCounters {
        /// The objects it applies to as recipients.
        objects: Filter,
        /// Combat damage, noncombat damage or both (CR 120.2).
        kind: DamageClass,
        /// What it does to the recipient's counters.
        rider: CounterRider,
    },
    // #2726 (D-LABEL append)
    /// A static change of damage no other variant names (`shield::DamageEdit`).
    DamageEdit(Box<crate::shield::DamageEdit>),
    // SIGN: #4986 energy replacement, appended
    /// "If a player would do that, they do another number of it instead", or none of it
    /// (CR 614.1a): one event however many it is of.
    Deed {
        /// The players whose deed is replaced.
        players: crate::filter::PlayerSet,
        /// What they would do.
        deed: Deed,
        /// What they do instead.
        to: Another,
    },
    // #2394 RS-614-17d (D-LABEL append)
    /// "Cards passing `cards` (in `from`) can't enter the battlefield": a
    /// "can't" effect on an entering object (CR 614.17d, 614.17c), `from`
    /// the zone they come from, or any zone when `None`.
    CantEnter {
        /// What cannot enter.
        cards: Filter,
        /// The zone it must come from; `None` is every zone.
        from: Option<Zone>,
    },
    // #4800 (D-LABEL append; SIGN)
    /// "If one or more tokens would be created under your control, `n` times
    /// that many are created instead": each creation row of the controller
    /// is repeated `n` times, each copy a token of its own (CR 614.1a, 111.1).
    TokensTimes(u8),
    /// The same of tokens created under any player's control.
    AnyTokensTimes(u8),
    /// Tokens an opponent would create are created under the replacement's controller instead
    /// (CR 614.1a, 111.2, 616.1b).
    TokensUnderYou,
    // #4800 (D-LABEL append; SIGN)
    /// "If one or more tokens would be created under your control, those
    /// tokens plus an additional `token` are created instead" (`instead`
    /// false), or "that many `token` are created instead" (`instead` true):
    /// each creation row of the controller gains one more token of this face,
    /// or becomes this face with the same count (CR 614.1a, 111.1).
    TokensChange {
        /// The token the replacement makes (its count is one).
        token: Box<crate::tokens::CreateTokens>,
        /// Whether it takes the place of the tokens the event would create.
        instead: bool,
    },
    // #4800 (D-LABEL append; SIGN)
    /// A [`Repl::TokensTimes`] or [`Repl::TokensChange`] that meets only the
    /// tokens that pass `kind`, under the player who creates them (CR 614.1a,
    /// 111.1, 111.2: the creator owns the token and controls it as it enters).
    /// `that_many` makes a plus change add as many tokens as the event makes
    /// of that kind, not one.
    TokensOf {
        /// The kind of token the replacement is limited to.
        kind: Box<crate::filter::Filter>,
        /// Whether a plus change adds one token for each token the event makes.
        that_many: bool,
        /// The change, a `TokensTimes` or `TokensChange`.
        change: Box<Repl>,
    },
    // #4800 (D-LABEL append; SIGN)
    /// An optional replacement of the tokens the controller creates: one face
    /// for each alternative they may take, as many tokens of it as the event
    /// makes, as the event would happen (CR 614.1a, 616.1); taking none leaves
    /// the event as it was. Each face is a token of count one, as in
    /// [`Repl::TokensChange`].
    TokensMay(Vec<Box<crate::tokens::CreateTokens>>),
    /// An optional replacement of the first tokens the controller creates in a turn: as many copies of
    /// the permanent the source is attached to (CR 614.1a, 616.1, 707.2).
    FirstTokensCopyHost,
    // #4800 (D-LABEL append; SIGN)
    /// "If a token of `kind` would be created under your control, one of each
    /// of these tokens is created instead", for each such token: the first face
    /// takes the place of the token and every other face adds one token for each
    /// the event makes of that kind (CR 614.1a, 111.1, 111.2). Each face is a
    /// token of count one, as in [`Repl::TokensChange`].
    TokensEach {
        /// The kind of token the replacement is limited to.
        kind: Box<crate::filter::Filter>,
        /// The faces, two or more, in the order Oracle gives them.
        tokens: Vec<Box<crate::tokens::CreateTokens>>,
    },
    // #2726 (D-LABEL append)
    /// "If damage would be dealt to you (to this creature), prevent that
    /// damage" and then `then`, by the amount prevented: one replacement, so
    /// `then` follows the prevention at once and is no trigger (CR 615.1,
    /// 615.5). Damage that can't be prevented prevents nothing and does
    /// nothing more (CR 615.12). The recipient is the controller (`you`) or
    /// the permanent the replacement belongs to, from any source.
    PreventDamageThen {
        /// The recipient is the replacement's controller, else this permanent.
        you: bool,
        /// Combat damage, noncombat damage or both (CR 120.2).
        kind: DamageClass,
        /// What the prevention is followed by.
        then: crate::shield::DamageThen,
    },
    // #2726 (D-LABEL append)
    /// "If a source (a spell) you control would deal damage to an opponent,
    /// prevent that damage" and then `then`, by the amount prevented: one
    /// replacement, so `then` follows the prevention at once and is no trigger
    /// (CR 615.1, 615.5). Damage that can't be prevented prevents nothing and
    /// does nothing more (CR 615.12). The recipient is any opponent of the
    /// controller; `sources` is the damage source filter.
    PreventDamageFrom {
        /// The sources whose damage is prevented.
        sources: Filter,
        /// Combat damage, noncombat damage or both (CR 120.2).
        kind: DamageClass,
        /// What the prevention is followed by.
        then: crate::shield::FromThen,
    },
    // #2726 (D-LABEL append)
    /// "During your turn, ..." on a damage prevention: the inner replacement
    /// applies only while its controller is the active player, tested as the
    /// damage would be dealt (CR 614.1, 615.1, 102.1, 500.1). The inner one is a
    /// [`Repl::PreventDamage`] whose recipient is the controller or this
    /// permanent; any other shape keeps its refusal.
    OnYourTurn(Box<Repl>),
    // #5152 (D-LABEL append)
    /// A battlefield replacement gated on a game-state condition tested as the
    /// event would happen (CR 614.1, 615.1, 611.3a): "as long as ..." or
    /// "while ..." around a replacement ability.
    When {
        /// The condition that must hold when the event would occur.
        cond: Box<crate::flow::Cond>,
        /// The gated replacement.
        repl: Box<Repl>,
    },
    /// "If an object passing `objects` would be put into a graveyard from the
    /// battlefield, exile it instead. When you do, create `token`": the
    /// destination becomes exile and the creation is a reflexive triggered
    /// ability the replacement pends, its source the object with the static
    /// ability (CR 603.12, 603.7a, 603.7f).
    DiesExileInsteadReflexive {
        /// The objects it applies to.
        objects: Filter,
        /// The token the reflexive trigger creates.
        token: Box<crate::tokens::CreateTokens>,
    },
    // SIGN (#5771): appended last.
    /// The source, discarded from its owner's hand by a spell or ability a
    /// player `by` (relative to the owner) controls, goes to `to` in place of
    /// the owner's graveyard (CR 614.1a, 701.9a, 113.6). The cleanup discard
    /// and a discard paid as a cost have no such causer (CR 514.1, 118.8).
    SelfDiscardedInstead {
        /// Whose spell or ability causes the discard, relative to the owner.
        by: crate::filter::Relation,
        /// Where the card goes instead.
        to: crate::effect::Destination,
    },
    // SIGN (#6808): appended last.
    /// "`who` can't cast `spells`" (CR 101.2, 601.3): a "can't" rule of a
    /// player that works while its permanent is on the battlefield (CR 113.6,
    /// 611.3a), whichever way the spell would be cast. `who` is relative to
    /// the permanent's controller: that player, their opponents, or everyone.
    CantCast {
        /// The players it binds.
        who: crate::filter::PlayerSet,
        /// The spells they can't cast, as each would be on the stack.
        spells: Filter,
    },
    // #7307 (D-LABEL append)
    /// "If one or more counters would be put on a permanent, another number of
    /// them is put on it instead" (CR 122.6, 614.1a).
    PutCounters(Box<crate::put_counters::PutCounters>),
    // SIGN (gx-a4e7, #7324): appended last.
    /// "`who` skips their `step` step" (CR 614.10): a lasting replacement
    /// effect that functions while its permanent is on the battlefield
    /// (CR 113.6, 611.3a), dropping each matching `StepBegin` event for `who`
    /// (relative to the permanent's controller: that player, their opponents,
    /// or every player).
    SkipStep {
        /// The players whose step is skipped.
        who: crate::filter::PlayerSet,
        /// Which step is skipped (CR 502, 503, 504).
        step: Step,
    },
    /// You skip your combat phases, each of them or only the next one (CR 500.11, 614.10): what an effect gives a
    /// player for a time ([`crate::effect::SeatAbility`]).
    SkipCombat {
        /// Only the next one, which uses it up.
        next: bool,
    },
    /// "If a player would gain life, that player gains none, or loses that much
    /// life, instead" (CR 119.3, 614.1a).
    GainLifeInstead {
        /// The players whose gain is replaced.
        players: crate::filter::PlayerSet,
        /// The player loses that much life; without it nothing happens.
        lose: bool,
    },
    /// "If a player would lose life, they lose `factor` times that much instead"
    /// (CR 119.3, 614.1a). Life paid and life lost to damage are lost too (CR 119.4, 120.3a).
    LoseLifeTimes {
        /// The players whose loss is replaced.
        players: crate::filter::PlayerSet,
        /// The multiplier, from 2.
        factor: u8,
    },
    // fam-replace (appended)
    /// Damage that is replaced, or prevented whole, and what happens then (CR 614.1a, 615.5).
    DamageBody(Box<crate::shield::DamageBody>),
    /// "If a player would draw a card, ... instead" (CR 121.6, 614.1a, 614.11).
    DrawInstead {
        /// The players whose draws are replaced.
        players: crate::filter::PlayerSet,
        /// Not the first card a player draws in each of their own draw steps (CR 504.1).
        later: bool,
        /// What that player does in place of the one draw.
        instead: DrawnInstead,
        /// They may ("you may skip that draw instead", CR 614.10): declined, the card is drawn.
        optional: bool,
    },
    /// A move to a graveyard that goes to exile instead, and what is done with it: "exile it with a
    /// counter on it instead", "exile it instead and you gain life" (CR 614.1a, 614.6). All of it is
    /// one modified event and no trigger.
    MovedThen {
        /// The move, a [`Repl::DiesInstead`] or [`Repl::ToGraveyardInstead`] to exile.
        moved: Box<Repl>,
        /// What is done, in printed order: "that much" is the power of the object that moves (CR 608.2h).
        then: Vec<crate::shield::BodyStep>,
    },
    /// A [`Repl::ToGraveyardInstead`] whose object is revealed first (CR 701.20a).
    Revealed(Box<Repl>),
    /// A card you discard as a spell or ability a player of `by` controls causes it: you may reveal it and put it
    /// on top of your library instead of anywhere else (CR 614.1a, 701.9a, 701.20a).
    MayDiscardOnTop {
        /// Whose spell or ability causes the discard, relative to you.
        by: crate::filter::Relation,
    },
    /// This event does not happen, and you follow these instructions instead (CR 614.6).
    TextInstead(Replaced, Box<crate::effect::Body>),
    /// The permanent goes to exile whatever zone it would go to from the battlefield (CR 614.1a, 614.6).
    LeavesExiled,
    /// A spell that passes goes there instead of to a graveyard as it resolves (CR 608.2n, 614.1a). One that
    /// is countered or has no legal target does not resolve.
    AsResolves(Filter, ResolvesTo),
    /// "If you would roll one or more dice, instead roll that many dice plus one and ignore the
    /// lowest roll" (CR 706.2b, 706.6).
    RollExtraDieLowest,
}

/// Where a spell goes instead of to a graveyard as it resolves ([`Repl::AsResolves`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ResolvesTo {
    /// Exile.
    Exile,
    /// Exile, and it may be cast from there at its controller's next upkeep: the spell has rebound (CR 702.88a).
    Rebound,
}

/// The event in whose place a text is followed ([`Repl::TextInstead`]).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Replaced {
    /// You lose the game (CR 104.3).
    YourLoss,
    /// One of these permanents is destroyed (CR 701.8a). The text names it as [`ObjRef::EventOther`].
    ///
    /// [`ObjRef::EventOther`]: crate::filter::ObjRef::EventOther
    Destroyed(Filter),
    /// You scry (CR 701.22a): "that many" is how many cards.
    YourScry,
    /// One of these permanents explores (CR 701.44a), named as a destroyed one is.
    Explores(Filter),
    /// One of these permanents connives (CR 701.50a), named as a destroyed one is.
    Connives(Filter),
    /// One of these players draws this many cards or more by one instruction (CR 121.2a, 616.1g). The text is that
    /// player's: "that many" is how many cards, and the permanent's controller is named through it.
    Draws(PlayerSet, u8),
}

/// What replaces one draw of a player ([`Repl::DrawInstead`]).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DrawnInstead {
    /// The draw is skipped (CR 614.10).
    Nothing,
    /// They draw this many cards.
    Draw(u8),
    /// They draw this many cards and lose this much life.
    DrawAndLose(u8, u8),
    /// They win the game (CR 104.2b).
    Win,
    // fam-replace (appended)
    /// This is done in its place, a fixed number of it (CR 614.6).
    Step(crate::shield::BodyStep),
    /// The player who would draw follows these instructions: they may ask, look at cards and read
    /// what they did (CR 121.6, 614.11).
    Run(Box<crate::effect::Body>),
}

/// One ability of a face.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Ability {
    /// A keyword (CR 702).
    Keyword(Keyword),
    /// The spell ability of an instant or sorcery (CR 113.3a).
    Spell(Body),
    /// An activated ability (CR 602.1): cost, then effect.
    Activated {
        /// Its cost (CR 602.1a).
        cost: Cost,
        /// Its limits (CR 602.5).
        limits: Limits,
        /// Its targets and effects.
        body: Body,
    },
    /// A triggered ability (CR 603.1): its event, then its effect.
    Triggered {
        /// The event it waits for.
        event: TriggerEvent,
        /// Its targets and effects.
        body: Body,
    },
    /// A static ability (CR 604.1).
    Static(crate::statics::StaticAbility),
    /// A permanent's own replacement effect on how it enters (CR 614.1c;
    /// `crate::enter`).
    Enter(Box<crate::enter::Entry>),
    /// A static ability that changes what spells cost (CR 601.2f;
    /// `crate::costred`).
    CostMod(Box<crate::costred::CostMod>),
    /// An ability that works from a zone other than the battlefield
    /// (CR 702.29; `crate::scoped`).
    Scoped(Box<crate::scoped::Scoped>),
    /// A way to cast a spell (CR 601.2b; `crate::casting`).
    Casting(Box<crate::casting::Casting>),
    /// Prototype alternative mana cost and power/toughness (CR 719.1, 719.2).
    Prototype {
        /// Alternative mana cost in the prototype inset (CR 719.2).
        cost: ManaCost,
        /// Alternative power in the prototype inset (CR 719.2).
        power: i16,
        /// Alternative toughness in the prototype inset (CR 719.2).
        toughness: i16,
    },
    /// A replacement or prevention effect that is not how a permanent enters
    /// (CR 614.1, 615.1; [`Repl`]).
    Replacement(Repl),
    /// The spell can't be countered (CR 101.2): a static ability of the card
    /// on the stack, lowered from the `Scoped` static that names it, and read
    /// by the `COUNTER` op; with a condition, only while it holds, asked as something would counter
    /// the spell (CR 611.3a).
    CantBeCountered(Option<Box<crate::flow::Cond>>),
    /// The spell can't be copied (CR 101.2, 707.10): a static ability of the card on the stack, read by every
    /// op that copies a stack object.
    CantBeCopied,
    /// An ability preceded by anchor word `word`: it functions only while its
    /// object's word choice is `word` (CR 607.2m, 614.12b). The index counts
    /// the words of the face's [`Choose::Word`] from 0.
    ///
    /// [`Choose::Word`]: crate::enter::Choose::Word
    Anchored {
        /// The index of the anchor word in the face's choice.
        word: u8,
        /// The ability the word anchors.
        ability: Box<Ability>,
    },
    // SEAM-LAY-1 (LAY-T1, seam 12-04; D-LAY-1 (a))
    /// A colour indicator (CR 204.2: "an object with a colour indicator is
    /// each colour it denotes"): WUBRG bits, bit 0 white. A characteristic
    /// carried in the abilities list, as [`Ability::Prototype`] carries a cost
    /// and power/toughness; it counts toward a commander's colour identity
    /// (CR 903.4).
    ColourIndicator(u8),
    // SEAM-LAY-1 (LAY-X1, seam 12-04; D-LAY-20 (a))
    /// A leveler or Station counter band (CR 711.2a-b, 722.2a-b;
    /// [`CounterBand`]).
    CounterBand(Box<CounterBand>),
    /// "This enters prepared" (CR 723.3a).
    EntersPrepared,
    // Rules chunk r13 (D-LABEL): a deck-construction ability (CR 113.6n).
    /// "[This card] can be your commander" (CR 903.3a): the card may be a
    /// commander though it is not a legendary creature; `gx-compile::layout`
    /// writes it into the deck check's kinds and nothing in play reads it.
    CanBeCommander,
    // Rules chunk r14 (D-LABEL): CR 603.2d.
    /// An ability that makes another ability trigger an additional time
    /// (CR 603.2d; `crate::again`).
    TriggersAgain(Box<crate::again::TriggersAgain>),
    // Rules chunk r19 (D-LABEL): CR 113.6n, 100.2a.
    /// "A deck can have any number of cards named [this card]" (`None`) or
    /// "up to N cards named [this card]" (`Some(N)`): the card's own limit on
    /// copies of its name in a deck, which `gx-compile::layout` writes into the
    /// deck check's facts; nothing in play reads it.
    DeckCopies(Option<u8>),
}

/// A counter band (CR 711.2a-b, 722.2a-b): while the number of `counter`
/// counters on the object is in `min..=max` (no upper bound when `max` is
/// [`None`]), the object has `abilities`, base power and toughness `pt` (layer
/// 7b) when set, and is a creature when `creature` is set. Used only by
/// [`Ability::CounterBand`] (D-LAY-20).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CounterBand {
    /// The counter kind the band counts.
    pub counter: crate::effect::Counter,
    /// The fewest counters of the band.
    pub min: u8,
    /// The most counters of the band; [`None`] is "or more".
    pub max: Option<u8>,
    /// The base power and toughness the band gives, when it gives one.
    pub pt: Option<(i16, i16)>,
    /// The band makes the object a creature (CR 722.2b: a Spacecraft station band).
    pub creature: bool,
    /// The abilities the object has while in the band.
    pub abilities: Vec<Ability>,
}

/// A delayed triggered ability an effect creates as it resolves, lasting
/// until end of turn unless `next` is set (CR 603.7a, 603.7b: it has a
/// stated duration, so it triggers each time its event occurs this turn
/// unless `once`, or waits for its event's next occurrence with no turn
/// limit when `next` is set). Its source is the creating ability's source
/// and its controller that ability's controller (CR 603.7d, 603.7e). Used
/// only by [`Effect::DelayedTrigger`](crate::effect::Effect::DelayedTrigger).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DelayedTrigger {
    /// The event it waits for.
    pub event: TriggerEvent,
    /// Its own targets and effects (CR 603.7c).
    pub body: crate::effect::Body,
    /// The object of the creating ability the event must name ("when that
    /// creature dies this turn", CR 603.7c): the object, not its
    /// characteristics, so a later change does not matter.
    pub subject: Option<Followed>,
    /// It triggers only the first time its event occurs (CR 603.7b).
    pub once: bool,
    /// The trigger has no turn limit and waits for its event's next
    /// occurrence, as in "at the beginning of your next end step"
    /// (CR 603.7a, 603.7b); `false` keeps the end-of-turn duration.
    pub next: bool,
    /// The creating body's set the trigger holds (`ObjSet::Moved(k)` or
    /// `ObjSet::Created(k)`, CR 603.7c): the objects that effect `k` of the
    /// creating resolution moved or made, kept for this trigger; `None`
    /// holds nothing.
    pub hold: Option<crate::filter::ObjSet>,
    /// The player the trigger keeps (CR 603.7c), read as the creating ability
    /// resolves (CR 608.2h) and named in the body by `PlayerRef::Held`.
    pub player: Option<crate::filter::PlayerRef>,
    /// The number the trigger keeps (CR 603.7c), read as the creating ability resolves
    /// (CR 608.2h) and named in the body by `Expr::EventAmount`.
    pub number: Option<crate::value::Value>,
    /// It lasts for the rest of the game, keeps the card of the source, and is made only the first
    /// time a spell of this name resolves under this controller (CR 702.192a): with `next`, and
    /// with nothing else kept.
    pub first: bool,
    /// The one turn it waits for, where that is not the turn it is made in (CR 603.7a, 603.7b): with
    /// `once` and `next`, and with no number kept.
    pub waits: Option<Waits>,
    /// Its stated end, where that is not the end of the turn it is made in (CR 611.2a, 603.7b):
    /// [`Duration::EndOfCombat`] (CR 511.3) or [`Duration::EndOfYourNextTurn`] (CR 514.2); without `next`,
    /// `first` and `waits`.
    ///
    /// [`Duration::EndOfCombat`]: crate::continuous::Duration::EndOfCombat
    /// [`Duration::EndOfYourNextTurn`]: crate::continuous::Duration::EndOfYourNextTurn
    pub until: Option<crate::continuous::Duration>,
}

/// The object of the creating ability that the event of a delayed trigger is about (CR 603.7c).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Followed {
    /// Its target of this index.
    Target(u8),
    /// The token its effect of this index made; of several, a trigger for each.
    Created(u8),
    /// Each object its effect of this index acted on: a trigger for each.
    Affected(u8),
    /// Its target of this index, as what the damage of the event is dealt to (CR 120.3).
    Damaged(u8),
}

/// The one turn a delayed trigger waits for. When that turn has no such event, or never comes, it does
/// not trigger at all (CR 500.11, 603.7b).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Waits {
    /// The extra turn that the instruction before it added: "at the beginning of that turn's end step"
    /// (CR 500.7).
    ExtraTurn,
    /// The next turn of its controller: "at the beginning of the end step on your next turn".
    YourNextTurn,
    /// The next turn, whoever's it is: "at the beginning of the next turn's upkeep". A step added to
    /// this turn is not in it (CR 500.10).
    NextTurn,
    /// The next turn with such a step of the player it keeps ([`DelayedTrigger::player`]), this turn included:
    /// "at the beginning of their next upkeep".
    TheirStep,
    /// The next turn of the player it keeps: "at the beginning of the end step of that player's next turn".
    TheirNextTurn,
    /// Haunt (CR 702.55c): `Delayed.source` becomes the single live exiled card held in `hold`
    /// (empty `hold` creates no delayed trigger).
    Haunt,
}

impl TriggerEvent {
    /// "This leaves the battlefield", of the ability's own source (CR 603.6c, 610.3).
    pub const fn source_leaves() -> Self {
        Self::Leaves(crate::filter::Filter::SameObject(
            crate::filter::ObjRef::Source,
        ))
    }

    /// Whether "that player" of the event is the player attacked (CR 508.3a, 508.3b, 508.3e): an
    /// attack on a player it names, and not only "a creature attacks", whose player is the
    /// attacker's controller.
    pub fn names_attacked(&self) -> bool {
        use crate::filter::{Filter, Relation};
        let one = |f: &Filter| {
            matches!(
                f,
                Filter::AttackingPlayer(Relation::Opponent)
                    | Filter::AttackingPlayerOrWalker(Relation::Opponent)
            )
        };
        let mine = Filter::AttackingPlayer(Relation::You);
        let at = |f: &Filter| match f {
            Filter::AnyOf(v) => v.iter().all(|f| one(f) || *f == mine),
            f => one(f),
        };
        match self {
            Self::Attacks(Filter::AllOf(v)) => matches!(&v[..], [_, f] if at(f)),
            Self::AttacksPlayer { .. }
            | Self::AttacksAlone(_, Alone::Player)
            | Self::AttacksEnchantedPlayer { .. }
            | Self::AttacksEachDefender { .. } => true,
            _ => false,
        }
    }
}
