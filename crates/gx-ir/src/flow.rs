//! `gx-ir::flow`: the typed IR: conditions an instruction or a trigger
//! tests (CR 608.2c, 603.4).
//!
//! A [`Cond`] is read by `Effect::If` (which branch runs, CR 608.2c) and
//! by `Effect::Intervening` (an intervening "if", tested when the event
//! occurs and again on resolution, CR 603.4; or, wrapped in
//! [`Cond::OnEvent`], a condition of the trigger event itself, tested only
//! when the event occurs, CR 603.2).
//! The lowering and the routine shapes are the flow family's
//! (`gx-front::lower::flow`, `gx-compile::routine::flow`).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::ability::Step;
use crate::arith::History;
use crate::effect::Counter;
use crate::filter::{Filter, ObjRef, PlayerRef, Prop, Zone};
use crate::value::{Cmp, Value};

/// A condition tested when the instruction runs (CR 608.2c) or when a
/// trigger's event occurs (CR 603.4).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Cond {
    /// left cmp right (CR 107.1); "you control N or more X" lowers to
    /// `Compare(Count(X you control), Ge, N)`.
    Compare(Value, Cmp, Value),
    /// The object passes the filter now ("if it's a creature"); a gone
    /// object fails (CR 608.2b).
    Is(ObjRef, Filter),
    /// The condition does not hold.
    Not(Box<Cond>),
    /// Every condition holds.
    All(Vec<Cond>),
    /// At least one condition holds.
    Any(Vec<Cond>),
    /// A condition of a trigger event ("whenever a land enters, if it is
    /// your turn" read as one event, CR 603.2): tested when the event
    /// occurs and never again on resolution. Only as the whole condition
    /// of a triggered ability's leading `Effect::Intervening`, or as a member of its [`Cond::All`].
    OnEvent(Box<Cond>),
    /// The `n`th payment of the ability was made (CR 118.1, 608.2c).
    Paid(u8),
    /// The source spell (or permanent it became) was kicked (CR 702.33d, 702.33e).
    Kicked,
    /// The source was kicked with its `n`th kicker cost (`n` 0 or 1, in card
    /// order), CR 702.33b, 702.33f.
    KickedWith(u8),
    /// The source spell, or the permanent it became, had its gift promised
    /// (CR 702.174k).
    GiftPromised,
    // M1L-17 (seam M1-IR2)
    /// Some opponent of the controller has more of the measure than the
    /// controller (CR 603.4): more life, or more objects passing a filter.
    OpponentHasMore(Measure),
    /// The player has the designation: is the monarch, has the initiative, the city's blessing
    /// or an enduring story (CR 726.2, 727.2, 702.131d, 702.195b, 603.4).
    Holds(crate::filter::SeatDesignation, PlayerRef),
    /// The controller controls an object passing the filter whose property
    /// is the greatest among all battlefield objects passing it, or tied
    /// (CR 603.4, 202.3).
    HighestAmong(Prop, Filter),
    // M1L-22 (seam M1-IR2)
    /// The trigger's event subject, as it last existed, had a counter on it
    /// (CR 603.10a, 603.4).
    SubjectHadCounters,
    // M1Z-13 (seam M1Z-3)
    /// The object the trigger's event is about passes the filter, read as it
    /// was when the event occurred (CR 603.2, 608.2h).
    EventSubjectIs(Filter),
    // M1Z-8 (seam M1-combat)
    /// The game is in this step (CR 500.1): "when this enters during the
    /// declare attackers step", wrapped in [`Cond::OnEvent`] so it is tested
    /// when the event occurs (CR 603.2, 603.4).
    DuringStep(Step),
    // M1P-0b (seam M1P)
    /// The player is the active player (CR 102.1).
    ActivePlayerIs(PlayerRef),
    /// The two are one player (CR 102.1): asked of each player of a loop for "each other player" than one
    /// that an event names.
    SamePlayer(PlayerRef, PlayerRef),
    // M1P-5c (this chunk, IR_VERSION 48)
    /// Some opponent of the controller has a this-turn tally that compares
    /// as stated with the number: "an opponent was dealt 7 or more damage
    /// this turn" (CR 102.2, 120.3a, 500.4). The number is read once, for the
    /// controller.
    OpponentHistory(History, Cmp, Value),
    // rules r22 (IR 93)
    /// The trigger's event subject, as it last existed, had a number of
    /// counters of one kind that compares as stated with the number (CR
    /// 603.10a, 603.4, 122.1): "if it had no +1/+1 counters on it" is
    /// `(PlusOne, Eq, 0)`. Tested when the event occurs.
    SubjectCounters(Counter, Cmp, u8),
    // CEN-5b (rules sub-orch run 24, IR_VERSION 153)
    /// This permanent came under its controller's control since the
    /// beginning of that player's last upkeep, and its echo has not been asked
    /// for since (CR 702.30a). Only as a triggered ability's leading
    /// `Effect::Intervening`; on resolution it reads "still on the
    /// battlefield under this ability's controller" (CR 603.4).
    EchoDue,
    // Rules sub-orch run 32 (IR_VERSION 191)
    /// The source's spell, or the permanent it became, was cast for this
    /// alternative cost (CR 118.9, 601.2b): "if its evoke cost was paid"
    /// (CR 702.74a).
    AltCostPaid(crate::casting::AltCost),
    // #2393 renown (D-LABEL append)
    /// The source is renowned (CR 702.112b, 603.4): "if it isn't renowned" is
    /// `Not(Renowned)`. Tested when the event occurs and again on resolution.
    Renowned,
    // #2362 dethrone (D-LABEL append)
    /// The source's defending player (CR 506.2) has the most life of the
    /// players still in the game, or is tied for it (CR 702.105a, 119.1):
    /// "attacks the player with the most life or tied for most life". Tested
    /// when the event occurs; false for a source that attacks no player.
    DefenderHasMostLife,
    // #3947 Max speed (D-LABEL append)
    /// The player has max speed (`speed >= 4`, CR 702.179e, 603.4).
    MaxSpeed(PlayerRef),
    // #3950 (D-LABEL append)
    /// Some living opponent has seat counters of kind `Counter` comparing as
    /// stated with `Value` (CR 122.1f, 102.2, 800.4a; `OpponentCounters(Poison, Ge, Fixed(3))`).
    OpponentCounters(Counter, Cmp, Value),
    // #2733 (D-LABEL append)
    /// The source's spell, or the permanent it became, was cast (`None`) or
    /// cast from that zone (`Some`: hand, graveyard or exile; CR 601.2a,
    /// 603.4): "if you cast it from your hand". A copy or a permanent put onto
    /// the battlefield was not cast (CR 707.10, 400.7). Tested when the event
    /// occurs and again on resolution; the caster is not recorded, so "you" is
    /// the controller.
    SourceCast(Option<Zone>),
    // #4664 (D-LABEL append)
    /// The spell the trigger event names was cast from that zone (CR 601.2a,
    /// 603.2): "whenever a player casts a spell from exile". A condition of
    /// the event, wrapped in [`Cond::OnEvent`]: asked as the spell is cast and
    /// not again (it is not an intervening "if"). A copy is not cast
    /// (CR 707.10), so no event names it.
    SpellCastFrom(Zone),
    // #4684 (D-LABEL append)
    /// Some opponent of the controller still in the game has a count of
    /// objects passing the filter (read for that opponent as "you": the
    /// cards in their hand or graveyard, the permanents they control) that
    /// compares as stated with the number (CR 102.2, 402.3, 800.4a): "if an
    /// opponent has no cards in hand" is `(hand, Eq, Fixed(0))`. One
    /// opponent's count, never the sum of them; a seat that left has none.
    OpponentCount(Filter, Cmp, Value),
    // #2378 (D-LABEL append)
    /// The game's day and night designation is this one (CR 732.1): "if it's
    /// neither day nor night", "if it's night". Read when the instruction
    /// runs, never earlier.
    DayNight(DayNight),
    // #5252 (D-LABEL append)
    /// The controller flips a coin, calling heads, and wins the flip (CR
    /// 705.2): flipped as the condition is tested, so once per test.
    FlipWon,
    // #4969 tribute (D-LABEL append)
    /// The source entered with tribute (CR 702.104a) and the opponent chosen
    /// as it entered did not have it enter with the counters (CR 702.104b):
    /// "if tribute wasn't paid". Tested when the event occurs; the answer is
    /// fixed once the permanent is on the battlefield, so resolution asks
    /// nothing again.
    TributeNotPaid,
    // #5513 (D-LABEL append)
    /// The source's attacked player (CR 506.2; never a planeswalker's
    /// controller or a battle's protector, CR 508.1b) has a count of objects
    /// passing the filter (read for that player as "you": permanents they
    /// control, or cards in a hidden zone they own) comparing as stated with
    /// the number (CR 508.3a, 603.2). Tested when the attack is declared;
    /// false when the source attacks no player.
    DefenderCount(Filter, Cmp, Value),
    // SIGN: #3247 (D-LABEL append)
    /// The player controls a creature that attacks the player the source Aura
    /// is attached to (CR 508.1b, 303.4, 701.3a): "each opponent attacking that
    /// player", with the player a loop binds. Read as the instruction runs; false
    /// when the source is attached to no player.
    AttacksEnchanted(PlayerRef),
    // SIGN: gx-a4e7 #7333, appended
    /// The player flips a coin, calling heads, and wins the flip (CR 705.2):
    /// flipped as the condition is tested, so once per test. Used when the
    /// flipper is not the ability's controller (`Cond::FlipWon` is kept for
    /// the controller so existing programs stay unchanged).
    FlipWonBy(PlayerRef),
    // SIGN: gx-a4e7 #7326, appended
    /// The spell the trigger event names was cast from its caster's zone
    /// (hand, graveyard, or library; CR 601.2a, 603.2, 108.3): both the cast
    /// zone and that the spell's owner is its caster (its controller on the
    /// stack). Wrapped in [`Cond::OnEvent`], optionally under [`Cond::Not`]
    /// for "from anywhere other than its caster's hand".
    SpellCastFromCaster(Zone),
    // SIGN: #7300, appended
    /// The library was searched by the search instruction before this one in the same body
    /// (CR 701.23a, 701.24a, 608.2c): what a [`crate::library::SearchZones`] with `asked` was
    /// answered, and always so after any other search, whatever was found.
    LibrarySearched,
    // SIGN: gx-c7e4, appended
    /// The game is in the combat phase, from beginning of combat through end of
    /// combat (CR 506.1).
    DuringCombat,
    // SIGN: gx-5b2e, appended
    /// The player is in the set [`crate::effect::Effect::KeepPlayer`] filled earlier in the
    /// same body (CR 608.2c, 608.2h).
    Kept(PlayerRef),
    // fam-keywords, appended
    // fam-periods
    /// A part of the turn, in the turns named, "you" being the controller
    /// (CR 500.1, 102.1, 603.4): "if it's the first combat phase of the turn".
    During(crate::casting::Period, crate::casting::Turns),
    // fam-conditions, appended
    /// Some player is one of [`crate::players::Who`] (CR 603.4, 608.2h).
    SomePlayer(Box<crate::players::Who>),
    // fam-triggers, appended
    /// A spell or ability causes the trigger event: its cost or its effect does it (CR 608.2, 601.2h,
    /// 614.6). Who controls it, and what the spell must be. Wrapped in [`Cond::OnEvent`].
    Caused(CausedBy, Option<Box<Filter>>),
    // fam-seats, appended
    /// The player has more of the measure than each other player still in the game, no tie
    /// (CR 102.1, 603.4, 608.2h).
    Leads(PlayerRef, Measure),
    // fam-actions, appended
    /// The permanent that became tapped is being declared as an attacker (CR 508.1, 508.1f). Only a
    /// condition of a trigger on that event; no resolving ability stands in a declaration.
    DeclaredAttacker,
    // numbers, appended
    /// It is your turn, and one of the first so many you have begun this game (CR 500.1, 102.1).
    FirstTurns(u8),
    // fam-triggers, appended
    /// The card drawn is the first its player draws in that player's own draw step (CR 504.1, 121.2):
    /// asked of a draw as it happens, in [`Cond::OnEvent`].
    FirstStepDraw,
    // fam-conditions, appended
    /// The number is prime (CR 107.1): a whole number above 1 that only 1 and itself divide.
    Prime(Value),
    // SIGN: gx-d99c, appended
    /// The action can be done as the condition is tested, whether or not anyone is asked to (CR 118.3, 608.2d):
    /// "if you do" and "if you don't" after an action (CR 118.12).
    Can(Box<crate::effect::Effect>),
    // SIGN: gx-d99c, appended
    /// The player could cast a sorcery now: their own main phase and an empty stack (CR 307.1, 307.5).
    SorceryTime(PlayerRef),
    // Standard rest, appended
    /// You are activating a craft ability (CR 602.2, 702.167a): asked as the event occurs, in [`Cond::OnEvent`].
    Crafting,
    /// The source spell (or permanent it became) was cast by its controller, from `z` if named
    /// (CR 601.2a, 603.4, 112.2): false when cast by another player (`CAST_BY_OTHER`).
    SourceCastByYou(Option<Zone>),
    /// The player (`EventSubject`) declared an attacker against `You` (or a planeswalker `You`
    /// controlled, when `walkers`) this turn (CR 508.1, 508.4).
    PlayerAttackedYou {
        /// Whether attacking a planeswalker `You` control counts beside attacking `You`.
        walkers: bool,
    },
}

/// Who controls the spell or ability of a [`Cond::Caused`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CausedBy {
    /// Any player.
    Anyone,
    /// The controller.
    You,
    /// An opponent.
    Opponent,
    /// The player the event names ("causes its controller to shuffle").
    EventPlayer,
    /// Anything or nothing, but not a player who plays the land that enters ("without being played", CR 305.4).
    AnythingButPlay,
}

/// The game's day and night designation (CR 732.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DayNight {
    /// Neither: the game starts so (CR 732.1) and stays so until a card
    /// makes it day or night.
    Neither,
    /// It is day.
    Day,
    /// It is night.
    Night,
}

/// What a player has more of than another (CR 603.4): their life total, or
/// the number of objects passing a filter they control.
///
/// Grown only by appending variants (additive IR).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Measure {
    /// The life total (CR 119.1).
    Life,
    /// The number of objects passing the filter the player controls, or for
    /// a hidden zone in the filter, the player owns.
    Count(Filter),
    /// The player's speed, 0 for a player who has none (CR 702.179b, 702.179f).
    Speed,
}
