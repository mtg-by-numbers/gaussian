//! `gx-ir::effect`: the typed IR: targets and one-shot effects (CR 115,
//! 608.2c, 701).
//!
//! A [`Body`] is the targets an ability announces and the effects it runs
//! in order (CR 601.2c, 608.2c). Each [`Effect`] acts on an object set, a
//! player set or a target; the engine's op patterns are in
//! `gx-compile::routine`.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Filter, ObjRef, ObjSet, PlayerSet, Zone};
use crate::value::Value;

mod choose_cards;
pub use choose_cards::ChooseCards;
mod recipient;
pub use recipient::Recipient;
mod target;
pub use target::Target;
mod who;
pub use who::Players;
mod counter_names;
pub use counter_names::{KEYWORD_COUNTERS, PLAIN_COUNTER_BASE, PLAIN_COUNTERS, plain_counter_id};

/// The plain target kinds a conditional target reuses (CR 115.1): the base
/// [`TargetKind`] of a later conditional-target variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TargetBase {
    /// A player.
    Player,
    /// An object in a zone.
    Object(Zone),
    /// A creature, planeswalker or battle on the battlefield, or a player
    /// (CR 115.4, "any target").
    Any,
}

/// What one target may be (CR 115.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TargetKind {
    /// A player.
    Player,
    /// An object in a zone.
    Object(Zone),
    /// A creature, planeswalker or battle on the battlefield, or a player
    /// (CR 115.4, "any target").
    Any,
    /// Chosen only if the gift was promised (CR 702.174m).
    GiftOnly(TargetBase),
    // SEAM-LOW-1 (seam 12-04)
    /// Chosen only if the spell was kicked (CR 702.33g, 601.2c): "if this
    /// spell was kicked, also target ...".
    KickedOnly(TargetBase),
    // M1T-4 (D-LABEL append)
    /// One target of an "up to N target ..." word (CR 115.1, 601.2c): it may
    /// be left unchosen, which leaves the word's later targets unchosen too.
    /// The `u8` is its place in the word, 0 for the first: a later place is
    /// a new target of the same word, never the same object again.
    UpTo(TargetBase, u8),
    /// An object in either of two zones (CR 115.1, 601.2c, 707.10c): "target
    /// spell or permanent", one target whose legal set is the union of both
    /// zones rather than a mode announced first.
    Either(Zone, Zone),
    // #3942 (D-LABEL append)
    /// Chosen only when the spell's alternative cost was not paid (CR 118.9,
    /// 601.2c, 702.96a, 702.148a).
    UnpaidAltOnly(TargetBase),
    /// Chosen only when the spell's alternative cost was paid (CR 118.9,
    /// 601.2c, 702.148a).
    PaidAltOnly(TargetBase),
}

/// How many objects or players one target word announces (CR 115.1, 601.2c).
/// [`Body::targets`] still holds one [`Target`] per target (M1S-11 moves it
/// onto this form); only [`TargetForm::Divided`] is read from [`Body::divided`].
///
/// Grown only by appending variants (additive IR).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TargetForm {
    /// One target (CR 115.1).
    One(Target),
    // M1S-11
    /// One target announced once for each player of `players` (CR 115.1c:
    /// "for each opponent, up to one target ... that player controls"):
    /// `min` to `max` per player, `0` min for "up to".
    PerPlayer {
        /// What each target may be.
        spec: Target,
        /// The players one target is announced for, in seat order.
        players: PlayerSet,
        /// The fewest targets per player.
        min: u8,
        /// The most targets per player.
        max: u8,
    },
    // M1T-4
    /// Zero to `max` targets, each passing `spec`, no object chosen twice for
    /// this one word "target" (CR 115.1, 601.2c).
    UpTo {
        /// What each target may be.
        spec: Target,
        /// The most targets.
        max: u8,
    },
    // M1T-5
    /// Up to `up_to` targets passing `spec` among which `total` is divided as
    /// the spell is put on the stack, at least one to each (CR 601.2d); an
    /// effect reads each target's share through `Value::Share`.
    Divided {
        /// What each target may be.
        spec: Target,
        /// The most targets.
        up_to: Value,
        /// The amount divided among them, locked at announcement (CR 601.2d).
        total: Value,
    },
}

/// A counter kind (CR 122.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Counter {
    /// +1/+1 (CR 122.1a).
    PlusOne,
    /// -1/-1 (CR 122.1a).
    MinusOne,
    /// Stun (CR 122.1d).
    Stun,
    /// Page (CR 122.1: a counter with no rules meaning of its own).
    Page,
    // SEAM-LAY-1 (LAY-S1, seam 12-04)
    /// Lore (CR 122.1, 715.3): a Saga's progress.
    Lore,
    // SEAM-LAY-1 (LAY-X1, seam 12-04)
    /// Level (CR 122.1, 711.2): a leveler's progress.
    Level,
    /// Charge (CR 122.1: a counter with no rules meaning of its own; a
    /// Spacecraft's station counters are charge counters, 722.2).
    Charge,
    // M1P-0b (seam M1P)
    /// Gold (CR 122.1: no rules meaning of its own).
    Gold,
    /// Soul (CR 122.1: no rules meaning of its own).
    Soul,
    /// Incubation (CR 122.1: no rules meaning of its own).
    Incubation,
    /// Fellowship (CR 122.1: no rules meaning of its own).
    Fellowship,
    /// Divinity (CR 122.1: no rules meaning of its own).
    Divinity,
    /// Revival (CR 122.1: no rules meaning of its own).
    Revival,
    /// Wish (CR 122.1: no rules meaning of its own).
    Wish,
    /// Bait (CR 122.1: no rules meaning of its own).
    Bait,
    /// Stash (CR 122.1: no rules meaning of its own).
    Stash,
    /// Loyalty (CR 122.1, 306.5b).
    Loyalty,
    // SB-PLAIN (single-blocker run 11)
    /// A counter with no rules meaning of its own (CR 122.1), named by its
    /// index in [`PLAIN_COUNTERS`].
    Plain(u8),
    // SB-KWCOUNTER (single-blocker run 12)
    /// A keyword counter (CR 122.1b): its object has the keyword while it
    /// has the counter, named by its index in [`KEYWORD_COUNTERS`].
    Keyword(u8),
    // #3950 (D-LABEL append)
    /// Poison (CR 122.1f, 704.5c): a player counter.
    Poison,
    /// Defense (CR 122.1, 310.4b).
    Defense,
}

/// A destination of a move (CR 400.3: a card goes to its owner's zone).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Destination {
    /// Its owner's hand.
    Hand,
    /// Its owner's graveyard.
    Graveyard,
    /// Exile.
    Exile,
    /// Its owner's library, on top.
    LibraryTop,
    /// Its owner's library, on the bottom.
    LibraryBottom,
    // M1T-15c (D-LABEL append)
    /// Its owner's library, `n`th from the top (`n` from 2): `n - 1` cards
    /// above it, or on the bottom when the library holds fewer than `n`
    /// cards (CR 401.7).
    LibraryFromTop(u8),
    // RS-701-24d (D-LABEL append)
    /// Its owner's library, shuffled in: the object joins the library and
    /// that library is shuffled, even when the object goes elsewhere or is
    /// gone (CR 701.24a, 701.24c); moving a set shuffles each library once,
    /// even when the set is empty (CR 701.24d).
    LibraryShuffled,
}

/// One mana type `ADD_MANA` adds: W, U, B, R, G, colourless (CR 106.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mana {
    /// White.
    W,
    /// Blue.
    U,
    /// Black.
    B,
    /// Red.
    R,
    /// Green.
    G,
    /// Colourless.
    C,
    /// The colour its source's controller chose as it entered (CR 607.2,
    /// 106.1). Its number, 7, is the engine's chosen-colour mana type.
    Chosen = 7,
    // M1DB-1 (IR 105)
    /// One mana of any one colour, chosen as it is added (CR 106.1, 106.4):
    /// only in a restricted production (`crate::mana::ManaMore`), which
    /// `gx-compile` splits into one mana ability per colour (CR 605.1a), so
    /// no unit of this type is ever added. It prints no symbol (CR 903.4).
    Any = 8,
}

/// One effect instruction (CR 608.2c).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Effect {
    /// The source deals damage (CR 120.2).
    Damage {
        /// To what.
        to: Recipient,
        /// How much.
        amount: Value,
    },
    /// Destroy (CR 701.8).
    Destroy(ObjSet),
    /// Tap (CR 701.26a).
    Tap(ObjSet),
    /// Untap (CR 701.26b).
    Untap(ObjSet),
    /// Move to a zone (CR 400.3, 400.6).
    Move(ObjSet, Destination),
    /// Put counters (CR 122.1).
    AddCounters {
        /// On what.
        on: ObjSet,
        /// Which kind.
        counter: Counter,
        /// How many.
        count: Value,
    },
    /// Draw cards (CR 121.1).
    Draw(PlayerSet, Value),
    /// Gain life (CR 119.3).
    GainLife(PlayerSet, Value),
    /// Lose life (CR 119.3).
    LoseLife(PlayerSet, Value),
    /// Mill cards (CR 701.17).
    Mill(PlayerSet, Value),
    /// Add mana to the controller's pool (CR 106.3): each type and amount.
    AddMana(Vec<(Mana, u8)>),
    /// Create tokens (CR 111.1, 701.7a).
    CreateTokens(Box<crate::tokens::CreateTokens>),
    /// A continuous effect until end of turn (CR 611.2; `continuous`).
    Continuous(crate::continuous::Continuous),
    /// Add `amount` mana of one type its controller chooses among
    /// `colours`, in W U B R G C order (CR 106.1, 106.4): compiled to one
    /// mana ability per type, so the choice is the choice of an ability.
    AddManaChoice {
        /// The types to choose from, at least two.
        colours: Vec<Mana>,
        /// How many of the chosen type.
        amount: u8,
        /// Only the types in its controller's commander's colour identity
        /// may be chosen (CR 903.4f); false for every other choice.
        identity: bool,
    },
    /// The `then` effects if the condition holds when it is tested, else
    /// the `otherwise` effects (CR 608.2c).
    If {
        /// The condition.
        cond: crate::flow::Cond,
        /// Effects when it holds.
        then: Vec<Effect>,
        /// Effects when it does not.
        otherwise: Vec<Effect>,
    },
    /// Effects its controller may choose to perform (CR 608.2d).
    May(Vec<Effect>),
    /// An intervening "if": only as the first effect of a triggered
    /// ability's body; false on resolution, the ability does nothing (CR
    /// 603.4).
    Intervening(crate::flow::Cond),
    /// A library instruction (CR 701.23, 701.22; `crate::library`).
    Library(Box<crate::library::Library>),
    /// A modal spell's modes (CR 700.2a; `crate::modal`).
    Modal(Box<crate::modal::Modal>),
    /// A payment made as the effect resolves (CR 118.1; `crate::pay`).
    Pay(Box<crate::pay::Pay>),
    /// An instruction done for each player in turn (CR 608.2c; `crate::players`).
    ForEachPlayer(Box<crate::players::ForEach>),
    /// A mana production beyond the fixed ones (CR 106.1; `crate::mana`).
    AddManaMore(Box<crate::mana::ManaMore>),
    /// Discarding cards (CR 701.9; `crate::discard`).
    Discard(Box<crate::discard::Discard>),
    /// Counter a spell or ability (CR 701.6a).
    Counter(ObjSet),
    /// Bind a computed number once when the instruction runs for later `Value::Bound` reads (CR 608.2h).
    BindValue(u8, Value),
    /// Create one token and attach the source to it (CR 702.92a, living weapon).
    CreateTokenAndAttach(Box<crate::tokens::CreateTokens>),
    /// The named player becomes the monarch (CR 726.2).
    BecomeMonarch(crate::filter::PlayerRef),
    /// Each player of `players` sacrifices permanents of `set` they control
    /// (CR 701.21a): one of their choice when `one`, chosen in APNAP order and
    /// sacrificed at once (CR 101.4); every one when not.
    Sacrifice {
        /// Which players sacrifice.
        players: crate::filter::PlayerSet,
        /// Which permanents they sacrifice.
        set: crate::filter::ObjSet,
        /// One permanent of their choice when true, else every matching one.
        one: bool,
    },
    /// A modal spell choosing between `min` and `max` modes, optionally with a
    /// per-extra-mode mana surcharge (CR 700.2, 702.120a; `crate::modal`).
    ModalPick(Box<crate::modal::ModalPick>),
    /// The object `source` deals damage to `to` (CR 120.2): the source is that
    /// object, so its colour, its deathtouch and its lifelink apply (CR 120.3).
    DamageFrom {
        /// Which object deals the damage.
        source: ObjRef,
        /// To what.
        to: Recipient,
        /// How much.
        amount: Value,
    },
    /// Cast cards from a set during resolution, optionally without paying
    /// their mana costs (CR 608.2g, 118.9; `crate::play`).
    PlayCards(Box<crate::play::PlayCards>),
    /// A payment that is not optional, made as the resolution runs (CR
    /// 118.12; `crate::pay`): no yes-or-no is posed, and `Cond::Paid` of this
    /// payment says whether the cost was paid.
    PayMust(Box<crate::pay::Pay>),
    /// The object `source` deals `amount` damage to `to`, and the part of
    /// `amount` above `to`'s lethal damage to `to`'s controller (CR 120.2,
    /// 120.4a). `to` is one object, never a player.
    DamageExcess {
        /// Which object deals the damage.
        source: ObjRef,
        /// The damaged object.
        to: ObjRef,
        /// How much.
        amount: Value,
    },
    /// The controller chooses one of two instruction lists on resolution and
    /// does it (CR 608.2d): "choose one: A or B" inside a resolving ability.
    ChooseOne(Box<[Vec<Effect>; 2]>),
    /// Each object of `fighters` fights a different object of `others` (CR
    /// 701.14a): paired in set order, each of a pair deals damage equal to its
    /// power to the other at once; a fighter or other left over does not fight.
    FightEach {
        /// The fighters: the tokens an earlier instruction created.
        fighters: ObjSet,
        /// The objects they fight.
        others: ObjSet,
    },
    /// The controller may cast that card from the graveyard it lies in until
    /// the turn ends, paying its costs (CR 601.3, 601.2f).
    MayCastThisTurn(ObjRef),
    /// Prevent all [combat] damage that would be dealt this turn by sources
    /// passing the filter (CR 615.1, 615.3).
    CreateShield(Box<crate::shield::CreatedShield>),
    /// You may play the card linked under `link`: a land is played (CR 305.2,
    /// 305.3), any other card is cast without paying its mana cost (CR 118.9).
    PlayHidden {
        /// Which link the card is under.
        link: u8,
    },
    /// When the instruction at effect index `after` was performed, the
    /// controller's reflexive trigger with `body` triggers (CR 603.12).
    Reflexive {
        /// The effect index whose performance triggers it.
        after: u8,
        /// What the reflexive trigger does.
        body: Box<Body>,
    },
    /// Each player of `players` sacrifices any number of their permanents in
    /// `set`, chosen on resolution (CR 701.21a, 608.2d).
    SacrificeAny {
        /// Which players sacrifice.
        players: PlayerSet,
        /// Which permanents they may sacrifice.
        set: ObjSet,
    },
    /// Put up to `upto` cards passing `filter` from your hand onto the
    /// battlefield (CR 608.2d).
    PutFromHand {
        /// What a put card must be.
        filter: Filter,
        /// The most cards put.
        upto: u8,
        /// They enter tapped.
        tapped: bool,
    },
    // M1L-21 (seam M1-IR2)
    /// Create tokens that enter tapped (CR 111.1, 614.1d): the entry is a
    /// replacement as they enter, so no "becomes tapped" event occurs.
    CreateTokensTapped(Box<crate::tokens::CreateTokens>),
    // M1S-11 (seam M1-IR2)
    /// `objects` return to the battlefield under their owners' control when
    /// `until` leaves the battlefield (CR 610.3a).
    ReturnAfter {
        /// The objects that return: the ones an earlier instruction moved.
        objects: ObjSet,
        /// The object whose leaving the battlefield returns them.
        until: ObjRef,
    },
    /// The player proliferates (CR 701.34a): they choose any number of
    /// permanents and players with counters, then give each chosen one another
    /// counter of each kind it already has.
    Proliferate(crate::filter::PlayerRef),
    // SK-CHOOSE (seam)
    /// `player` chooses one permanent of the battlefield set `set` that they
    /// control and moves it to `to` (CR 608.2d, 400.3): "return a land you
    /// control to its owner's hand". The choice is the player's, made as the
    /// instruction runs; with no candidate nothing moves (CR 608.2d).
    ChooseMove {
        /// Who chooses (and controls the chosen permanent).
        player: crate::filter::PlayerRef,
        /// The permanents to choose among.
        set: ObjSet,
        /// Where the chosen permanent goes.
        to: Destination,
    },
    /// Each object of the set gets a regeneration shield for the turn (CR 701.19a,
    /// 614.8): the next time it would be destroyed this turn, it is tapped, its
    /// damage removed and it leaves combat instead. Appended variant (D-AP6).
    Regenerate(ObjSet),
    // M1Z-7 (seam M1Z-3)
    /// The controller of the effect chooses which player, planeswalker or
    /// battle the attacking creature is attacking (CR 508.7).
    ReselectAttack(ObjRef),
    // M1Z-9 (seam M1Z-3)
    /// The controller may tap any number of untapped permanents of `set` as
    /// the effect resolves; the number tapped is bound to value register
    /// `bind` (CR 118.12, 701.26a).
    TapAnyNumber {
        /// The permanents to choose among.
        set: ObjSet,
        /// The value register the number tapped is bound to.
        bind: u8,
    },
    // SEAM-LAY-1 (LAY-T1, seam 12-04)
    /// Each permanent of the set transforms (CR 701.27a).
    Transform(ObjSet),
    /// Each permanent of the set converts (CR 701.28a).
    Convert(ObjSet),
    // SEAM-LAY-1 (LAY-X1, seam 12-04)
    /// The controller unlocks a locked door of each Room of the set (CR 709.5f).
    UnlockDoor(ObjSet),
    /// The controller locks or unlocks a door of each Room of the set (CR
    /// 709.5f-g).
    LockOrUnlockDoor(ObjSet),
    /// Each permanent of the set becomes prepared (CR 723.3a).
    Prepare(ObjSet),
    /// Each permanent of the set becomes unprepared (CR 723.3b).
    Unprepare(ObjSet),
    // M1L-21 item 2 (seam M1L-21b)
    /// Each player of `players` sacrifices `count` permanents of `set` they
    /// control, chosen in APNAP order and sacrificed at once (CR 701.21a,
    /// 101.4); a player with fewer sacrifices all of them.
    SacrificeN {
        /// Which players sacrifice.
        players: crate::filter::PlayerSet,
        /// Which permanents they sacrifice.
        set: crate::filter::ObjSet,
        /// How many each player sacrifices (2 or more; one is `Sacrifice`).
        count: u8,
    },
    // #2146 (seam NOREGEN)
    /// Destroy, and the permanents can't be regenerated: no regeneration
    /// shield applies to this destruction (CR 701.8, 701.19c).
    DestroyNoRegen(ObjSet),
    // M1P-0b (seam M1P)
    /// After this phase, an additional combat phase happens (CR 500.8, 506.1).
    AddCombatAfterThis,
    /// `a` and `b` fight: each deals damage equal to its power to the other
    /// (CR 701.14a).
    Fight {
        /// The first fighter.
        a: ObjRef,
        /// The second fighter.
        b: ObjRef,
    },
    /// The controller gets an emblem with the ability (CR 114.1).
    CreateEmblem(Box<crate::ability::Ability>),
    /// Put the creatures passing `from` onto the battlefield attacking
    /// (CR 508.4).
    PutAttacking {
        /// What is put onto the battlefield attacking.
        from: Filter,
    },
    /// If an object of the set would die this turn, exile it instead
    /// (CR 614.1a).
    DieExileThisTurn(ObjSet),
    /// Return the objects of `set` at the beginning of the next end step,
    /// under their owner's control when `under_owner` (CR 603.7, 610.3).
    ReturnAtNextEndStep {
        /// The objects returned.
        set: ObjSet,
        /// They return under their owner's control.
        under_owner: bool,
    },
    /// Damage to the objects of `set` is prevented this turn, only combat
    /// damage when `combat_only` (CR 615.1a).
    PreventToObject(Box<crate::shield::PreventToObject>),
    /// Add `per` mana of `mana` for each of a counted amount, the count read
    /// when the ability resolves (CR 106.4, 605.3b): "add {R} for each tapped
    /// land your opponents control". A count of 0 adds nothing (CR 106.5).
    AddManaCounted {
        /// The type added.
        mana: Mana,
        /// How many units each of the count adds, 1 to 255.
        per: u8,
        /// The count, a number of objects.
        count: Value,
    },
    // M1P-6 (IR 61)
    /// Create tokens that are copies of an object (CR 707.2, 701.7a): each
    /// takes the object's copiable values, read as it is when the effect
    /// resolves or as it last existed (CR 608.2h).
    CreateTokenCopies(Box<crate::tokens::CopyTokens>),
    /// A payment by a player other than the ability's controller (CR
    /// 118.12; `crate::pay::PayBy`): "counter target spell unless its
    /// controller pays {2}", "unless that player pays {1}".
    PayBy(Box<crate::pay::PayBy>),
    // M1P-12b (IR 79, D-LABEL)
    /// The players of the set lose the game (CR 104.3e).
    LoseGame(PlayerSet),
    /// The modal effect that follows in the same body may choose only a mode
    /// that has not been chosen for this object's ability before: this turn
    /// when `this_turn`, else this game (the card's own restriction on its
    /// choice, CR 700.2b, 603.3c).
    ModesUnchosen {
        /// The chosen modes are remembered for this turn only.
        this_turn: bool,
    },
    // SB-CHOOSE-AMONG (IR 117)
    /// The controller chooses one of two to eight instruction lists as the
    /// ability resolves and does that one (CR 608.2d): "the colour of your
    /// choice" is five lists, one per colour in W U B R G order (CR 105.1),
    /// each naming its colour where the text says "the chosen colour".
    ChooseAmong(Vec<Vec<Effect>>),
    // rules r22 (IR 93)
    /// Put the objects of `set` onto the battlefield under their owners'
    /// control, each entering with one counter of `counter` (CR 400.6,
    /// 110.2a, 122.6): the counter is placed as it enters, in the same
    /// event, so it never "has a counter put on it" afterwards.
    PutWithCounter {
        /// What is put onto the battlefield.
        set: ObjSet,
        /// The kind of the one counter each enters with.
        counter: Counter,
    },
    // SB-UNTAP (IR 80)
    // SB-UNTAP (IR 81)
    /// The objects of the set don't untap during their controller's next
    /// untap step (CR 502.3, 611.2a): the controller each has as this
    /// resolves (CR 608.2h), once.
    SkipNextUntap(ObjSet),
    // Cards chunk 11 (IR 147, D-LABEL)
    /// Create a delayed triggered ability that lasts until end of turn (CR
    /// 603.7a, 603.7b; `crate::ability::DelayedTrigger`): "when that creature
    /// dies this turn, ...", "until end of turn, whenever a creature you
    /// control dies, ...".
    DelayedTrigger(Box<crate::ability::DelayedTrigger>),
    // SB-ATTACH (IR 93, 96)
    /// Attach `what` to `to` (CR 701.3a): "attach this Equipment to target
    /// creature you control", "attach target Aura you control to target
    /// creature". Nothing happens when it cannot be attached to that object
    /// (701.3b) or is already attached to it (701.3c).
    Attach {
        /// The Aura, Equipment or Fortification attached.
        what: ObjRef,
        /// The object it is attached to.
        to: ObjRef,
    },
    // SB-CHOOSE-CARDS (D-LABEL append)
    /// A player chooses cards of their own hand or graveyard as the ability
    /// resolves and those cards move (CR 608.2d, 400.3): "put a card from your
    /// hand on top of your library", "return a creature card from your
    /// graveyard to your hand", "target opponent exiles a card from their hand".
    ChooseCards(Box<ChooseCards>),
    /// Remove up to `Value` counters of kind `Counter` from each of `ObjSet` (CR 122.1, D-LABEL
    /// append): "remove a -1/-1 counter from this creature"; none there is nothing.
    RemoveCounters(ObjSet, Counter, Value),
    // SB-CTYPE (IR 135)
    /// The controller chooses a creature type as the ability resolves (CR
    /// 608.2d, 205.3m): "choose a creature type", "of the creature type of
    /// your choice". The instructions after it read it as
    /// [`Filter::ChosenType`](crate::filter::Filter::ChosenType) (CR 607.2).
    ChooseCreatureType,
    // RS-702-24 (rules sub-orch run 35, IR 203)
    /// "You may pay [cost] for each [kind] counter on this" (CR 702.24a): one
    /// optional payment of the cost times the source's count as it resolves.
    PayPerCounter(Box<crate::pay::Pay>, Counter),
    // RS-701-44 (rules sub-orch run 37, IR 218)
    /// The permanent explores (CR 701.44a): its controller reveals the top
    /// card of their library; a land card goes to their hand, otherwise the
    /// permanent gets a +1/+1 counter and they may put the card into their
    /// graveyard. A permanent gone from the battlefield explores by its last
    /// known information (CR 701.44c).
    Explore(ObjRef),
    // RS-701-47 (rules sub-orch run 37, IR 219)
    /// The second half of amass (CR 701.47a): its controller chooses an Army
    /// creature they control, puts `n` +1/+1 counters on it, and it becomes
    /// a `subtype` in addition to its other types (indefinitely). The first
    /// half, "if you don't control an Army creature, create a 0/0 black
    /// [subtype] Army creature token", is an [`Effect::If`] before it.
    Amass {
        /// The creature type the Army becomes ("amass Orcs": `Orc`).
        subtype: String,
        /// How many +1/+1 counters.
        n: Value,
    },
    // #2947 (D-LABEL append)
    /// Reveal the objects of `ObjSet` to every player (CR 701.20a).
    Reveal(ObjSet),
    // D-LABEL append (CR 615.12 real-card producer)
    /// Damage that can't be prevented (CR 615.12): the inner effect is a
    /// damage effect ([`Effect::Damage`]); it is dealt as an unpreventable
    /// damage instruction.
    Unpreventable(Box<Effect>),
    // #2393 renown (D-LABEL append)
    /// The permanents of the set become renowned (CR 702.112b): a designation
    /// that stays while the permanent stays on the battlefield.
    BecomeRenowned(ObjSet),
    // M1P-14 (D-LABEL append)
    /// Mana that may be spent on anything and grants a keyword when spent on a matching spell (CR 106.6; `crate::mana`).
    AddManaRider(Box<crate::mana::ManaRider>),
    // #3628 graft (D-LABEL append)
    /// Move counters of kind `counter` from `from` onto `to` (CR 122.5):
    /// `count` `None` moves every counter of that kind; `Some(n)` moves up to
    /// `n` counters. Nothing is removed or put if either object is gone, if
    /// they are the same object, or if `from` has none of that kind.
    MoveCounters {
        /// The object the counters are removed from.
        from: ObjRef,
        /// The object the counters are put onto.
        to: ObjRef,
        /// Which kind.
        counter: Counter,
        /// How many, or `None` for every counter of that kind.
        count: Option<Value>,
    },
    // #3617 (D-LABEL append)
    /// Look at `n` cards chosen at random from `player`'s hand (CR 701.20e):
    /// each picked card becomes known to the ability's controller only and
    /// stays in the hand.
    LookAtRandomInHand {
        /// The player whose hand is looked at.
        player: crate::filter::PlayerRef,
        /// How many cards to pick at random.
        n: u8,
    },
    // #3625 ninjutsu (D-LABEL append)
    /// Put the ability's source onto the battlefield tapped and attacking the
    /// same player, planeswalker or battle that the object paid for cost part
    /// `paid` was attacking (CR 702.49a, 702.49c, 508.4). If the source has left
    /// its zone or the bound defender can no longer be attacked, the source does
    /// not move or enters without attacking (CR 400.7, 506.3c).
    PutSelfAttacking {
        /// The cost part index whose moved attacker supplied the defender.
        paid: u8,
    },
    // #3615 (D-LABEL append)
    /// Prevent the next `amount` damage that would be dealt to `to` this turn
    /// (CR 615.1, 615.7): a plain prevention shield row per recipient.
    PreventNext {
        /// Who or what the shield protects.
        to: Recipient,
        /// Total damage prevented across events this turn.
        amount: Value,
    },
    // #3943 (D-LABEL append)
    /// Choose a source of damage passing `sources` as this effect resolves
    /// (CR 608.2d, 609.7a, 120.7); the next time that source would deal damage
    /// to `to` (or to any recipient when `to` is `None`) this turn, prevent
    /// that damage (CR 615.1, 615.6, 615.7, 615.8).
    PreventNextFromChosenSource {
        /// Which damage sources may be chosen (battlefield, stack, or command
        /// zone; CR 120.7, 609.7a).
        sources: Filter,
        /// Who or what the shield protects, or `None` for any recipient.
        to: Option<Recipient>,
    },
    // #3950 (D-LABEL append)
    /// Put `count` counters of seat kind `counter` on each `players` (CR 122.1f, 122.6).
    PutPlayerCounters {
        players: PlayerSet,
        counter: Counter,
        count: Value,
    },
    // #4075 (D-LABEL append)
    /// Put `set` onto the battlefield under `controller` (optionally `tapped`)
    /// entering with `count` counters of `counter` (CR 110.2a, 122.1, 122.6, 400.6, 608.2c).
    PutOntoBattlefieldWithCounters {
        set: ObjSet,
        controller: crate::filter::PlayerRef,
        tapped: bool,
        counter: Counter,
        count: Value,
    },
    // #4074 (D-LABEL append)
    /// Prevent all damage (or combat damage only when `combat_only`) that would
    /// be dealt to each player of `players` by sources passing `sources` this
    /// turn (CR 615.1, 615.1a, 615.3, 510.2).
    PreventToPlayers {
        players: PlayerSet,
        sources: Filter,
        combat_only: bool,
    },
    /// If a permanent passing `objects` would die this turn, exile it instead
    /// (CR 614.1a, 614.6): a turn-duration replacement evaluated live against
    /// each dying permanent, including permanents that enter later in the turn.
    DieExileMatching { objects: Filter },
    /// Create tokens entering attached to `ObjRef` (`bool`: enters tapped; CR 111.1, 303.4i, 701.7a).
    CreateTokensAttached(Box<crate::tokens::CreateTokens>, ObjRef, bool),
    /// Put `set` onto the battlefield under `controller`, attached to `host` (CR 303.4h-i, 110.2a).
    PutAttached {
        set: ObjSet,
        controller: crate::filter::PlayerRef,
        host: ObjRef,
    },
}

/// An ability's announced targets and its effects in order.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Body {
    /// Targets, one spec per target (CR 601.2c).
    pub targets: Vec<Target>,
    /// Effects, in order (CR 608.2c).
    pub effects: Vec<Effect>,
    // M1T-5
    /// The divided form of the target word that `targets` spreads one spec per
    /// target (CR 601.2d): `Some` only a [`TargetForm::Divided`]; its `total`
    /// is what the controller divides as the spell is put on the stack, and
    /// `Value::Share(i)` reads target `i`'s share. `None` for no division.
    pub divided: Option<TargetForm>,
    // M1S-11
    /// The per-player form of the target word that `targets` spreads one spec
    /// per target (CR 115.1c): `Some` only a [`TargetForm::PerPlayer`]; target
    /// `i` is the one announced for the `i`-th player of its `players`, filtered
    /// `Relation::OpponentSeat(i)`. `None` for no per-player word.
    pub per_player: Option<TargetForm>,
}
