//! `gx-ir::arith`: the typed IR: arithmetic over numbers (CR 107.1).
//!
//! An [`Expr`] is a number computed from other numbers, the greatest or the
//! total of a characteristic over a set of objects, a count of players, or a
//! player's life total. It sits behind `Value::Expr`, so a computed number
//! is an operand wherever an amount is (an effect's amount, a comparison).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use crate::value::Value;

/// How a division rounds a fraction (CR 107.1a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Round {
    /// Toward the lower whole number; the default when the text names none.
    Down,
    /// Toward the higher whole number ("rounded up").
    Up,
}

/// A per-turn tally a player's turn history keeps (CR 500.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum History {
    /// Life gained this turn (CR 119.2).
    LifeGained,
    /// Life lost this turn (CR 119.3).
    LifeLost,
    /// Creatures that attacked this turn (CR 508.1).
    Attacked,
    /// Creatures that died this turn (CR 700.4).
    CreaturesDied,
    /// Damage dealt to the player this turn (CR 120.3).
    DamageTaken,
    /// Nonland permanents that entered this turn (CR 603.6a).
    NonlandEntered,
    // sb-run16 (IR_VERSION 207)
    /// Cards the player drew this turn, one per card (CR 121.2).
    Draws,
    // sb-run17
    /// Permanents the player controlled that left the battlefield this turn,
    /// one each (CR 400.7: revolt's "a permanent you controlled left the
    /// battlefield this turn").
    LeftBattlefield,
    // sb-run18
    /// Creatures the player controlled that left the battlefield this turn,
    /// one each (CR 400.7: "a creature you controlled left the battlefield
    /// this turn", "for each creature that left the battlefield under your
    /// control this turn").
    CreatureLeftBattlefield,
    // m1p-5c zone-change slice
    /// Creatures that died under the player's control this turn, one each:
    /// put into a graveyard from the battlefield while the player controlled
    /// them (CR 700.4: "a creature died under your control this turn").
    CreatureDiedControlled,
    /// Creatures that entered the battlefield under the player's control this
    /// turn, one each (CR 603.6a, 110.1: "a creature entered the battlefield
    /// under your control this turn").
    CreatureEntered,
    /// Combat damage dealt to a player this turn by an Assassin or a commander
    /// the player controlled (CR 702.173a, 510.2).
    FreerunningDamage,
    // #4070 (D-LABEL append)
    /// Spells the player cast this turn, one each (CR 601.2i, 500.4).
    SpellsCast,
    /// Noncreature spells the player cast this turn, one each (CR 601.2i,
    /// 205.2a, 500.4).
    NoncreatureSpellsCast,
    /// Instant and sorcery spells the player cast this turn, one each
    /// (CR 601.2i, 205.2a, 500.4).
    InstantSorcerySpellsCast,
    /// Permanents the player sacrificed this turn, one each (CR 701.21a,
    /// 500.4).
    Sacrifices,
    // #3476 (D-LABEL, appended)
    /// Crimes the player committed this turn, one each (CR 700.13, 500.4).
    Crimes,
    // #3501 (D-LABEL append)
    /// Permanent cards put into the player's graveyard this turn, one each,
    /// from any zone (CR 700.11, 500.4).
    Descended,
    // #4658 (D-LABEL append)
    /// Tokens the player created this turn, one each (CR 111.2, 500.4).
    TokensCreated,
    // SIGN: #5159 deck 094 (D-LABEL append)
    /// Spells the player cast this turn from a graveyard, one each (CR 601.2a,
    /// 601.2i, 500.4).
    CastFromGraveyard,
    /// Abilities of cards in a graveyard the player activated this turn, one
    /// each (CR 602.2, 500.4); a mana ability is not counted.
    ActivatedFromGraveyard,
    // SIGN: #5159 deck 098 (D-LABEL append)
    /// Lands the player played this turn, one each (CR 305.1, 500.4); a land
    /// put onto the battlefield by an effect is not played.
    LandsPlayed,
    // #4321 (owner decision 12-16, D-LABEL append)
    /// Cards that left the player's graveyard this turn, one each (CR 404.1,
    /// 603.10a, 500.4); a token ceasing to exist there (CR 108.2b, 111.7) and
    /// an undone cast from it (CR 601.2, 734.1) are not counted.
    LeftGraveyard,
    // fam-conditions (D-LABEL append)
    /// Dilemmas the player faced this turn, one each (CR 700.17).
    Dilemmas,
}

/// The bound number that holds the number an ability had chosen as it resolves
/// ([`Expr::PickNumber`]).
pub const CHOSEN_NUMBER: u8 = 127;

/// A number computed from other numbers (CR 107.1).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Expr {
    /// The product of two numbers ("twice X").
    Mul(Value, Value),
    /// The sum of two numbers.
    Add(Value, Value),
    /// The first minus the second; a negative result in an amount is 0 (CR 107.1b).
    Sub(Value, Value),
    /// The first divided by the second, rounded as stated (CR 107.1a); a
    /// division by zero is 0 (CR 107.2).
    Div(Value, Value, Round),
    /// The greatest value of a characteristic among a set of objects; 0 for
    /// none.
    Most(Prop, ObjSet),
    /// The total of a characteristic over a set of objects.
    Sum(Prop, ObjSet),
    /// The number of players in a set (CR 102.1).
    Players(PlayerSet),
    /// A player's life total (CR 119.1).
    Life(PlayerRef),
    /// CR 608.2h, 208.1, 202.3: a characteristic of one object, as it is now
    /// or, if it has left its zone, as it last existed.
    Of(Prop, ObjRef),
    /// CR 603.2, 120.3: the amount of the triggering damage event, summed
    /// over the group ("that much").
    EventAmount,
    /// The number of colours in a player's commanders' colour identity
    /// (CR 903.4); undefined with no commander (CR 903.4f).
    IdentityColours(PlayerRef),
    // M1L-17 (seam M1-IR2)
    /// A player's starting life total (CR 903.7, 119.1).
    StartingLife(PlayerRef),
    /// The number of opponents of the controller with more of the measure
    /// than the controller (CR 603.4).
    OpponentsWithMore(crate::flow::Measure),
    // M1L-12 (seam M1-IR2)
    /// The amount the body's effect at index `i` did, as the difference
    /// before and after it: life lost, cards drawn (CR 608.2c).
    Performed(u8),
    /// How many players the damage instruction at index `.0` dealt damage to (CR 120.3, 608.2c): of all,
    /// or whether `.1` is one.
    Hurt(u8, Option<PlayerRef>),
    /// The excess damage the body's effect at index `.0` dealt (CR 120.10, 608.2c): to target
    /// `.1`, or to every permanent together.
    Excess(u8, Option<u8>),
    /// Devotion to the colours of the mask (WUBRG bits 0-4): the mana
    /// symbols of those colours in the mana costs of permanents the
    /// controller controls (CR 700.5).
    Devotion(u8),
    // SEAM-LAY-1 (LAY-X1, seam 12-04)
    /// The number of times the source has mutated (CR 702.140c).
    TimesMutated,
    // M1P-0b (seam M1P)
    /// A tally of this turn over a set of players (CR 500.4).
    TurnHistory(PlayerSet, History),
    // RS-702-43a (rules sub-orch run 25)
    /// The number of counters of a kind the triggering object had as it last
    /// existed on the battlefield (CR 603.10a, 702.43a: "for each +1/+1
    /// counter on this"), read when its leaves-the-battlefield event occurs
    /// and carried with the trigger to resolution.
    SubjectCountersLki(crate::effect::Counter),
    // SB-COUNTS (single-blocker run 12)
    /// The number of counters of a kind (`None`: of every kind) on an object
    /// (CR 122.1, 107.3e: "for each oil counter on it", "the number of charge
    /// counters on this artifact"), as it is now or, if it has left its zone,
    /// as it last existed (CR 608.2h).
    CountersOn(Option<crate::effect::Counter>, ObjRef),
    // #3239 follow-on (M3 wave 1, D-LABEL append)
    /// The number of opponents of the controller with fewer of the measure
    /// than the controller (CR 603.4): "for each player who controls fewer
    /// creatures than you".
    OpponentsWithFewer(crate::flow::Measure),
    /// Total units of mana spent to cast the object matching `mask`
    /// (CR 601.2h, 207.2c): bits 0-4 WUBRG, bit 5 colourless (`0x3F` any),
    /// bit 6 snow-only (`0x40`).
    ManaSpent(ObjRef, u8),
    /// Units of mana spent to cast the object whose source passes the filter (CR 106.3, 601.2h): "mana from a
    /// Treasure", as the source was when it made the mana.
    ManaSpentFrom(ObjRef, Box<crate::filter::Filter>),
    /// Number of distinct colours (WUBRG, 0 to 5) of mana spent to cast the
    /// object (CR 601.2h, 105.4: converge, sunburst).
    ManaSpentColours(ObjRef),
    /// Greatest number of mana of any single colour (WUBRG) spent to cast
    /// the object (CR 601.2h, 207.2c: colourless adamant).
    ManaSpentMaxColour(ObjRef),
    // #3950 (D-LABEL append)
    /// Total number of counters of seat kind `Counter` across `PlayerSet`
    /// (CR 122.1f: a player's poison counters, or summed over a player set).
    PlayerCounters(crate::effect::Counter, PlayerSet),
    // #4251 (D-LABEL append)
    /// The number of different values of a property among a set of objects
    /// (CR 107.1: "the number of different powers among creatures you
    /// control"); no member gives 0.
    Distinct(ObjSet, DistinctProp),
    // #4400 (D-LABEL append)
    /// The permanents this turn that crossed the `edge` under the controller's
    /// control and pass `filter` (CR 603.4, 608.2h, 700.4: "a Phyrexian died
    /// under your control this turn", "an artifact entered under your control
    /// this turn"): a tally the program declares, one per distinct watch. The
    /// filter holds no controller; the count is always the controller's.
    Watched {
        /// Which crossing counts.
        edge: WatchEdge,
        /// What the permanent must be, read as it last was on the battlefield
        /// for a death and as it is just after it entered for an entry.
        filter: Box<crate::filter::Filter>,
    },
    // #3496 (D-LABEL append)
    /// The size of a player's party, 0 to 4 (CR 700.8a-c): the most creatures
    /// the player controls that fill distinct roles among Cleric, Rogue,
    /// Warrior and Wizard. A full party is `Compare(PartySize(p), Ge, 4)`.
    PartySize(PlayerRef),
    // #4666 (D-LABEL append)
    /// The number of different opponents the player attacked this turn, each
    /// once however many creatures or combat phases (CR 508.6, 500.4): a
    /// creature that attacked a planeswalker or a battle attacked no player
    /// (CR 508.1b), one put onto the battlefield attacking did not attack (CR
    /// 508.4). A player who left the game since still counts.
    OpponentsAttacked(PlayerRef),
    // #4684 (D-LABEL append)
    /// The lowest life total among the players still in the game (CR 119.1,
    /// 800.4a): a player who has left has none and is skipped. "A player has
    /// N or less life" is `Compare(LowestLife, Le, N)`.
    LowestLife,
    // #4802 (D-LABEL append)
    /// The number of times the player has cast a commander of theirs from the
    /// command zone this game (CR 903.8, 601.2i): casts, not resolutions, so a
    /// countered one counts; a cast from any other zone and a copy of a
    /// commander do not (CR 903.3); with two commanders (CR 702.124) both are
    /// added. The commander tax is two for each of them, never this count.
    CommanderCasts(PlayerRef),
    // #4256 (D-LABEL append)
    /// The most spells any one player cast in the turn before this one (CR
    /// 603.4, 601.2i): countered spells count, copies do not (CR 707.12); 0 on
    /// the first turn of the game. "If no spells were cast last turn" is
    /// `Compare(SpellsLastTurnMax, Eq, 0)`; "if a player cast two or more
    /// spells last turn" is `Compare(SpellsLastTurnMax, Ge, 2)`.
    SpellsLastTurnMax,
    // #4400 (D-LABEL append)
    /// The permanents this turn that crossed the `edge` and pass `filter`,
    /// under the control of the players `who` names (CR 603.4, 608.2h, 700.4:
    /// "a creature died this turn", "an artifact an opponent controlled
    /// entered this turn"): the sum of the controllers' watched tallies, the
    /// same tally as [`Expr::Watched`] for `One(You)`. A seat that has left
    /// still counts what it had.
    WatchedBy {
        /// Whose control: `All` or the controller's `Opponents`.
        who: PlayerSet,
        /// Which crossing counts.
        edge: WatchEdge,
        /// What the permanent must be (no controller test).
        filter: Box<crate::filter::Filter>,
    },
    // #4850 (D-LABEL append)
    /// The number of creatures that convoked the object's spell (CR 702.51c:
    /// "for each creature that convoked it"); 0 when it was not cast or
    /// convoked by none. Only an entry's counter amount reads it today.
    ConvokeCount(ObjRef),
    // #4923 (owner decision 12-15 16:46Z (5), D-LABEL append)
    /// The number of times this ability has resolved this turn, counting the
    /// resolution now (CR 603.7h, 608.2): "if this is the second time this
    /// ability has resolved this turn" is `Compare(TimesResolved, Eq, 2)`.
    /// One count for each ability of a face and each source object (CR
    /// 400.7); a copy of the ability on the stack is another ability. Only the
    /// body of a face's own activated or triggered ability reads it.
    TimesResolved,
    // #3495 (D-LABEL append)
    /// How many dungeons the player has completed this game (CR 309.7,
    /// 701.49c). The test that the player has completed one is
    /// `Compare(DungeonsCompleted(p), Ge, 1)`.
    DungeonsCompleted(PlayerRef),
    // #7332 (D-LABEL append)
    /// The controller rolls one die with this many sides, and the number is its
    /// result after every modifier (CR 706.1a, 706.2). Reading it rolls, so it
    /// stands only under `Effect::BindValue`, once; what uses the result reads
    /// the bound number. A roll that is ignored leaves no number (CR 706.6).
    RollDie(u16),
    // #7330 (D-LABEL append)
    /// Mana symbols of the colours in the WUBRG bitmask (bits 0-4) across the
    /// objects of a set (CR 700.5, Chroma): used when the set is not
    /// "permanents you control" (`Expr::Devotion` is kept for that set).
    ManaSymbols(u8, ObjSet),
    // SIGN: keyword lane, CR 701.39a (D-LABEL append)
    /// The least value of a characteristic among a set of battlefield objects (CR 701.39a,
    /// 208.1): the reverse of [`Expr::Most`], and it may be negative. With no object it is
    /// 32,767, a number no characteristic compares equal to or below.
    Least(Prop, ObjSet),
    // fam-mechanics
    /// The number of different opponents the player attacked in this combat
    /// phase's declaration (CR 702.121a, 508.6): [`Expr::OpponentsAttacked`]
    /// without the turn's other combats. It is read in the declare attackers step.
    OpponentsAttackedThisCombat(PlayerRef),
    // fam-numbers (D-LABEL append)
    /// The larger of two numbers (CR 107.1).
    Max(Value, Value),
    /// The smaller of two numbers (CR 107.1).
    Min(Value, Value),
    /// The greatest (`true`) or least (`false`) of a measure over the players
    /// `who` still in the game (CR 102.1, 800.4a): their life total, or the
    /// objects each of them controls or owns. The filter of
    /// [`Measure::Count`](crate::flow::Measure::Count) names the player as "you".
    AmongPlayers(bool, crate::flow::Measure, PlayerSet),
    // fam-numbers
    /// The X of the spell a cast trigger's event is about (CR 107.3e, 601.2b, 603.2), taken as
    /// the spell is cast; 0 for a spell with no X.
    CastSpellX,
    // fam-conditions
    /// The size of the largest group of objects of the set that share one name (CR 201.2) or one
    /// creature type (CR 205.3m).
    LargestGroup(ObjSet, DistinctProp),
    // numbers (D-LABEL append)
    /// The counters of a kind (`None`: of every kind) on all the objects of a set together
    /// (CR 122.1: "the number of +1/+1 counters on creatures you control"), each as it is now
    /// or, for a member of an event's group that left, as it last existed (CR 608.2h).
    CountersIn(Option<crate::effect::Counter>, ObjSet),
    /// The unlocked doors of the objects of a set together, two of a Room with both unlocked (CR 709.5, 709.5c).
    DoorsOf(ObjSet),
    // fam-conditions, appended
    /// How many players are of [`crate::players::Who`] (CR 603.4, 608.2h).
    PlayersWho(Box<crate::players::Who>),
    // counters, appended (D-LABEL append)
    /// The number from the first to the second that the controller chooses as this is reached
    /// (CR 107.1, 608.2d); an `Effect::BindValue` of [`CHOSEN_NUMBER`] keeps it for [`Expr::ChosenNumber`].
    PickNumber(u8, u8),
    /// "The chosen number": of the resolving ability, or the one its source chose as it entered
    /// (`crate::enter::Choose::Number`; CR 607.2d, 608.2d).
    ChosenNumber,
    // numbers, appended (D-LABEL append)
    /// The first number to the power of the second (CR 107.1), 1 for a power of 0.
    Pow(Value, Value),
    /// The players who have lost the game (CR 104.3, 800.4a), by conceding too.
    PlayersLost,
    // conditions, appended (D-LABEL append)
    /// What a count of this turn ([`Expr::TurnHistory`], [`Expr::Watched`] or [`Expr::WatchedBy`])
    /// came to in earlier turns (CR 500.1, 603.4): "if you lost life last turn". It is the whole
    /// turn's, whether the source was there or not.
    Earlier(Turns, Box<Expr>),
    // small causes, appended (D-LABEL append)
    /// A player's speed, 0 to 4; 0 for a player who has none (CR 702.179b, 702.179f).
    Speed(PlayerRef),
    /// A player's unspent mana, of every type (CR 106.4).
    Unspent(PlayerRef),
    // numbers, appended (D-LABEL append)
    /// The number of times this ability has been activated this turn (CR 602.2, 602.5b), as it
    /// resolves: counted as it is activated, so one that was countered or waits on the stack is
    /// one of them and a copy is not (CR 707.10). One count for each ability of each source
    /// object (CR 400.7). Only the body of an activated ability reads it.
    TimesActivated,
    // conditions, appended (D-LABEL append)
    /// The points of damage dealt this turn to the permanent `to` (CR 120.3, 608.2h), also once it is
    /// gone: by every source that passes `from` as it deals it, or by those that `by` controlled then.
    /// In `from`, `Filter::SameObject(ObjRef::Source)` is the damaged permanent itself.
    DealtTo {
        /// The permanent dealt the damage.
        to: ObjRef,
        /// Whose sources; `None` for everyone's.
        by: Option<PlayerRef>,
        /// What the source must be.
        from: Box<crate::filter::Filter>,
    },
    /// Of the damage the sources of the ability's controller dealt this turn (CR 120.4, 109.5, 608.2h), each
    /// source an object that the player controlled as it dealt it, also once it is gone: the number of
    /// those sources, or the most points one of them dealt.
    DealtBy {
        /// Only combat damage dealt to a player.
        combat: bool,
        /// What the source must be, as it deals the damage.
        from: Box<crate::filter::Filter>,
        /// The most points from one source; `false` for the number of sources.
        most: bool,
    },
    /// The number of creatures that crewed the permanent this turn (CR 702.122b, 702.122c), those that
    /// have left the battlefield too (CR 608.2h).
    CrewedBy(ObjRef),
    /// The number of creatures the permanent devoured as it entered (CR 702.82b), read once it has left too
    /// (CR 608.2h).
    Devoured(ObjRef),
    /// A number read of the revealed secret choices (CR 101.4).
    Secret(crate::secret::Answer),
    /// The number of permanents the filter accepts that were attached to the creature that died, just
    /// before it did (CR 603.10a). Only the body of a trigger on its death reads it.
    WereAttached(Box<crate::filter::Filter>),
    /// The colour the ability's source chose as it entered, by its place in white, blue, black, red and green
    /// (CR 105.1, 607.2d), also once the source left (CR 608.2h). A comparison with it is false when it chose
    /// none.
    ChosenColour,
    /// A number of the name stickers on an object, as they are now or as they last were (CR 123.6, 608.2h).
    NameStickers(NameStickers, ObjRef),
    /// The total power, or the total toughness, on the stickers of a power and toughness that are on the permanents
    /// the player controls (CR 123.8), an overridden one too.
    StickerTotal(Prop, PlayerRef),
    /// A per-seat value recorded as the turn began (CR 500.1, 608.2h): life total, cards in hand,
    /// untapped lands controlled (before the untap step), or whether the seat was the monarch (CR 726.2).
    AtTurnStart(TurnStart, PlayerRef),
    /// Instant and sorcery spells cast this turn before the spell a cast trigger is about
    /// (CR 601.2i, 608.2h): by all players when `all_players`, else by the trigger's controller.
    CastInstantsBefore {
        /// Whether every player's casts count; `false` for the trigger controller's alone.
        all_players: bool,
    },
    /// The times the card this object is has been cast from the command zone
    /// this game, read from its slot's commander marker (CR 903.8, 601.2i).
    CommanderCastsOf(ObjRef),
    /// How many modes the controller of the object, a spell on the stack, chose for it (CR 700.2, 700.2d): one
    /// chosen twice counts twice, one that another player chose does not count (CR 700.2e).
    ModesChosen(ObjRef),
}

/// What [`Expr::AtTurnStart`] records for each seat as the turn begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TurnStart {
    /// The seat's life total (clamped at 0 for positive-only uses, CR 107.1b).
    Life,
    /// The number of cards in the seat's hand.
    CardsInHand,
    /// The number of untapped lands the seat controlled (before the untap step, CR 502.1).
    UntappedLands,
    /// 1 if the seat was the monarch, else 0 (CR 726.2).
    Monarch,
}

/// What [`Expr::NameStickers`] counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NameStickers {
    /// The stickers.
    All,
    /// Those with that many letters or more.
    Longer(u8),
    /// Those with that many letters or fewer.
    Shorter(u8),
    /// How often that capital letter is on them.
    Letter(u8),
}

/// The turns [`Expr::Earlier`] looks back on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Turns {
    /// The turn just before this one, whoever took it.
    Last,
    /// The turns since the counted player's own last turn ended, this one left out: 1 when it
    /// happened in any of them, else 0.
    SinceTheirs,
    /// Every turn of the game so far, this one with them (CR 104.1): asked as "at least once" and "never".
    Game,
}

/// The crossing a [`Expr::Watched`] tally counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WatchEdge {
    /// A permanent entering the battlefield (CR 603.6a).
    Entered,
    /// A permanent put into a graveyard from the battlefield (CR 700.4).
    Died,
    // #4402 (D-LABEL append)
    /// A creature declared as an attacker (CR 508.1a, "you attacked with a
    /// token this turn"): counted as the attackers are declared, as it was
    /// then (CR 608.2h); one put onto the battlefield attacking was not
    /// declared (CR 508.4) and never counts.
    Attacked,
    // #5512 (owner decision 12-15, D-LABEL append)
    /// A token created and put onto the battlefield (CR 111.2, 603.6a: "the
    /// Treasure tokens you created this turn"): counted once for the player
    /// whose effect created it, whoever the token enters under, as it enters.
    /// A copy of a permanent spell that becomes a token is not created
    /// (CR 608.3f, 707.10f).
    Created,
    // fam-records (D-LABEL append)
    /// A spell cast (CR 601.2i, "the red spells you cast this turn"): counted
    /// for its caster, as it was when it became cast (CR 608.2h). A copy put
    /// onto the stack is not cast (CR 707.10).
    Cast,
    /// A card discarded (CR 701.9a, "the cards you've discarded this turn"): counted for the
    /// player who discarded it, as it was in that player's hand.
    Discarded,
    /// A permanent sacrificed (CR 701.21a, "if you've sacrificed an artifact this turn"): counted
    /// for its controller, who alone can sacrifice it, as it last existed on the battlefield.
    Sacrificed,
    /// A card put into a graveyard from anywhere (CR 404.1, "if a creature card was put into your
    /// graveyard from anywhere this turn"): counted for the graveyard's owner, as the card is
    /// there. A token is no card (CR 111.7).
    PutIntoGraveyard,
    /// A permanent that left the battlefield (CR 603.6c), wherever it went: counted for its
    /// controller, as it last existed there (CR 608.2h), a token included.
    LeftBattlefield,
    /// The same of one that went to this zone (CR 400.7): "creatures an opponent controlled that were exiled".
    LeftTo(crate::filter::Zone),
    /// A land the player played (CR 305.1), from any zone: `Filter::CastFrom` asks for it.
    LandPlayed,
    /// The points of energy the player paid or lost (CR 107.14, 122.1).
    EnergyLost,
    /// The points of combat damage dealt to a player (CR 120.3, 510.2) by a source that passes the
    /// filter as it deals it: counted for the player dealt the damage.
    CombatDamage,
    /// The points of any other damage dealt to a player (CR 120.2b), as `CombatDamage` counts.
    NoncombatDamage,
    /// A permanent other than the source entering the battlefield (CR 603.6a, "another creature
    /// entered"): counted as `Entered` is, less the source's own entry (CR 400.7).
    AnotherEntered,
    // fam-conditions (D-LABEL append)
    /// Counters of any kind put on an object (CR 122.6), those it enters with included (CR 122.6a):
    /// each counts for the player who puts it, the object as it is with them.
    CountersPut,
    /// +1/+1 counters, counted as `CountersPut` are.
    PlusOnePut,
    /// A player scried (CR 701.22d); a scry of 0 is none (CR 701.22b).
    Scried,
    /// A player surveilled (CR 701.25d); a surveil of 0 is none (CR 701.25c).
    Surveilled,
    /// An upkeep step of the player began (CR 503.1), an added one too (CR 500.9).
    UpkeepBegan,
    /// An object moved into the zone `to`, from the zone `from` or from any other (CR 400.7):
    /// counted for its owner (CR 400.3), as it last was in the zone it left (CR 608.2h).
    Moved {
        /// The zone it left; `None` for any.
        from: Option<Zone>,
        /// The zone it was put into.
        to: Zone,
    },
    /// A card a player cycled (CR 702.29a, 702.29c), typecycling included (CR 702.29f), as it was in their
    /// hand.
    Cycled,
    /// A player investigated (CR 701.16a), each time they did.
    Investigated,
    /// Damage dealt to a permanent (CR 120.3): its points are kept on that permanent, apart for each
    /// controller of a source, and read by [`Expr::DealtTo`] alone. The filter is asked of the source.
    DealtToPermanent,
    /// Damage dealt by a source, or with `combat` only combat damage to a player: its points are kept on
    /// that source, apart for each player who controlled it, and read by [`Expr::DealtBy`] alone.
    DealtBySource {
        /// Only combat damage dealt to a player.
        combat: bool,
    },
    /// Excess damage dealt to a permanent (CR 120.10), once each time it is dealt some: counted for the
    /// player who controlled the permanent then. The filter is asked of the permanent.
    ExcessDealt,
    /// A loyalty ability a player activated (CR 606.2, 602.2a), whatever its cost and effect.
    LoyaltyActivated,
    /// An exhaust ability a player began to activate (CR 702.177b), a mana ability too.
    ExhaustBegun,
    /// An extra turn of a player that began (CR 500.7); one that was skipped did not (CR 500.11).
    ExtraTurnBegan,
    /// The spells a player cast, as [`WatchEdge::Cast`] counts them, by what they come to together
    /// and not by their number.
    CastOf(Together),
    /// An Attraction a player visited (CR 701.52a), each once however often it was visited.
    Visited,
    /// The points of noncombat damage dealt to anything (CR 120.2b): counted for the player who controlled
    /// the source as it was dealt (CR 608.2h). The filter is asked of the source then.
    NoncombatDealtBy,
    /// A permanent a player turned face up (CR 116.2b): by the special action, or by a spell or an ability, of which
    /// its controller follows the instructions (CR 608.2c). Whose permanent it is isn't asked, and the filter is any.
    TurnedUp,
    /// A time an opponent of the player became the monarch, which they weren't (CR 726.3); the filter is any.
    OpponentCrowned,
    /// The points of combat damage dealt to any player (CR 510.2, 702.76a): counted for the player who
    /// controlled the source as it dealt that damage (or last did, CR 608.2h). The filter is asked of the source then.
    CombatDealtByPlayer,
    /// A permanent destroyed (CR 701.8a) by a spell or ability an opponent of its controller controlled: counted
    /// for that controller, as it last existed on the battlefield (CR 608.2h), wherever it went.
    DestroyedByOpponent,
    /// A declaration of attackers (CR 508.1). The filter asks the total power of the creatures declared, as its power.
    AttackPower,
}

/// What the spells a player cast this turn come to (CR 601.2i), each as it became cast.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Together {
    /// Their total mana value (CR 202.3, 202.3e).
    TotalValue,
    /// The greatest mana value among them; 0 with none.
    GreatestValue,
    /// The number of different card types they have (CR 205.2a).
    CardTypes,
}

/// The property whose different values [`Expr::Distinct`] counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DistinctProp {
    /// Power as it is after every effect (CR 208.1, 613); a negative one is a
    /// value like any other.
    Powers,
    /// The basic land types among the objects (CR 305.6): the five, one land
    /// can add several.
    BasicLandTypes,
    /// The card types among the objects (CR 205.2a), as printed for a card
    /// in a graveyard.
    CardTypes,
    /// The permanent types among the objects (CR 110.4, 205.2a): the six, one
    /// object can have several and the rest count for none.
    PermanentTypes,
    /// The colours among the objects, 0 to 5 (CR 105.2): colourless is none.
    Colours,
    // #4251 (D-LABEL append)
    /// The names among the objects (CR 201.2): an object with no name counts
    /// for nothing, two objects of one name count once (a token of one kind
    /// shares its name, CR 111.4).
    Names,
    // fam-numbers
    /// The mana values among the objects (CR 202.3): a land's 0 is one of them.
    ManaValues,
    /// The creature types among the objects (CR 205.3m), each one an object has.
    CreatureTypes,
    /// The colour pairs of the objects that are exactly two colours (CR 105.5).
    ColourPairs,
    /// The kinds of counters on the objects (CR 122.1).
    CounterKinds,
    /// The planeswalker types among the objects (CR 205.3j), each one an object has.
    PlaneswalkerTypes,
    /// The names of the unlocked doors of the objects (CR 709.5, 709.5j).
    DoorNames,
    /// All the card types of one object together (CR 205.2a): two objects have the same only when
    /// each card type of one is one of the other.
    CardTypeSets,
}
