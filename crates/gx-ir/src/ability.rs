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
use crate::filter::{Filter, ObjSet, PlayerSet, Zone};
use crate::keyword::Keyword;
pub use crate::shield::{CounterRider, DamageClass, RedirectTo};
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
}

/// The event a triggered ability waits for (CR 603.1, 603.2). Object
/// filters may hold `SameObject(Source)` ("this") or its negation
/// ("another").
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TriggerEvent {
    /// An object moves from zone `from` (any when None) to `to` (CR 603.6a,
    /// 603.6c, 700.4).
    ZoneChange {
        /// The zone it leaves, or any.
        from: Option<Zone>,
        /// The zone it enters.
        to: Zone,
        /// What the object must be.
        objects: Filter,
    },
    /// A permanent leaves the battlefield for any zone (CR 603.6c).
    Leaves(Filter),
    /// A step or phase begins, for the players of a set (CR 500.1).
    Step {
        /// The step.
        step: Step,
        /// Whose step.
        players: PlayerSet,
    },
    /// A creature is declared as an attacker (CR 508.1).
    Attacks(Filter),
    /// A creature is declared as a blocker (CR 509.1).
    Blocks(Filter),
    /// A permanent becomes tapped (CR 701.26a).
    BecomesTapped(Filter),
    /// A player of a set casts a spell (CR 601.2).
    Cast {
        /// Who casts it.
        players: PlayerSet,
        /// What the spell must be.
        spells: Filter,
    },
    /// A player of a set draws a card (CR 121.1).
    Draws(PlayerSet),
    /// A player of a set gains life (CR 119.3).
    GainsLife(PlayerSet),
    /// A player of a set loses life (CR 119.3).
    LosesLife(PlayerSet),
    /// Damage is dealt (CR 603.2, 120.1; `crate::dmgtrig`).
    Damage(Box<crate::dmgtrig::DamageEvent>),
    /// A player discards (CR 701.9; `crate::discard`).
    Discards(Box<crate::discard::Discard>),
    /// One or more simultaneous occurrences of an event trigger once per
    /// batch (CR 603.2c) and carry the matching subjects as the event group.
    Batch(Box<TriggerEvent>),
    /// A creature that passes `attackers` attacks the ability's controller,
    /// or also a planeswalker that player controls when `walkers` (CR
    /// 508.3a: "whenever a creature attacks you or a planeswalker you
    /// control").
    AttacksDefender {
        /// What the attacking creature must be.
        attackers: Filter,
        /// Also a planeswalker the attacked player controls.
        walkers: bool,
    },
    /// The Nth time this turn the inner event occurs, `1` for "the first time
    /// each turn" (CR 603.2): "whenever you draw your second card each turn",
    /// "whenever you gain life for the first time each turn". A count of one
    /// event's own points (life gained) is that gain's amount (CR 119.9).
    NthEachTurn(Box<TriggerEvent>, u8),
    /// One or more counters of `counter` are put on an object of `objects`, by
    /// a player of `by` (any when `None`): "whenever one or more +1/+1
    /// counters are put on this creature, ..." (CR 603.2, 122.1a). A
    /// once-each-turn limit is [`OnceEachTurn`](Self::OnceEachTurn) (CR
    /// 603.2h).
    CountersPut {
        /// What the object must be.
        objects: Filter,
        /// The counter kind.
        counter: crate::effect::Counter,
        /// Who puts them, any when `None`.
        by: Option<PlayerSet>,
    },
    // CHUNK-m1state (M1L-27) (seam M1-IR2)
    /// A state condition (CR 603.8): the state of the objects the filter
    /// names, tested when the state-based action pass runs; `SameObject(Source)`
    /// in the filter names the source's own state.
    State(Filter),
    // #845 Class (seam M1-IR2)
    /// A Class passing `objects` becomes level `level` (CR 717.2a, 603.2):
    /// "when this Class becomes level N". The level-up bar that raises it is
    /// the Class's own activated ability.
    ClassLevel {
        /// The level it reaches, 2 or more.
        level: u8,
        /// What the Class must be (`SameObject(Source)` for "this Class").
        objects: Filter,
    },
    /// A permanent passing `objects` that a player of `by` taps for mana is
    /// tapped for mana — a mana ability with `{T}` in its cost was activated
    /// (CR 106.12a) — and that activation produced at least one `produced`:
    /// "whenever you tap a permanent for `{C}`" (CR 605.1b, 605.4a).
    TappedForMana {
        /// Who taps it, relative to the trigger's controller.
        by: PlayerSet,
        /// What the permanent must be.
        objects: Filter,
        /// A mana type the activation produced at least one of.
        produced: crate::effect::Mana,
    },
    // SEAM-LAY-1 (LAY-S1, seam 12-04)
    /// Chapter ability N of a Saga (CR 715.2a-715.2c): "when one or more lore
    /// counters are put onto this Saga, if the number of lore counters on it was
    /// less than N and became at least N". The value is N, 1 or more;
    /// "{rN1}, {rN2}" is two abilities (715.2c).
    Chapter(u8),
    // SEAM-LAY-1 (LAY-T1, seam 12-04)
    /// "Whenever ~ transforms" (CR 701.27f): an object passing the filter
    /// transforms or converts (701.28a).
    Transforms(Filter),
    // SEAM-LAY-1 (LAY-X1, seam 12-04)
    /// "When you unlock this door" (CR 709.5h): the door is the half whose
    /// face holds the ability.
    UnlocksThisDoor,
    /// "Whenever you fully unlock a Room" (CR 709.5i): a Room passing the
    /// filter becomes fully unlocked.
    FullyUnlocks(Filter),
    /// "Whenever this creature mutates" (CR 702.140d): a mutating creature
    /// spell merges with an object passing the filter.
    Mutates(Filter),
    /// "This ability triggers only once each turn" around the inner event
    /// (CR 603.2h): an occurrence triggers it unless it already triggered
    /// this turn, whatever happened before its source arrived. Not [`NthEachTurn`](Self::NthEachTurn) with `1`, "the
    /// first time each turn", which counts every occurrence this turn.
    OnceEachTurn(Box<TriggerEvent>),
    // M1Z-14 (seam M1Z-14)
    /// A player of `players` declares `min` or more attacking creatures that
    /// pass `attackers` (CR 508.1, 508.3a): "whenever you attack with two or
    /// more creatures", "whenever another player attacks". One declaration
    /// of attackers triggers it once, not once per creature (CR 603.2c); the
    /// attacking player is the event subject.
    AttacksWith {
        /// Who attacks, relative to the trigger's controller.
        players: PlayerSet,
        /// What each counted attacking creature must be.
        attackers: Filter,
        /// The least number of such attackers, 1 or more.
        min: u8,
    },
    /// A spell a player of `players` cast, passing `spells`, is countered
    /// (CR 701.6a). It looks back (CR 603.10e): the spell is tested as it was
    /// on the stack, whatever zone the counter sends it to.
    Countered {
        /// Who cast it, relative to the trigger's controller.
        players: PlayerSet,
        /// What the spell must be.
        spells: Filter,
    },
    // rules-r21 (IR_VERSION 63)
    /// An attacking creature passing the filter becomes blocked (CR 509.3c):
    /// once per combat for that creature at the declaration of blockers,
    /// however many creatures block it (bushido, CR 702.45a).
    BecomesBlocked(Filter),
    // sb-run4 (IR_VERSION 73)
    /// A player of `players` casts a spell passing `spells` that has at least
    /// one target object passing `targets` (CR 601.2, 115.9b): "whenever you
    /// cast a spell that targets this creature" (heroic), "whenever you cast
    /// a spell that targets a creature you control". Its targets are read as
    /// the spell becomes cast (CR 601.2c, 601.2i).
    CastTargeting {
        /// Who casts it.
        players: PlayerSet,
        /// What the spell must be.
        spells: Filter,
        /// What one of its target objects must be.
        targets: Filter,
    },
    /// A permanent passing the filter is turned face up (CR 708.8, 701.40g,
    /// 702.37e): "when this creature is turned face up".
    TurnedFaceUp(Filter),
    // #2991 (D-LABEL, appended)
    /// A player of `players` loses the game (CR 104.3, 603.9): "whenever a
    /// player loses the game", "when you lose the game". It looks back
    /// (CR 603.10f): a permanent the loser owned still hears it.
    PlayerLoses(PlayerSet),
    /// A permanent passing the filter phases out (CR 702.26, 603.10b): "when
    /// this creature phases out". It looks back (CR 603.10b).
    PhasesOut(Filter),
    // #2416 (D-LABEL, appended)
    /// A player of `players` sacrifices a permanent passing `objects` (CR
    /// 701.21a, 603.2): "whenever you sacrifice a creature". The sacrificed
    /// object is gone, so it is tested as it last existed (CR 603.10a).
    Sacrifices {
        /// Who sacrifices, relative to the trigger's controller.
        players: PlayerSet,
        /// What the sacrificed permanent must be.
        objects: Filter,
    },
    // #2368 (D-LABEL, appended)
    /// A permanent passing `objects` becomes the target of a spell or
    /// ability a player of `by` controls (CR 603.2, 115.1, 601.2c): "whenever
    /// a Dragon you control becomes the target of a spell or ability an
    /// opponent controls". One trigger per targeted object (CR 603.2c); the
    /// controller of the targeting spell or ability is the event's player.
    BecomesTarget {
        /// What the targeted permanent must be.
        objects: Filter,
        /// Who controls the targeting spell or ability, relative to the
        /// trigger's controller.
        by: PlayerSet,
    },
    // #2152 (D-LABEL, appended)
    /// An attacking creature passing the filter isn't blocked (CR 508.3f,
    /// 509.1h, 509.3g): "whenever this creature attacks and isn't blocked".
    /// Once per combat at the declaration of blockers, for an attacker no
    /// creature blocks (one that entered attacking included); a blocker that
    /// left combat afterwards does not undo the block.
    AttacksUnblocked(Filter),
    // #4321 (D-LABEL, appended)
    /// A card passing `objects` leaves a graveyard of a player in `players`
    /// (CR 603.10a, 603.2c, 404.1): "whenever one or more creature cards leave
    /// your graveyard". The card is tested as it was in the graveyard, and
    /// whose graveyard it was is its owner (CR 108.3), not who moved it.
    LeavesGraveyard {
        /// Whose graveyard, relative to the trigger's controller.
        players: PlayerSet,
        /// What the card must be.
        objects: Filter,
    },
    // #4403 (D-LABEL, appended)
    /// "Whenever one or more creatures you control attack a player": once for
    /// each player attacked by `min` or more creatures passing `attackers`
    /// (CR 508.3b, 603.2c). Only creatures declared as attacking that player
    /// count: an attacker of a planeswalker or a battle does not (CR 508.1b),
    /// and a creature put onto the battlefield attacking was never declared
    /// (CR 508.4). The attackers' controller is the filter's own relation.
    AttacksPlayer {
        /// What each counted attacking creature must be.
        attackers: Filter,
        /// The least number of such attackers of one player, 1 or more.
        min: u8,
    },
    // CHUNK-m1state (#2120, D-LABEL, appended)
    /// A state condition over a count of permanents (CR 603.8): the objects of
    /// the set, compared with the number, tested when the state-based action
    /// pass runs: "when you control no Islands" is `(set, Eq, 0)`.
    StateCount(Box<ObjSet>, Cmp, i32),
    // #3476 (D-LABEL, appended)
    /// A player of the set commits a crime (CR 700.13, 603.2): "whenever you
    /// commit a crime". One occurrence however many targets qualify.
    CommitsCrime(PlayerSet),
    // #3495 (D-LABEL, appended)
    /// A dungeon room's ability (CR 309.4): it triggers as its venturer's marker
    /// moves into the room, and is no event of the game's own. `leads_to` names
    /// the rooms its arrows reach (CR 309.2a); a dungeon face lists its rooms
    /// top down, each as a `Triggered` ability with this event.
    Room {
        /// The room's name, which `leads_to` of the rooms above it uses.
        name: String,
        /// The rooms its arrows lead to, by name.
        leads_to: Vec<String>,
    },
    // #4584 (D-LABEL, appended)
    /// A creature passing the filter attacks alone (CR 506.5, 603.2): it is the
    /// only creature declared as an attacker in that declaration. A creature
    /// put onto the battlefield attacking was never declared (CR 508.4): it
    /// neither ends "alone" nor is alone. Tested once, as attackers are
    /// declared; one that leaves afterwards undoes nothing.
    AttacksAlone(Filter),
    // #4768 (D-LABEL, appended)
    /// A player of a set puts a copy of a spell on the stack (CR 707.10, 603.2):
    /// the set is who controls the copy, the filter what the copy must be. A copy
    /// is never cast, so a cast event does not hear it; a copied ability is no
    /// spell and is not heard. Each copy is its own occurrence (CR 603.2c).
    Copies {
        /// Who controls the copy.
        players: PlayerSet,
        /// What the copied spell must be.
        spells: Filter,
    },
    /// [`Self::Cast`] of an ability a permanent gives to spells: the spell is its source.
    CastGiven { players: PlayerSet, spells: Filter },
    // #4986 (D-LABEL, appended)
    /// A player of the set gets energy (CR 107.14, 122.1, 603.2): "whenever you
    /// get {E}". The counters one instruction gives are one occurrence, and its
    /// amount is what the ability reads as the amount of the event.
    GetsEnergy(PlayerSet),
    // #2378 (D-LABEL, appended)
    /// The game changes from day to night or from night to day (CR 732.1,
    /// 603.2): "whenever day becomes night or night becomes day". Becoming day
    /// or night from neither is no change of that kind, so it is not heard.
    DayNightChanges,
}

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
    /// The activator's graveyard holds at least `n` cards passing `filter`
    /// (CR 602.5b, 404.1). `filter` names neither an owner nor a zone.
    YardWhere {
        /// How many cards.
        n: u8,
        /// What each counted card must be.
        filter: Filter,
    },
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
}

/// A replacement or prevention effect on the battlefield that is not how a
/// permanent enters (CR 614.1, 614.1a, 615.1).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Repl {
    /// "Prevent all combat damage that would be dealt to this permanent":
    /// combat damage only, recipient the source, the whole amount (CR 615.1,
    /// 510.2).
    PreventCombatDamageToSelf,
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
    /// "Objects passing the filter enter tapped": another object's entering
    /// is modified (CR 614.1c, 614.12). M1P-0d.
    EntersTapped(Filter),
    /// "If an object passing `objects` would be put into a graveyard from
    /// anywhere, put it into `to` instead" (CR 614.1a). M1P-0d.
    ToGraveyardInstead {
        /// The objects it applies to.
        objects: Filter,
        /// Where it goes instead.
        to: crate::effect::Destination,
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
    /// by the `COUNTER` op.
    CantBeCountered,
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
    /// The creating ability's target the event must name ("when that
    /// creature dies this turn", CR 603.7c), as its target index; the
    /// object, not its characteristics, so a later change does not matter.
    pub subject: Option<u8>,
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
}
