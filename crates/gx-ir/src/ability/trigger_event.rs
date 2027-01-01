//! `gx-ir::ability::trigger_event`: the event a triggered ability waits for (CR 603.1, 603.2),
//! moved out of `ability.rs` unchanged for the 750-line cap (D-CAP-MOVES).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

#[allow(unused_imports)]
use super::*;

/// Which other declared attackers end "attacks alone" ([`TriggerEvent::AttacksAlone`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Alone {
    /// Any other (CR 506.5).
    Combat,
    /// One declared as attacking the same player: "attacks a player alone". Attackers of other
    /// players, of a planeswalker and of a battle don't count, and an attack on one of those is no
    /// such attack (CR 508.1b; ruling of 2026-08-21).
    Player,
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
    /// Around a permanent's own event, [`BecomesTapped`](Self::BecomesTapped), it counts each permanent's own.
    NthEachTurn(Box<TriggerEvent>, u8),
    /// One or more counters of `counter` are put on an object of `objects`, by
    /// a player of `by` (any when `None`): "whenever one or more +1/+1
    /// counters are put on this creature, ..." (CR 603.2, 122.1a). A
    /// once-each-turn limit is [`OnceEachTurn`](Self::OnceEachTurn) (CR
    /// 603.2h).
    CountersPut {
        /// What the object must be.
        objects: Filter,
        /// The counter kind, any when `None`: counters of several kinds put on one object at
        /// once are one occurrence.
        counter: Option<crate::effect::Counter>,
        /// Who puts them, any when `None`.
        by: Option<PlayerSet>,
    },
    // CHUNK-m1state (M1L-27) (seam M1-IR2)
    /// A state of the game (CR 603.8): whatever a condition can ask, "when you control no Islands",
    /// "when you have 10 or less life", tested after each batch of events. An intervening "if" of the
    /// ability is the body's own ([`crate::effect::Effect::Intervening`]).
    State(Box<crate::flow::Cond>),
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
    /// ability passing `of` that a player of `by` controls (CR 603.2, 115.1, 601.2c): "whenever
    /// a Dragon you control becomes the target of a spell or ability an
    /// opponent controls". One trigger per targeted object (CR 603.2c); the
    /// controller of the targeting spell or ability is the event's player.
    BecomesTarget {
        /// What the targeted permanent must be.
        objects: Filter,
        /// Who controls the targeting spell or ability, relative to the
        /// trigger's controller.
        by: PlayerSet,
        /// What the targeting object itself must be: "of a spell", "of an Aura
        /// spell"; [`Filter::Any`] for a spell or ability.
        of: Filter,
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
    /// A player of the set commits a crime (CR 700.13, 603.2): "whenever you
    /// commit a crime". One occurrence however many targets qualify.
    CommitsCrime(PlayerSet),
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
    /// A creature passing the filter attacks alone (CR 506.5, 603.2): it is the
    /// only creature declared as an attacker in that declaration. A creature
    /// put onto the battlefield attacking was never declared (CR 508.4): it
    /// neither ends "alone" nor is alone. Tested once, as attackers are
    /// declared; one that leaves afterwards undoes nothing. [`Alone`] says among whom.
    AttacksAlone(Filter, Alone),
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
    /// A player of the set gets energy (CR 107.14, 122.1, 603.2): the counters one
    /// instruction gives are one occurrence, its amount the amount of the event.
    GetsEnergy(PlayerSet),
    /// "Whenever day becomes night or night becomes day" (CR 732.1, 603.2):
    /// becoming day or night from neither is no such change and is not heard.
    DayNightChanges,
    // #4923 (D-LABEL, appended)
    /// Control of `objects` changes from `from` to `to` (CR 603.10d).
    ControlChange {
        from: PlayerSet,
        to: PlayerSet,
        objects: Filter,
    },
    /// A permanent passing the filter becomes monstrous (CR 701.37a, 603.2):
    /// "when this creature becomes monstrous".
    BecomesMonstrous(Filter),
    /// A permanent passing the filter connives (CR 701.50f, 603.2): "whenever a
    /// creature you control connives". Reads last known information when the
    /// permanent left the battlefield before conniving (CR 701.50b).
    Connives(Filter),
    // #4658 (D-LABEL, appended)
    /// A player of `players` creates a token passing `objects` (CR 111.2,
    /// 603.2): matched on `Cause::Create` rows for the creator. A copy of a
    /// permanent spell that becomes a token on resolution is not created
    /// (CR 608.3f, 707.10f).
    CreatesToken {
        /// Who creates it, relative to the trigger's controller.
        players: PlayerSet,
        /// What the created token must be.
        objects: Filter,
    },
    // #5229 (D-LABEL, appended)
    /// [`Self::CastTargeting`] for a spell with exactly one target, a single
    /// object passing `targets` (CR 115.9c, 601.2c, 707.10d): "whenever you cast
    /// a spell that targets only a single creature you control". A spell that
    /// names the same object for each of its targets has one target; two
    /// different targets, a player target or none do not pass.
    CastTargetingOnly {
        /// Who casts it.
        players: PlayerSet,
        /// What the spell must be.
        spells: Filter,
        /// What its one target object must be.
        targets: Filter,
    },
    // #2394 (D-LABEL, appended)
    /// Linked trigger for the face's own optional attack exert static ability
    /// (CR 701.43d, 607.2h): fires only when exerted through that static.
    ExertedAsAttacks,
    /// A player of `players` exerts a permanent passing `objects` (CR 701.43,
    /// 603.2).
    Exerts {
        /// Who exerts the permanent.
        players: PlayerSet,
        /// What the exerted permanent must be.
        objects: Filter,
    },
    // SIGN: #5159 list 096 PR b (D-LABEL append)
    /// A creature passing the filter fights (CR 701.14a, 603.2): "whenever a
    /// creature you control fights". Each of the two creatures of a fight is
    /// its own occurrence; a creature that fights itself is one (CR 701.14c).
    Fights(Filter),
    /// A creature passing the filter becomes blocked by a creature, once per
    /// blocker (CR 509.3d): "whenever this creature becomes blocked by a
    /// creature". The filter reads the blocked attacker, not the blocker.
    BecomesBlockedBy(Filter),
    // SIGN: #5159 deck 117 (appended)
    /// A Vehicle passing the filter becomes crewed (CR 702.122e, 603.2): a crew
    /// ability of it resolves.
    Crewed(Filter),
    /// A creature passing the filter blocks a creature, and the body's "that
    /// creature" is the attacker it blocks, not the blocker (CR 509.3a,
    /// 603.2): `Blocks` for a body that names the pair's other creature.
    BlocksAttacker(Filter),
    // SIGN: #2394 (D-LABEL append)
    /// A block pair whose other creature must pass the filter (CR 509.3a,
    /// 509.3d, 603.2): "whenever this creature blocks or becomes blocked by
    /// a white creature". The inner event is `Blocks`, `BlocksAttacker` or
    /// `BecomesBlockedBy`; the filter reads the creature of the pair that the
    /// inner event's own filter does not.
    PairOther(Box<TriggerEvent>, Filter),
    // #4403 part 2 (D-LABEL append)
    /// "Whenever one or more creatures attack one of your opponents or a
    /// planeswalker they control": once for each player the declaration
    /// attacks, a planeswalker's controller included when `walkers`, with
    /// `min` or more attackers passing `attackers` against that player
    /// (CR 508.3b, 603.2c). Only the defenders in `players` and their planeswalkers
    /// are heard. A battle is never a defender here (CR 310.9d), and
    /// a creature put onto the battlefield attacking was never declared (CR
    /// 508.4). `AttacksPlayer` is this with neither flag.
    AttacksEachDefender {
        /// What each counted attacking creature must be.
        attackers: Filter,
        /// The least number of such attackers of one player, 1 or more.
        min: u8,
        /// Which players count as defenders: all, your opponents, or you.
        players: PlayerSet,
        /// A planeswalker's controller is attacked when it is.
        walkers: bool,
    }, // SIGN: #4969 part 1 (D-LABEL append)
    /// A removal of counters of `counter` from an object passing `objects`
    /// leaves it with none of that kind (CR 603.2, 122.1, 702.63a): "when the
    /// last time counter is removed from this permanent". It fires once for the
    /// removal that empties the kind, whatever removed it, and never when the
    /// object leaves the battlefield still holding counters.
    LastCounterRemoved {
        /// What the object must be.
        objects: Filter,
        /// The counter kind that ran out.
        counter: crate::effect::Counter,
    },
    // SIGN: #3501 (D-LABEL append)
    /// A player of the set expends `n` (CR 700.14, 603.2): the mana they have
    /// spent to cast spells this turn reaches `n`. One occurrence however much
    /// mana the payment holds; a payment that passes two thresholds is heard
    /// by both.
    Expends {
        /// Who spends the mana.
        players: PlayerSet,
        /// The total that triggers, 1 or more.
        n: u8,
    },
    // SIGN: #4971 (D-LABEL append)
    /// A player of the set faces a dilemma (CR 700.17, 603.2): they choose one
    /// or more modes for a spell or ability. One occurrence per choice; the
    /// chooser is the seat, which is not always the controller (CR 700.2e).
    FacesDilemma(PlayerSet),
    // SIGN: #3023 (D-LABEL append)
    /// A permanent passing the filter phases in (CR 702.26a, 702.26c, 603.10):
    /// "when this creature phases in". Does not look back in time: objects that
    /// exist immediately after the event are checked (CR 603.10).
    PhasesIn(Filter),
    // SIGN: #3247 (D-LABEL append)
    /// "Whenever one or more creatures attack enchanted player": once for each
    /// declaration that attacks the player the source Aura is attached to with
    /// `min` or more attackers passing `attackers` (CR 508.3b, 603.2c, 303.4,
    /// 701.3a). An attack on a planeswalker or a battle never counts (CR 508.1b),
    /// nor one on another player; the controller of the attackers is not
    /// restricted (the filter's own relation says whose).
    AttacksEnchantedPlayer {
        /// What each counted attacking creature must be.
        attackers: Filter,
        /// The least number of such attackers, 1 or more.
        min: u8,
    },
    // SIGN: #3247 (D-LABEL append)
    /// "Whenever a creature attacks enchanted player": once for each creature
    /// passing `attackers` that attacks the player the source Aura is attached
    /// to (CR 508.3a, 508.1b, 303.4, 701.3a). An attack on a planeswalker or a
    /// battle never counts (CR 508.1b); the attacker's controller is not
    /// restricted. The body's "it" is that creature.
    AttacksEnchanted {
        /// What the attacking creature must be.
        attackers: Filter,
    },
    // SIGN: #2394 (D-LABEL append)
    /// A player of the set scries (CR 701.22d, 603.2): once the scry is done,
    /// also when the library held no card; a scry of 0 is none (CR 701.22b).
    Scries(PlayerSet),
    // SIGN: #2394 (D-LABEL append)
    /// A player of the set surveils (CR 701.25d, 603.2): as [`Self::Scries`];
    /// a surveil of 0 is none (CR 701.25c).
    Surveils(PlayerSet),
    // SIGN: #2394 (D-LABEL append)
    /// A permanent passing the filter explores (CR 701.44b, 701.44c, 603.2):
    /// once the explore is done, also when nothing could be revealed, and by
    /// its last known information when it has left the battlefield.
    Explores(Filter),
    // SIGN: gx-d99c #2898 PR 2 (D-LABEL append)
    /// Counters of `counter` (any kind when `None`) are removed from an object
    /// passing `objects`, by a player of `by` (any player, or none, when
    /// `None`): "whenever a time counter is removed from this card", "whenever
    /// you remove ..." (CR 603.2, 122.6, 602.2b). A removal no player makes
    /// (damage, a state-based action) is never "by" anyone. With `each`, every
    /// counter removed is an occurrence (CR 603.2c); without it, one removal
    /// of one or more counters from one object is one.
    CountersRemoved {
        /// What the object must be.
        objects: Filter,
        /// The counter kind, any when `None`.
        counter: Option<crate::effect::Counter>,
        /// Who removes them, any or none when `None`.
        by: Option<PlayerSet>,
        /// Whether each counter is an occurrence of its own.
        each: bool,
    },
    // #6647 (D-LABEL, appended)
    /// A player of `players` discards a card passing `cards` (CR 701.9a,
    /// 603.2): "whenever an opponent discards a card". With `cycled`, only a
    /// card discarded to pay a cycling cost (CR 702.29c): "when you cycle
    /// this card"; without it a cycled card, being discarded, is heard once
    /// (CR 702.29d). The card is read where the discard put it (CR 701.9c).
    Discarded {
        /// Who discards, relative to the trigger's controller.
        players: PlayerSet,
        /// What the discarded card must be.
        cards: Filter,
        /// Only a card that was cycled.
        cycled: bool,
        /// In a [`Self::Batch`]: "a player discards one or more cards", once for each player who
        /// does (CR 603.2c), not once for them all.
        by_player: bool,
    },
    // SIGN: gx-4e1d exploit (D-LABEL, appended)
    /// A creature passing the filter exploits a creature (CR 702.110b, 603.2):
    /// the controller of its exploit ability sacrifices a creature as that
    /// ability resolves. The filter reads the creature with exploit as it was
    /// right before, for it may be the one sacrificed. "Exploits a nontoken
    /// creature" is [`Self::PairOther`] of this and the filter of the sacrificed
    /// creature.
    Exploits(Filter),
    // #7503 (D-LABEL, appended)
    /// A counter is put on an object: as [`Self::CountersPut`], which hears one
    /// or more as one occurrence, but every counter put is an occurrence of its
    /// own (CR 603.2c, 122.6).
    EachCounterPut {
        /// What the object must be.
        objects: Filter,
        /// The counter kind.
        counter: crate::effect::Counter,
        /// Who puts them, any when `None`.
        by: Option<PlayerSet>,
    },
    // SIGN: gx-d99c (D-LABEL, appended)
    /// A permanent becomes untapped (CR 701.26b).
    BecomesUntapped(Filter),
    // fam-events
    /// The source and at least `min - 1` other creatures attack: the source
    /// is declared and at least `min` declared attackers pass `attackers`, the
    /// source counted unless the filter leaves it out (CR 508.3a, 603.2c).
    AttacksTogether {
        /// The source, or the creature it is attached to.
        this: Filter,
        /// What each counted attacker must be; the source passes by it.
        attackers: Filter,
        /// The least number of such attackers.
        min: u8,
    },
    // fam-records
    /// Each time this turn the inner event occurs from the Nth on, `2` for "each spell
    /// other than your first each turn" (CR 603.2). An appended variant beside
    /// [`NthEachTurn`](Self::NthEachTurn), which hears the Nth alone.
    FromNthEachTurn(Box<TriggerEvent>, u8),
    // SIGN: gx-d99c (D-LABEL, appended)
    /// A player plays a land (CR 305.1, 603.2): the special action, whatever zone the card is played
    /// from; a land an effect puts onto the battlefield is not played (CR 305.4).
    PlaysLand {
        /// Who plays it, whoever owns the card.
        players: PlayerSet,
        /// What the land must be, as it entered.
        objects: Filter,
        /// Out of which zone; "from anywhere other than your hand" is any but that player's own hand.
        from: PlayedFrom,
    },
    // fam-counters
    /// The Nth counter of a kind is put on an object (CR 122.7, 603.2): "when the fourth plan
    /// counter is put on this enchantment". It occurs when a placement takes the object's
    /// number of counters of the kind from below N to N or more, so once however many are put,
    /// and again after enough of them were taken off.
    NthCounterPut {
        /// What the object must be.
        objects: Filter,
        /// The counter kind.
        counter: crate::effect::Counter,
        /// N, 1 or more.
        nth: u8,
    },
    // fam-events
    /// A player taps an untapped permanent (CR 701.26a, 603.2): by the effect of a spell or an
    /// ability they control, or their own permanent for a cost or an attack.
    /// [`BecomesTapped`](Self::BecomesTapped) hears the same event whoever tapped it.
    Taps {
        /// Who taps it, whoever controls the permanent.
        players: PlayerSet,
        /// What the permanent must be.
        objects: Filter,
    },
    /// A permanent leaves the battlefield without dying: for any zone but a graveyard (CR 603.6c,
    /// 700.4).
    LeavesAlive(Filter),
    /// A player turns a permanent face up (CR 701.40b, 708.7): by the special action, or by the effect of a
    /// spell or an ability they control. [`TurnedFaceUp`](Self::TurnedFaceUp) hears the same event whoever
    /// did it.
    TurnsFaceUp {
        /// Who turns it, whoever controls the permanent.
        players: PlayerSet,
        /// What the permanent must be, face up.
        objects: Filter,
    },
    /// A card becomes plotted (CR 702.170a, 702.170d).
    BecomesPlotted(Filter),
    /// No event: what a player may do with this card in their opening hand once every player has
    /// kept (CR 103.6). `reveal`: the card is revealed and the body happens at once (CR 103.6b); else
    /// the game begins with it on the battlefield and the body is empty (CR 103.6a). Not a triggered
    /// ability: the row is only where the program keeps it, as for [`TriggerEvent::Room`].
    OpeningHand {
        /// Whether the card is revealed.
        reveal: bool,
    },
    /// A player mills a card (CR 701.17a, 603.2), each card an occurrence of its own; a card an effect
    /// puts into a graveyard from a library in any other way is not milled. The card is read where the
    /// mill put it (CR 701.17c).
    Mills {
        /// Whose library the card is milled from.
        players: PlayerSet,
        /// What the milled card must be.
        cards: Filter,
        /// In a [`Self::Batch`]: "a player mills one or more cards", once for each player who does.
        by_player: bool,
    },
    /// A player of `players` becomes the target of a spell or ability passing `of` (CR 603.2, 115.1), once
    /// for each such player a spell or ability targets. The body's one object is that spell or ability, and
    /// the event's player the one who controls it.
    PlayerBecomesTarget {
        /// Who must be targeted, relative to the trigger's controller.
        players: PlayerSet,
        /// What the spell or ability must be.
        of: Filter,
    },
    /// A player of `players` activates an ability (CR 602.2), heard once its costs are paid, and one that is
    /// no mana ability (CR 605.1a) unless `mana`. The body's one object is that ability and the event's player who activated it.
    Activated {
        /// Who activates it, relative to the trigger's controller.
        players: PlayerSet,
        /// What the ability's source must be, as it is or as it last existed (CR 113.7a).
        source: Filter,
        /// Only an ability of this sort.
        sort: Option<super::AbilitySort>,
        /// A mana ability too.
        mana: bool,
        /// What the ability must target (CR 115.9b), a [`Filter::HasTargetMatching`] or that and a player.
        targets: Option<Filter>,
    },
    /// A player of the set does `deed` (CR 603.2), an occurrence of its own each time. No object.
    Does(PlayerDeed, PlayerSet),
    /// The Nth time in a turn that the inner event occurs, whoever does it (CR 603.2): "whenever the
    /// first noncreature spell of a turn is cast". One count for all players, where
    /// [`NthEachTurn`](Self::NthEachTurn) keeps one for each.
    NthOfTurn(Box<TriggerEvent>, u8),
    /// An object becomes attached to a permanent (CR 701.3a): moved onto it, or as it enters (CR 303.4f, 608.3c).
    BecomesAttached {
        /// What the attached object must be.
        objects: Filter,
        /// What the permanent must be; the body names it [`ObjRef::EventOther`](crate::filter::ObjRef).
        hosts: Filter,
    },
    /// An object ceases to be attached to a permanent (CR 701.3d, 603.10c): it is moved to another, one of the two
    /// leaves the battlefield, or an effect takes it off.
    BecomesUnattached(Filter),
    /// A declaration of attackers as a whole, once (CR 508.1, 508.3a, 603.2c): "whenever you attack with exactly two
    /// creatures", "whenever all creatures you control attack". An attacker put onto the battlefield
    /// attacking was never declared (CR 508.4).
    AttacksWhole {
        /// What each counted creature must be, whose it is included.
        attackers: Filter,
        /// What the count must be.
        test: WholeAttack,
    },
    /// An object becomes renowned (CR 702.112b).
    BecomesRenowned(Filter),
    /// A creature evolves (CR 702.100b).
    Evolves(Filter),
    /// A creature does `deed` to another object (CR 603.2), an occurrence of its own for each creature.
    ActsOn {
        /// What it does.
        deed: ObjectDeed,
        /// What the creature must be.
        objects: Filter,
        /// What the other object must be; the body names it [`ObjRef::EventOther`](crate::filter::ObjRef).
        others: Filter,
    },
    /// An Attraction is visited (CR 701.52a, 702.159a): one of its lit-up numbers was the result as its controller
    /// rolled to visit; the event's amount is that number.
    Visited(Filter),
    /// A player puts a sticker on an object they own (CR 123.3, 123.3b). The event's amount is the kind of sticker:
    /// 0 a name, 1 art, 2 an ability, 3 a power and toughness.
    Stickered {
        /// The kind it must be, `None` for any.
        kind: Option<StickerKind>,
        /// What the object must be, whose it is included.
        on: Filter,
    },
    /// A permanent that is not saddled becomes so (CR 702.171b), the first time each turn: it stays saddled until the
    /// turn ends.
    BecomesSaddled(Filter),
    /// "This ability triggers only once" around the inner event (CR 603.2h): an occurrence triggers it unless it has
    /// triggered since its source became the object it is.
    OnceEver(Box<TriggerEvent>),
}

/// A kind of sticker (CR 123.1) that a trigger of [`TriggerEvent::Stickered`] hears.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StickerKind {
    /// A name sticker.
    Name,
    /// An art sticker.
    Art,
    /// An ability sticker.
    Ability,
}

/// What a creature does to another object that a trigger of [`TriggerEvent::ActsOn`] hears.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ObjectDeed {
    /// It crews a Vehicle: it is tapped for the cost of its crew ability (CR 702.122b).
    Crews,
    /// It saddles a permanent: it is tapped for the cost of its saddle ability (CR 702.171c).
    Saddles,
    /// It enlists a creature: that one is tapped for its enlist cost (CR 702.154c).
    Enlists,
    /// It has its controller reveal a card as they draw it ([`Rule::RevealFirstDraw`](crate::rule::Rule), CR
    /// 607.2d).
    RevealsDrawn,
    /// Its controller uses its [`Change::PlayLimited`](crate::change::Change) (CR 603.12); the other object is the
    /// card played or cast.
    LendsPlay,
}

/// What a player does or has happen to them that a trigger of [`TriggerEvent::Does`] hears.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PlayerDeed {
    /// The Ring tempts them (CR 701.54d).
    RingTempts,
    /// They proliferate (CR 701.34a), also when they choose nothing.
    Proliferates,
    /// They complete a dungeon (CR 309.7).
    CompletesDungeon,
    /// They shuffle their library (CR 701.24a), also one of no card or one card (CR 701.24e).
    Shuffles,
    /// They win a coin flip (CR 705.2): one that they called, or that an effect says they win (CR 705.3).
    WinsFlip,
    /// They roll one or more dice (CR 706.1), once for each instruction to roll; the event's amount is the
    /// highest result.
    RollsDice,
    /// They search their own library (CR 701.23a), whatever they find.
    SearchesLibrary,
    /// They discover (CR 701.57b); the event's amount is the number.
    Discovers,
    /// They investigate (CR 701.16a), once for each time.
    Investigates,
    /// They win a clash, with their own effect or another player's (CR 701.30d).
    WinsClash,
    /// They give a gift (CR 702.174c).
    GivesGift,
    /// They choose a creature as their Ring-bearer (CR 701.54a).
    ChoosesRingBearer,
    /// They become the monarch, who they were not (CR 726.1).
    BecomesMonarch,
    /// They collect evidence (CR 701.59a), as an instruction or as a cost.
    CollectsEvidence,
    /// They roll a die (CR 706.1), an occurrence for each die; the event's amount is its result.
    RollsADie,
    /// They roll to visit their Attractions (CR 701.52a); the event's amount is the result.
    RollsToVisit,
    /// They open an Attraction (CR 701.51c).
    OpensAttraction,
    /// They claim the prize of an Attraction (CR 702.159b).
    ClaimsPrize,
    /// They forage (CR 701.61a), as an instruction or as a cost.
    Forages,
    /// They manifest dread (CR 701.62b), whatever of it was done; the event's objects are the cards they put into
    /// their graveyard as they did.
    ManifestsDread,
}

/// Where a [`TriggerEvent::PlaysLand`] takes the land from (CR 305.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PlayedFrom {
    /// Any zone.
    Anywhere,
    /// Exile.
    Exile,
    /// Any zone but the player's own hand.
    NotHand,
}

/// The test of a [`TriggerEvent::AttacksWhole`], one attacker of the kind or more beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WholeAttack {
    /// So many attack, no more and no fewer.
    Exactly(u8),
    /// None of the kind stays out of the attack.
    All,
}
