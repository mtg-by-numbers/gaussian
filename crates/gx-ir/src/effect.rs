//! `gx-ir::effect`: the typed IR: targets and one-shot effects (CR 115, 608.2c, 701).
//!
//! A [`Body`] is the targets an ability announces and the effects it runs in order (CR 601.2c, 608.2c). Each [`Effect`] acts on an object set, a player set or a target; the engine's op patterns are in `gx-compile::routine`.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// What an effect gives a card in exile ([`Effect::ExiledGains`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ExiledGain {
    /// "It gains suspend", without a cost, unless it has suspend (CR 702.62a, 702.62b).
    Suspend,
    /// "It becomes plotted" (CR 702.170d): its owner may cast it on a later turn.
    Plotted,
    /// "It becomes foretold" (CR 702.143d): its owner may cast it on a later turn for a foretell cost it has.
    Foretold,
    /// The controller may look at it, however long the effect that says so lasts (CR 406.3).
    Look,
    /// It is exiled with the source, for the abilities of the source that say so (CR 607.2a).
    Linked,
}

/// An effect that gives a player a static ability about players for a time (CR 611.2a, 611.2c):
/// "your opponents can't cast spells this turn", "you have no maximum hand size until your next
/// turn". Whoever it is about, it is read as the ability of a permanent of that player would be.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SeatAbility {
    /// The player the ability reads as "you".
    pub seat: PlayerRef,
    /// The ability: a player rule, a ban on casting or a change of what spells cost.
    pub ability: crate::ability::Ability,
    /// How long it lasts.
    pub until: crate::continuous::Duration,
    /// It is about the next spell of its filter that the player casts, so that cast ends it too (CR 601.2i,
    /// 611.2a): "the next spell you cast this turn costs {1} less to cast".
    pub next_spell: bool,
}

use crate::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use crate::value::{Cmp, Value};

mod counter;
pub use counter::*;
mod destination;
pub use destination::{BENEATH, Destination};
mod mana;
pub use mana::Mana;
mod choose;
pub use choose::*;
mod acts;
pub use acts::*;
mod play;
pub use play::{GrantCount, GrantPrice, GrantUntil, PlayGrant, PlayTerms};
mod target;
pub use target::{Recipient, Target, TargetBase, TargetForm, TargetKind};
mod body;
pub use body::{
    Body, Carries, Chooser, TargetChooser, TargetCount, TargetRead, TargetTotal, TotalCap,
    TotalProp,
};
/// The most lists a choice of one value has (CR 608.2d): the card types that a card can have are nine (205.2a).
pub const MAX_LISTS: usize = 9;

/// A number each object of a set has of its own ([`Effect::AddCountersEach`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OwnNumber {
    /// Its property.
    Prop(crate::filter::Prop),
    /// How far its power is above its base power (CR 208.4b).
    PowerOverBase,
}

/// An Army creature that the player `who` controls (CR 701.47a): the ability's controller, or the controller of
/// a target, now or as it last existed (CR 608.2h). `None` for a player no filter names.
pub fn army_of(who: crate::filter::PlayerRef) -> Option<crate::filter::Filter> {
    use crate::filter::{CardType, Filter, ObjRef, PlayerRef, Relation};
    let whose = match who {
        PlayerRef::You => Relation::You,
        PlayerRef::ControllerOf(o @ ObjRef::Target(_)) => Relation::ControllerOf(o),
        _ => return None,
    };
    Some(Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Subtype("Army".to_owned()),
        Filter::Controller(whose),
    ]))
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
    /// The `then` effects if the condition holds when tested, else the `otherwise` ones (CR 608.2c).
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
    /// An intervening "if": only as the first effect of a triggered ability's body; false on
    /// resolution, the ability does nothing (CR 603.4).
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
    /// Counter a spell or ability; a spell goes to the destination (CR 701.6a, 614.6).
    Counter(ObjSet, Destination),
    /// Counter a spell, putting it into `to` instead of its owner's graveyard only when it matches
    /// `when` (CR 701.6a, 614.6).
    CounterWhen {
        /// The spell(s) to counter.
        on: ObjSet,
        /// The replacement destination when `when` matches.
        to: Destination,
        /// Filter tested on the spell to decide between `to` and its owner's graveyard.
        when: Box<Filter>,
    },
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
    /// Put up to `upto` cards passing `filter` from your hand onto the battlefield (CR 608.2d).
    PutFromHand {
        /// What a put card must be.
        filter: Filter,
        /// The most cards put.
        upto: u8,
        /// They enter tapped.
        tapped: bool,
    },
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
    /// All damage marked on each object of the set is removed (CR 120.6).
    RemoveDamage(ObjSet),
    /// Each object of the set can't be regenerated this turn (CR 701.19c): no regeneration shield of it
    /// is applied, whenever it was made. The set is fixed as the instruction is followed.
    CantBeRegenerated(ObjSet),
    // M1Z-7 (seam M1Z-3)
    /// The controller of the effect chooses which player, planeswalker or
    /// battle the attacking creature is attacking (CR 508.7); if `true`, they may leave it as it is, which is said
    /// of its own only where it attacks nothing any more (CR 506.4c).
    ReselectAttack(ObjRef, bool),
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
    /// Each permanent of the set flips (CR 710.4).
    Flip(ObjSet),
    // SEAM-LAY-1 (LAY-X1, seam 12-04)
    /// The controller unlocks a locked door of each Room of the set (CR 709.5f).
    UnlockDoor(ObjSet),
    /// The controller locks or unlocks a door of each Room of the set (CR 709.5f-g).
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
    AddCombat {
        /// "After this main phase", and a main phase follows that combat: in no other phase is anything
        /// added (CR 505.1a).
        then_main: bool,
    },
    /// `a` and `b` fight: each deals damage equal to its power to the other (CR 701.14a).
    Fight {
        /// The first fighter.
        a: ObjRef,
        /// The second fighter.
        b: ObjRef,
    },
    /// The controller gets an emblem with the ability (CR 114.1).
    CreateEmblem(Box<crate::ability::Ability>),
    /// Put the creatures passing `from` onto the battlefield attacking (CR 508.4).
    PutAttacking {
        /// What is put onto the battlefield attacking.
        from: Filter,
    },
    /// If an object of the set would die this turn, exile it instead (CR 614.1a).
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
    /// The controller chooses one of two to eight instruction lists as the ability resolves and does
    /// that one (CR 608.2d): "the colour of your choice" is five lists, one per colour in W U B R G
    /// order (CR 105.1), each naming its colour where the text says "the chosen colour".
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
    /// dies this turn, ...", "until end of turn, whenever a creature you control dies, ...".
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
    /// your choice"; the type named is not offered ("other than Wall"). The instructions after it read it as
    /// [`Filter::ChosenType`](crate::filter::Filter::ChosenType) (CR 607.2).
    ChooseCreatureType(Option<String>),
    // fam-name
    /// The player chooses a card name, one of these, as the ability resolves (CR 201.4,
    /// 608.2d). The instructions after it read it as
    /// [`Filter::ChosenName`](crate::filter::Filter::ChosenName) (CR 607.2).
    ChooseCardName(PlayerRef, crate::enter::CardNames),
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
    /// The second half of amass (CR 701.47a): the player `who` chooses an Army
    /// creature they control ([`army_of`]), puts `n` +1/+1 counters on it, and it becomes
    /// a `subtype` in addition to its other types (indefinitely). The first
    /// half, "if you don't control an Army creature, create a 0/0 black
    /// [subtype] Army creature token", is an [`Effect::If`] before it.
    Amass {
        /// The player who amasses.
        who: crate::filter::PlayerRef,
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
    /// each picked card becomes known to the ability's controller only and stays in the hand.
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
    /// Each of the players loses every counter of the kind, or of every kind they have (CR 122.1).
    LosePlayerCounters(PlayerSet, Counter),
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
    /// Put `set` onto the battlefield under `controller`, attached to `host` (CR 303.4h-i, 110.2a). One among
    /// several is chosen by you, no target, as the effect puts it there (CR 608.2d).
    PutAttached {
        set: ObjSet,
        controller: crate::filter::PlayerRef,
        host: AttachHost,
    },
    /// The named player chooses whether the steps happen: "target opponent may ..."
    /// (CR 608.2d; D-LABEL append). The steps name their own players.
    MayBy(crate::filter::PlayerRef, Vec<Effect>),
    // #3755 (D-LABEL append)
    /// `player` chooses one permanent of the battlefield set `set`, as the
    /// instruction runs, and `what` is attached to it (CR 608.2d, 701.3a):
    /// "that land's controller attaches this to a land of their choice". The
    /// pick is no target (CR 115.10) and the chooser need not control `what`.
    /// With no candidate nothing is attached; what cannot be attached to the
    /// pick stays where it is (CR 701.3b).
    AttachToChosen {
        /// The Aura, Equipment or Fortification attached.
        what: ObjRef,
        /// Who chooses the host.
        player: crate::filter::PlayerRef,
        /// The permanents to choose among: a battlefield `Zone` set.
        set: ObjSet,
    },
    /// A player chooses `n` permanents they control, as the effect resolves, and
    /// the whole choice then moves, is destroyed, taps or untaps (CR 608.2d,
    /// 609.3). Appended variant.
    ChooseAct(Box<ChooseAct>),
    // #2379 (D-LABEL append)
    /// A keyword action the engine performs as one action (CR 701): see [`KeywordAct`].
    KeywordAct(Box<KeywordAct>),
    // #2732 turn player rules (D-LABEL append)
    /// The controller has a rule until the turn ends (CR 611.2a, 514.2): `Rule::ExtraLands`,
    /// `Hexproof`, `FlashSpells`. It applies to whatever it concerns when checked (CR 611.2c).
    TurnRule(crate::rule::Rule),
    // #3495 (D-LABEL append)
    /// The player ventures into the dungeon (CR 701.49a): they move their venture
    /// marker along an arrow, or choose a dungeon to start. Only the unnamed form
    /// is data of the release; naming a dungeon (CR 701.49d) is not lowered.
    Venture(crate::filter::PlayerRef),
    // #2369 populate (D-LABEL append)
    /// The player populates (CR 701.36a): they choose a creature token they
    /// control and create a token that is a copy of it (CR 707.2). The choice
    /// is made as the instruction runs, so a token made earlier in the same
    /// resolution is a candidate; with no creature token to choose, nothing
    /// is created (CR 701.36b).
    Populate(crate::filter::PlayerRef),
    // #4663 (D-LABEL append)
    /// The controller may do the steps, unless the action was taken this turn by
    /// this ability's source (CR 603.2h, 603.3, 608.2d): "you may do it, but only
    /// once each turn" as the whole body of a triggered ability. The limit is on
    /// the action, not on the trigger: declining uses nothing up, and taking it
    /// is recorded as the controller is asked and says yes. Not
    /// `TriggerEvent::OnceEachTurn`, which limits the triggering.
    MayOnceEachTurn(Vec<Effect>),
    // #3500 modes with a cost of their own (D-LABEL append)
    /// A modal spell whose modes weigh, repeat or cost (CR 107.18, 700.2d-i, 702.172a).
    ModalWeighted(Box<crate::modal::ModalWeighted>),
    // #4685 (D-LABEL append)
    /// Each object of `on` gets as many counters of `counter` as its own `count`
    /// property (CR 122.1, 608.2c, 608.2f): "put a counter for each colour it
    /// has on each of those creatures". Every number is read before the first
    /// counter is put (one instruction); a number of zero or less puts none, and
    /// no counters-were-put event happens for it (CR 122.6); an object that left
    /// or became illegal gets nothing (CR 608.2b).
    AddCountersEach {
        /// The objects that get the counters.
        on: crate::filter::ObjSet,
        /// The kind put.
        counter: Counter,
        /// Each object's own number.
        count: OwnNumber,
    },
    // #89 (D-LABEL append)
    /// A copy of a spell or ability on the stack, `times` over (CR 707.10, 707.10c).
    CopySpell(Box<CopySpell>),
    /// The player chooses a number from 0 to `n` and draws that many cards,
    /// one at a time (CR 121.2, 608.2d); 0 is no draw. One choice with `n + 1`
    /// answers, asked of `player`, who may be another than the controller.
    DrawUpTo {
        /// Who chooses and draws.
        player: crate::filter::PlayerRef,
        /// The most they may draw.
        n: Value,
    },
    // #3940 (D-LABEL append)
    /// Two cards meld into the one named `into` (CR 701.42a): `objects` is the
    /// pair, found by name; if either is not a card the same player owns and
    /// controls, nothing melds (CR 701.42b).
    Meld {
        /// The cards to meld.
        objects: crate::filter::ObjSet,
        /// The name of the melded card they become.
        into: String,
    },
    // SIGN: #2913 slice D1, appended
    /// Each player gains control of every permanent passing `filter` that they
    /// own, all at once, indefinitely (CR 613.1b, 611.2c, 108.3, 302.6): one
    /// layer-2 effect for each such permanent whose controller is not its
    /// owner, the set fixed as the effect is made. `filter` names neither a
    /// zone nor a controller; the battlefield is read.
    OwnersGainControl(Filter),
    // #2727 (D-LABEL append)
    /// Permanents are chosen as the effect resolves and the rest of a set is then acted on
    /// together: "choose up to one creature. Destroy the rest" (CR 608.2d, 609.3, 101.4).
    ChooseRest(Box<ChooseRest>),
    // #4988 (D-LABEL append)
    /// The players of the set win the game (CR 104.2b).
    WinGame(PlayerSet),
    // #2727 (D-LABEL append)
    /// One permanent is picked for each of several kinds, then the rest of a set is acted on
    /// together: "each player chooses an artifact, a creature, ... then sacrifices the rest"
    /// (CR 608.2d, 101.4).
    ChooseKinds(Box<ChooseKinds>),
    // #2366 (D-LABEL append)
    /// One mana for each of a counted amount, each unit of a type its controller picks among
    /// `colours` as the effect resolves: "add X mana in any combination of colours", "add {B} or
    /// {G} for each permanent" (CR 106.1, 106.4, 605.3b). The count is read when the ability
    /// resolves; 0 adds nothing (CR 106.5). 2 to 5 distinct colours.
    AddManaCountedEach {
        /// The types a unit may be.
        colours: Vec<Mana>,
        /// The count, a number of units.
        count: Value,
    },
    // #4988 (D-LABEL append)
    // SIGN: #5159 list 096 PR a, appended
    /// The controller gets one emblem with all of these abilities (CR 114.1,
    /// 114.3): two or more, in printed order; one is [`Effect::CreateEmblem`].
    CreateEmblemOf(Vec<crate::ability::Ability>),
    /// An unblocked attacking creature becomes blocked, though no creature blocks it (CR 509.1h, 509.3c).
    BecomeBlocked(ObjRef),
    /// A copy of a spell for named objects, without asking (CR 707.10d, 707.10e).
    CopySpellTo(Box<CopySpellTo>),
    // SIGN: #5159 list 098 PR b, appended
    /// One token copy of each object of a set (CR 707.2, 701.7a, 608.2f).
    CreateTokenCopiesEach(Box<crate::tokens::CopyEach>),
    // SIGN: #5159 list 098 PR d, appended
    /// Tokens whose power and toughness are the two numbers, worked out once, in
    /// that order, as they are made (CR 111.3, 208.2, 608.2h): "an X/X token,
    /// where X is ...", or a 1/X one. The face's own size is ignored.
    CreateTokensSized(Box<crate::tokens::CreateTokens>, crate::tokens::Size),
    // SIGN: #2727, appended
    /// For each player of a set, one permanent is chosen (by that player or by
    /// the controller), then all the picks are acted on together: "each
    /// opponent chooses a creature they control. Return those creatures" (CR 608.2d, 101.4).
    ChooseEach(Box<ChooseEach>),
    // #4578 (appended)
    /// The controller may do the first list, and does the second when they
    /// choose not to, or cannot (CR 608.2d, 608.2c): "you may ...; if you
    /// don't, ...". The first list holds the steps of the "may" and what
    /// follows "if you do".
    MayElse(Box<[Vec<Effect>; 2]>),
    // #3495, appended
    /// The player takes the initiative (CR 727.2, 727.3): the designation moves
    /// to them from its holder, and taking it again counts (CR 727.5).
    TakeInitiative(crate::filter::PlayerRef),
    // #4578 (appended)
    /// [`Effect::MayElse`] with the named player as the one who chooses
    /// (CR 608.2d, 608.2c): "destroy it unless its controller has it deal 2
    /// damage to them" is this over the damage and the destroy. The steps
    /// name their own players.
    MayByElse(crate::filter::PlayerRef, Box<[Vec<Effect>; 2]>),
    // #3479, appended
    /// A shield (`PreventNext` or `PreventNextFromChosenSource`) that gives the
    /// damage it covers a new recipient instead of preventing it (CR 614.9,
    /// 615.7): the permanent that made it, or the controller of the effect. An
    /// amount of `u16::MAX` is all the damage this turn.
    RedirectNext {
        /// The shield: which damage, to whom, how much.
        shield: Box<Effect>,
        /// Where the covered damage goes.
        dest: crate::shield::RedirectTo,
    },
    // #4578 (appended)
    /// An optional cast (CR 608.2g): the cast and the steps if cast, then the steps if not.
    MayCast(Box<[Vec<Effect>; 2]>),
    /// The controller may play (only cast when `.1`) the cards of `.0` in a graveyard
    /// this turn (CR 305.1, 601.3, 611.2a): "play that milled card".
    MayPlayThisTurn(ObjSet, bool),
    /// Each card in exile of `.0` gains what `.1` says for as long as it stays there (CR 400.7).
    ExiledGains(ObjSet, ExiledGain),
    /// A player may play some cards for a time ([`PlayGrant`]).
    PlayGrant(Box<PlayGrant>),
    // #4583 part 2 (appended)
    /// The controller has a rule until their next turn begins (CR 611.2a, 500.1): as
    /// [`Effect::TurnRule`], outlasting the turn. Only `Rule::Hexproof` is lowered.
    TurnRuleUntilYourNextTurn(crate::rule::Rule),
    /// A player has a static ability about players for a time ([`SeatAbility`]).
    SeatAbility(Box<SeatAbility>),
    /// The controller changes the targets of a spell or ability on the stack (CR 115.7).
    ChangeTargets(ObjRef),
    /// `.0` picks one permanent of the battlefield set `.1`; later steps read it as
    /// [`ObjRef::Picked`] (CR 608.2c, 608.2d). One pick list; no candidate, nothing chosen.
    ChoosePermanent(crate::filter::PlayerRef, ObjSet),
    // SIGN: gx-d99c #5159 list 098, appended
    /// `by` looks at the top `n` cards of `whose`'s library: known to `by` only (CR 701.20e, 401.2).
    LookAtTop {
        by: PlayerRef,
        whose: PlayerRef,
        n: Value,
    },
    /// The controller looks at a whole hand: known to them only (CR 701.20e, 402.3).
    LookAtHand(PlayerRef),
    /// The controller looks at each object of a set (e.g. face-down permanents): known to them only (CR 701.20e, 708.5).
    LookAtObjects(ObjSet),
    /// The mana the inner effect adds does not empty as steps end for the duration (CR 106.4, 500.5, 611.2a).
    AddManaPersists(Box<Effect>, crate::continuous::Duration), // SIGN gx-d99c
    /// #4390: each object of `on` has its `counter` counters doubled (CR 701.10e) or, with `.2`, all taken off (CR 122.1).
    CountersWhole(ObjSet, Counter, bool),
    /// #4578: `.0` gains control of `.1` indefinitely; `.2` runs only if control actually changes (CR 613.1b, 611.2a, 608.2b, 608.2c, 800.4b).
    GainControlThen(PlayerRef, ObjRef, Vec<Effect>),
    /// One or more of `n` options (`n` in `2..=8`) as one pick list (CR 608.2d, 700.2): `lists[m - 1]` runs for the set with bit `i` of `m` set for option `i`, so `2^n - 1` lists. SIGN gx-d99c
    ChooseSubset(Vec<Vec<Effect>>),
    // #6167 (appended)
    /// `.0` mana (2 or 3), each of a colour its controller picks as the effect resolves, no two the same: "two mana of different colors" (CR 106.1, 605.3b). The picks come one after another, each among the colours not yet taken.
    AddManaDifferent(u8),
    /// "For each colour among" the objects of a set, one mana of that colour: at most one of each (CR
    /// 105.2, 106.1).
    AddManaEachColour(ObjSet),
    // SIGN: #6318 (D-LABEL append)
    /// [`Effect::AddManaDifferent`] whose units carry a spending restriction (CR 106.1, 106.6): `mana` is 2 or 3 units of `Mana::Any`, one each, and the uses are as in an `AddManaMore`.
    AddManaDifferentMore(Box<crate::mana::ManaMore>),
    // #6821 (appended)
    /// The objects of the set don't untap during the next untap step of the controller of the spell or ability, whoever controls them then (CR 109.5, 502.3, 611.2a): that one step, once.
    SkipYourNextUntap(ObjSet),
    // #6988 (appended)
    /// One player picks cards of their own graveyard one pick after the other, no card twice, and then all of them move at once (CR 608.2c, 608.2d, 603.2c). Every pick names the same chooser, destination and `tapped`.
    ChooseCardsTogether(Vec<ChooseCards>),
    // #7293 (appended)
    /// The object is removed from combat (CR 506.4): it stops attacking, blocking or being
    /// attacked. An object that is in no combat stays as it is.
    RemoveFromCombat(ObjRef),
    // #7323 (appended)
    /// The players who control two permanents exchange control of them, with no end (CR 701.12a,
    /// 701.12b): nothing happens when either is gone or one player controls both.
    ExchangeControl(ObjRef, ObjRef),
    // #7308 (D-LABEL append)
    /// [`Effect::SkipNextUntap`] of a set that is not fixed as the effect begins: it also holds permanents that come into it before that untap step (CR 502.3, 611.2c).
    SkipNextUntapLive(ObjSet),
    // #7297, #2727 (appended)
    /// Objects are picked out of a set, by a player or at random, and kept: later instructions
    /// read them, and those not picked, as [`ObjSet::Moved`] of the ids it names (CR 608.2c, 608.2d).
    Pick(Box<Pick>),
    /// The effect, whose moved objects are kept under this id (at least [`KEPT`]): a later
    /// instruction, in the same branch or after it, reads them as [`ObjSet::Moved`] of the id
    /// (CR 608.2c). A branch not taken keeps none.
    Kept(u8, Box<Effect>),
    // #7292 (CR 608.2c, 608.2f)
    /// The body once for each object of a set: "for each creature your opponents control,
    /// create a token attached to that creature".
    ForEachObject(Box<crate::each::ForEachObj>),
    // #3479 (D-LABEL append)
    /// The next time one source would deal damage this turn, that damage is prevented
    /// or dealt to its controller instead, and what follows (CR 614.9, 615.5, 615.8).
    NextTimeFrom(Box<crate::shield::NextTime>),
    // #7304 the target must change (D-LABEL append)
    /// The controller changes the one target of a spell or ability on the stack to another
    /// legal target; with none, the target is unchanged (CR 115.7a). No choice to leave it.
    MustChangeTarget(ObjRef),
    /// Set each player's life total to `Value` (CR 119.5): a rise is a gain
    /// and a fall is a loss of the difference; the same total does nothing.
    SetLife(PlayerSet, Value),
    // fam-replace (appended)
    /// The spell or ability makes a replacement or prevention effect (CR 611.2, 614.1, 615.1).
    MakeReplacement(Box<crate::shield::MadeReplacement>),
    // SIGN: gx-5b2e, appended
    /// The player joins the body's one set of kept players (CR 608.2c, 608.2h): those a loop
    /// over the players found, or who did what it let them do. [`crate::flow::Cond::Kept`]
    /// reads it in a later loop of the same body.
    KeepPlayer(PlayerRef),
    // fam-replace (appended)
    /// If one of these permanents would leave the battlefield, it is exiled instead of put
    /// anywhere else, for as long as it is there (CR 614.1a, 611.2a).
    ExileIfLeaves(ObjSet),
    // SIGN gx-d99c, appended
    /// [`Effect::ChooseAmong`] with the named player as the one who chooses (CR 608.2d, 701.55a). In
    /// the lists "you" is still the controller of the spell or ability.
    ChooseAmongBy(PlayerRef, Vec<Vec<Effect>>),
    // fam-keywords (appended)
    /// The spell enters the battlefield with that many more counters of a kind (CR 614.1c,
    /// 614.12), whatever else gives it some. `Charge` is what sunburst puts: charge counters, or
    /// +1/+1 counters if it enters as a creature (CR 702.44a).
    SpellEntersWith(ObjRef, Counter, Value),
    // fam-replace (appended)
    /// The spell or ability makes a replacement effect that a permanent could have printed on it
    /// (CR 611.2, 614.1).
    MakePrinted(Box<crate::shield::MadePrinted>),
    // fam-counters (appended)
    /// The controller picks a kind among the counters on an object or player, and one counter of
    /// that kind is put, removed or moved (CR 122.1, 608.2d).
    PickedCounter(PickedCounter),
    // fam-periods (appended)
    /// The permanents of the set don't untap during that player's next untap step (CR 502.3, 611.2a).
    /// The set is read in that step, so it holds what came into it later (CR 611.2c).
    SkipSeatsNextUntap(PlayerRef, ObjSet),
    /// Snapshot twin of [`Effect::SkipSeatsNextUntap`]: marks the permanents in the set as the
    /// effect resolves so they don't untap during that player's next untap step, while permanents
    /// that arrive later or are blinked untap normally (CR 400.7, 502.3, 611.2c).
    SkipSeatsNextUntapSnapshot(PlayerRef, ObjSet),
    // fam-tokens (appended)
    /// Tokens that are attacking, blocking or attached to something as they enter (CR 303.4f,
    /// 508.4, 509.4), whatever makes them.
    TokensEnter(Box<crate::tokens::TokensEnter>),
    /// The body, done as many times as the number says, one after the other (CR 608.2c). The number
    /// is read once, before the first time (CR 608.2h).
    Repeat(Value, Vec<Effect>),
    /// The whole body is done again from its first effect, with no memory of the time before (CR
    /// 608.2c, 608.2h): always the last thing a pass does. With a number, the body is done at most
    /// that many times in all; the number is read once, before the first time, and 0 is no time.
    Again(Option<Value>),
    // fam-enter (appended)
    /// The permanent that the put before it in the body makes enters tapped, or with counters, if it
    /// passes a filter as it enters (CR 614.1c, 614.1d, 614.12).
    EntersWhen(Box<crate::enter::EntersWhen>),
    // fam-actions (appended)
    /// The player's life total is exchanged with another number (CR 701.12c, 701.12g): each becomes
    /// what the other was, or nothing happens (CR 701.12a).
    ExchangeLife(PlayerRef, LifeFor),
    // fam-given (appended)
    /// Each of the players gets one emblem with all of these abilities, and owns and controls it
    /// (CR 114.1, 114.2). For the controller of the effect it is [`Effect::CreateEmblem`] or
    /// [`Effect::CreateEmblemOf`].
    EmblemFor(PlayerSet, Vec<crate::ability::Ability>),
    // counters (appended)
    /// Counters are removed or moved, as many of each kind as the controller picks (CR 122.1, 122.5, 608.2d).
    PickedCounters(Box<PickedCounters>),
    /// A number of counters shared out among any number of objects (CR 608.2d).
    SharedCounters(Box<SharedCounters>),
    // fam-actions (appended)
    /// Right after the phase the turn is in, or with `after_step` the step, a part is added to it
    /// (CR 500.8 to 500.10). On a turn that isn't `whose` nothing is (CR 500.10a).
    AddPart {
        /// What is added.
        what: AddedPart,
        /// It follows the step the turn is in, not the phase.
        after_step: bool,
        /// The player who gets it; the active player where the text names nobody.
        whose: PlayerRef,
    },
    /// One player flips coins, one after the other (CR 705.1); what is counted of them is read as
    /// `Value::Bound` of [`Flips::WON`] and [`Flips::LOST`], of the latest such flips.
    FlipCoins(Box<Flips>),
    /// One player rolls dice as one instruction (CR 706.1), whose results are read as the
    /// `Value::Bound`s of [`Dice::keep`].
    RollDice(Box<Dice>),
    /// One of the two piles that a pick with `pile` made is chosen (CR 700.3).
    ChoosePile(Box<ChoosePile>),
    // numbers (appended)
    /// The object is attached to the player (CR 701.3a, 303.4b). Where it can't enchant that player, or
    /// already does, nothing happens (CR 303.4j, 701.3b).
    AttachToPlayer(ObjRef, PlayerRef),
    /// A secret choice, or the reveal of all of them (CR 101.4).
    Secret(crate::secret::Secret),
    /// The mana the inner effect adds goes to this player, who also makes its choices (CR 106.4): "that
    /// player adds {G}".
    AddManaFor(PlayerRef, Box<Effect>),
    // SIGN: gx-7c3e (appended)
    /// The mana the inner effect adds, a choice of types or a counted amount, is spent only as this says (CR 106.1, 106.4, 106.6).
    AddManaOnly(Box<Effect>, Box<crate::mana::Only>),
    /// Put a sticker on an object (CR 123.3).
    PutSticker(PutSticker),
    /// The mana the inner effect adds may be spent on anything, and does something to a spell it is spent on (CR 106.6).
    AddManaMarked(Box<Effect>, Box<crate::mana::Mark>),
    /// For each of the five colours (W U B R G), one counter of `counter` on a permanent of `on` of
    /// that colour chosen by the controller (CR 122.1, 608.2d).
    PutCountersPerColour {
        /// The battlefield set each colour's permanent is chosen from.
        on: ObjSet,
        /// The counter kind put on each chosen permanent.
        counter: Counter,
    },
    // SIGN: gx-d99c (appended)
    /// One mana of a type that the permanent just tapped for mana produced; where that is several types, the
    /// player who gets it chooses (CR 106.1b, 106.12a). Only in an ability that triggers on such a tap.
    AddManaOfTap,
    // fam-speed (appended)
    /// Reduce a player's speed by `amount`, never below `floor` (CR 702.179f): "reduce that
    /// player's speed by 1. This effect can't reduce their speed below 1."
    ReduceSpeed {
        /// The player whose speed is reduced.
        player: crate::filter::PlayerRef,
        /// How much the speed is reduced by.
        amount: Value,
        /// The lowest speed it can be reduced to.
        floor: Value,
    },
}

/// Dice that one player rolls in one instruction ([`Effect::RollDice`]).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Dice {
    /// The player who rolls (CR 706.1).
    pub who: PlayerRef,
    /// The sides of each die (CR 706.1a).
    pub sides: u16,
    /// How many dice, read once before the first (CR 608.2h).
    pub times: Value,
    /// What is kept of the results, each under a bound value's id (CR 706.4).
    pub keep: Vec<(u8, Kept)>,
}

/// What is kept of the results of [`Dice`]; a roll that is ignored counts for none (CR 706.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kept {
    /// The result of the die at this place, of a fixed number of dice.
    Nth(u8),
    /// The sum of the results.
    Total,
    /// How many different results there are.
    Different,
    /// How many results compare so with a number.
    Matching(Cmp, u16),
    /// How many results are odd (`true`) or even.
    Odd(bool),
}

/// Coins that one player flips ([`Effect::FlipCoins`]).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Flips {
    /// The player who flips, calls, and wins or loses (CR 705.2).
    pub who: PlayerRef,
    /// How many times.
    pub times: FlipTimes,
    /// The player calls each flip and wins or loses it; not where only heads and tails count, a flip
    /// that nobody wins or loses (CR 705.2).
    pub called: bool,
}

/// A put of a sticker on each of some objects ([`Effect::PutSticker`]).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PutSticker {
    /// Who chooses the sticker and pays for it: the owner of the objects, or nothing happens (CR 123.3b).
    pub who: PlayerRef,
    /// The objects.
    pub on: ObjSet,
    /// The kinds of sticker it may be, a bit each: name 0, art 1, ability 2, power and toughness 3 (CR 123.1).
    pub kinds: u8,
    /// The bound value that is the number of different vowels, Y among them, on the sticker that was put, 0 for none
    /// put; `None` when nothing reads it.
    pub vowels: Option<u8>,
}

/// How many coins are flipped ([`Flips`]).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FlipTimes {
    /// So many, read once before the first (CR 608.2h).
    Number(Value),
    /// Until the player loses one.
    UntilLost,
    /// The same, or until they choose to stop: asked after each flip they win (CR 608.2d).
    UntilLostOrStopped,
}

impl Flips {
    /// The bound value: the flips won; of flips that are not called, those that came up heads.
    pub const WON: u8 = 192;
    /// The bound value: the flips lost, or those that came up tails.
    pub const LOST: u8 = 193;
}

/// A part added to a turn ([`Effect::AddPart`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AddedPart {
    /// A beginning phase: untap, upkeep and draw steps (CR 501.1).
    Beginning,
    /// An upkeep step; after a phase, in a beginning phase without its other steps (CR 500.10).
    Upkeep,
    /// A combat phase (CR 506.1).
    Combat,
    /// An end step (CR 513.1).
    End,
}

/// What a life total is exchanged with ([`Effect::ExchangeLife`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LifeFor {
    /// The life total of this player (CR 701.12c).
    Life(PlayerRef),
    /// The power of this creature, which is then set to the life total (CR 701.12g, 613.4b).
    Power(ObjRef),
    /// Its toughness, likewise.
    Toughness(ObjRef),
}
