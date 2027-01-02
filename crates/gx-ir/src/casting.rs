//! `gx-ir::casting`: the typed IR: ways to cast a spell other than the printed one (CR 601.2b, 601.2f, 118.9, 702.34a).
//!
//! A [`Casting`] is one ability of a card that changes how it is cast: it
//! may be cast from its owner's graveyard for another cost and exiled
//! afterwards (flashback, CR 702.34a), it may be cast from there at its own
//! cost while its controller controls a permanent with a subtype (CR 601.3,
//! 113.6), it costs less (CR 601.2f, 118.7), it costs more mana (an
//! additional cost, CR 601.2b), or its controller may pay an alternative cost
//! instead of its mana cost (CR 118.9); or it may be cast only from its
//! caster's `n`-th turn on (CR 601.3, 117.1a). Amounts are constants; an amount
//! that counts, a cost with a part that is not mana (nor, for an alternative
//! cost, one tap of untapped permanents) and a condition on the way to cast
//! other than the turns-begun restriction are refused when lowering.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::effect::Mana;

/// Mana moved by a cost: `None` is generic mana, `Some` a coloured type;
/// counts are constants (the same shape as a cost modifier's pips).
pub type Pips = Vec<(Option<Mana>, u8)>;

/// The cost of a flashback permission (CR 702.34a).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FlashCost {
    /// A mana cost written on the card ("Flashback {3}{R}").
    Mana(Pips),
    /// The card's own mana cost ("Flashback: its mana cost").
    Printed,
    // #2913 slice C (D-LABEL append)
    /// CR 702.34a, 118.3, 601.2h: a written cost whose parts are one `Mana`
    /// part and one fixed life payment ("Flashback {2}{R}, Pay 3 life"). The
    /// life is paid only when the permission is used.
    Cost(Box<crate::cost::Cost>),
}

/// The alternative cost a question names: "if its evoke cost was paid" (CR 118.9, 601.2b).
/// Another alternative cost paid for the same spell is no answer to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AltCost {
    /// CR 702.74a.
    Evoke,
    /// CR 702.176a.
    Impending,
    /// CR 702.109a.
    Dash,
    /// CR 702.152a.
    Blitz,
    /// CR 702.185a.
    Warp,
    /// CR 702.190a.
    Sneak,
    /// CR 702.137a.
    Spectacle,
    /// CR 702.117a.
    Surge,
    /// CR 702.173a.
    Freerunning,
    /// CR 702.188a.
    WebSlinging,
    /// CR 702.96a.
    Overload,
    /// CR 702.148a, and awaken's branch (CR 702.113a).
    Cleave,
    /// CR 702.138a.
    Escape,
    /// CR 702.187a.
    Mayhem,
    /// CR 702.35a.
    Madness,
    /// CR 702.143c: the card was foretold, whatever was paid to cast it.
    Foretell,
    /// No cost, as that: it was cast from a graveyard as its own permission says (CR 601.3).
    OwnYard,
    /// CR 702.76a.
    Prowl,
}

/// One way to cast, for the card that has it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Casting {
    /// CR 702.34a: its owner may cast it from their graveyard for `FlashCost`
    /// and it is exiled when it leaves the stack.
    Flashback(FlashCost),
    /// CR 601.2f, 118.7: this spell costs this much less to cast, from
    /// wherever it is cast.
    ReduceSelf(Pips),
    /// CR 601.2b, 601.2f: this spell costs this much more mana to cast.
    AdditionalMana(Pips),
    /// CR 702.41a: this spell costs {1} less to cast for each permanent of this
    /// card type its caster controls.
    Affinity(crate::filter::CardType),
    /// CR 702.33a, 702.33b: optional additional kicker mana cost paid at most once.
    Kicker(Pips),
    /// CR 601.2f, 118.7a: this spell costs {1} less to cast for each point of
    /// total power of the permanents of this card type its caster controls.
    ReduceByPower(crate::filter::CardType),
    /// CR 702.33c: optional additional mana cost paid any number of times
    /// (multikicker).
    Multikicker(Pips),
    /// CR 702.51a: each creature tapped while casting this spell pays for {1}
    /// or one mana of that creature's colour.
    Convoke,
    /// CR 702.126a: each artifact tapped while casting this spell pays for {1}.
    Improvise,
    /// CR 702.41a, 205.3: this spell costs {1} less to cast for each permanent
    /// with this subtype its caster controls.
    AffinitySubtype(String),
    /// CR 601.2b, 118.9: its controller may pay this cost instead of its mana
    /// cost; each part is mana or a tap of untapped permanents they control.
    AlternativeCost(Box<crate::cost::Cost>),
    /// CR 601.3, 117.1a: the caster may cast it only from their `n`-th turn on
    /// (the turns begun count of the seat that casts it).
    OnlyAfterTurn(u8),
    /// CR 702.33a, 118.3: an optional additional kicker cost paid at most
    /// once, with a part that is not mana (a sacrifice of permanents its
    /// caster controls); a mana part, if any, is one `Mana` part. Every part
    /// is paid while casting (CR 601.2h).
    KickerCost(Box<crate::cost::Cost>),
    /// CR 601.2b, 601.2h, 118.8: a required additional cost with a part that is
    /// not mana: one discard or one sacrifice of permanents its caster
    /// controls, beside at most one `Mana` part. Every part is paid while
    /// casting, and the spell cannot be cast if it cannot be paid.
    AdditionalCost(Box<crate::cost::Cost>),
    /// CR 601.2f, 118.7a: this spell costs {1} less to cast for each object in
    /// the set, counted as costs are determined. The compiler takes the
    /// battlefield of every controller, or the caster's graveyard, filtered
    /// by card types.
    ReduceByCount(Box<crate::filter::ObjSet>),
    // M1P-13b (IR_VERSION 60)
    /// CR 601.2f, 118.7, 118.9: the way to cast applies only while the
    /// condition holds as the total cost is determined: "this spell costs
    /// {1} less to cast if you control a Wizard".
    If(Box<crate::flow::Cond>, Box<Casting>),
    // CHUNK-m1plus-costs3 (IR_VERSION 81)
    /// CR 601.3c, 702.8a: its caster may cast it as though it had flash by
    /// paying these pips more as an additional cost; the surcharge is paid
    /// only when the permission is used ("You may cast this spell as though
    /// it had flash if you pay {2} more to cast it").
    FlashFor(Pips),
    /// CR 601.2b, 107.3a: the X announced can't be greater than the greatest toughness among creatures its caster
    /// controls.
    XAtMostToughness,
    /// CR 601.3c, 702.8a: [`FlashFor`](Self::FlashFor) for a cost that is no mana ("if you behold a Dragon as an
    /// additional cost to cast it").
    FlashWith(Box<crate::cost::CostPart>),
    // Rules chunk r33 (IR 199, D-LABEL)
    /// CR 702.109a: dash's rider on the face's one alternative cost: "If
    /// this spell's dash cost was paid, return the permanent this spell
    /// becomes to its owner's hand at the beginning of the next end step"
    /// and "As long as this permanent's dash cost was paid, it has haste".
    /// The cost itself is the face's [`Casting::AlternativeCost`].
    DashRider,
    /// CR 702.152a: blitz's rider on the face's one alternative cost: "If
    /// this spell's blitz cost was paid, sacrifice the permanent this spell
    /// becomes at the beginning of the next end step" and "As long as this
    /// permanent's blitz cost was paid, it has haste"; its "When this
    /// creature dies, draw a card" is a triggered ability of its own.
    BlitzRider,
    // Rules chunk r36 (IR 206, D-LABEL)
    /// CR 702.27a: buyback's rider on the face's one kicker-shaped optional
    /// additional cost: "If the buyback cost was paid, put this spell into
    /// its owner's hand instead of into that player's graveyard as it
    /// resolves." The cost itself is the face's one [`Casting::Kicker`] or
    /// [`Casting::KickerCost`], compiled before it.
    BuybackRider,
    /// CR 702.66a: each card exiled from the caster's graveyard while casting
    /// this spell pays for {1}.
    Delve,
    /// CR 702.185a: warp's rider on the face's one alternative cost: offered
    /// only from the hand, and if paid, exiles the permanent this spell
    /// becomes at the beginning of the next end step with permission for its
    /// owner to cast it from exile on a later turn. The cost itself is the
    /// face's [`Casting::AlternativeCost`].
    WarpRider,
    /// CR 702.81a: its owner may cast it from their graveyard by discarding a
    /// land card as an additional cost to cast it; it is not exiled when it
    /// leaves the stack.
    Retrace,
    // #3942 (D-LABEL append)
    /// CR 702.96a: overload alternative mana cost paid instead of the spell's
    /// mana cost (CR 118.9, 601.2b).
    Overload(Pips),
    /// CR 702.148a: cleave alternative mana cost paid instead of the spell's
    /// mana cost (CR 118.9, 601.2b).
    Cleave(Pips),
    /// CR 702.42a: entwine optional additional cost (mana and/or sacrifice)
    /// paid to choose all modes of a modal spell instead of its normal mode
    /// count (CR 118.8, 601.2b).
    Entwine(Box<crate::cost::Cost>),
    /// CR 601.3, 508.1: cast only during the declare attackers step, and only
    /// if a creature was declared as an attacker against the caster in it.
    OnlyWhenAttacked,
    /// Jump-start (CR 702.133a): a graveyard cast for the card's own cost plus
    /// one discard of any card; wherever the spell would go from the stack, it
    /// goes to exile.
    JumpStart,
    // #4858 (D-LABEL append)
    /// CR 702.125a, 702.125b: this spell costs this much less to cast for each
    /// opponent its caster has; a player who has left the game is not one.
    ReducePerOpponent(Pips),
    /// Escape (CR 702.138a): its owner may cast it from their graveyard for
    /// this cost, mana and one move of other graveyard cards to exile; the
    /// spell is not exiled after, and what enters came by escape (CR 702.138b).
    Escape(Box<crate::cost::Cost>),
    // SIGN: #5159 deck 094 (D-LABEL append)
    /// CR 601.3, 118.9: its owner may cast it from their graveyard for this
    /// cost instead of its mana cost, mana and one other part (a sacrifice,
    /// say); unlike escape the permanent is not marked, and the spell is not
    /// exiled after.
    YardCost(Box<crate::cost::Cost>),
    /// CR 506.8, 506.8a-506.8e: cast only during this combat timing window (#4924 D-LABEL).
    OnlyCombatWindow(CombatWindow),
    // #3496 (D-LABEL append)
    /// CR 601.2f, 118.7a: this spell costs {1} less to cast for each unit of
    /// the value, counted as the total cost is determined. The compiler
    /// serves the size of its caster's party (CR 700.8) and refuses any other
    /// value by name.
    ReduceByValue(crate::value::Value),
    // #5760 (D-LABEL append)
    /// CR 601.2c, 601.2f, 118.9d: an additional cost paid once for each chosen
    /// target past `beyond` (`1` for "for each target beyond the first", `0`
    /// for "for each target").
    PerTarget {
        cost: Box<crate::cost::Cost>,
        beyond: u8,
    },
    // SIGN: gx-4e1d #7321, appended
    /// Beam me up (CR 702.196a): its owner may cast it from their graveyard for
    /// this cost, mana and one return of a creature they control to its owner's
    /// hand, and it is exiled when it leaves the stack. It is no flashback:
    /// nothing that asks for that keyword finds it.
    BeamMeUp(Box<crate::cost::Cost>),
    // fam-mechanics
    /// Mayhem (CR 702.187b): its owner may cast it from their graveyard for this mana
    /// cost if they discarded it this turn; it is not exiled after.
    Mayhem(Box<crate::cost::Cost>),
    /// Sneak's rider on the face's one alternative cost (CR 702.190a-b): paid only during the
    /// caster's own declare blockers step, at any time they could cast an instant, and the
    /// permanent this spell becomes enters tapped and attacking what the creature returned
    /// for it attacked. The cost itself is the face's [`Casting::AlternativeCost`].
    SneakRider,
    // fam-conditions (D-LABEL append)
    /// CR 601.3: cast only while the condition holds, the caster being "you".
    OnlyIf(Box<crate::flow::Cond>),
    // keywords (D-LABEL append)
    /// Disturb (CR 702.146a): its owner may cast it from their graveyard transformed, as its back
    /// face, for this mana cost.
    Disturb(Box<crate::cost::Cost>),
    /// Harmonize (CR 702.180a): its owner may cast it from their graveyard for this mana cost, less
    /// generic mana for the power of one untapped creature they tap for it; then it is exiled.
    Harmonize(Box<crate::cost::Cost>),
    /// The keyword of the face's one alternative cost, compiled before it, that has no rider of its
    /// own to name it (CR 118.9): what a question for that cost compares.
    AltKeyword(AltCost),
    // tables (D-LABEL append)
    /// CR 601.3, 118.8: its owner may cast it from that zone, their graveyard or exile, for its own
    /// mana cost and these parts besides, none for a bare permission; it is not exiled after. Under
    /// a [`Casting::If`] it holds only while the condition does.
    OwnFrom(crate::filter::Zone, Box<crate::cost::Cost>),
    /// CR 601.3, 702.140a: its owner may cast it from their graveyard for its mutate cost, and no other.
    YardMutate,
    /// CR 601.3, 702.152a, 702.185a: its owner may cast it from their graveyard for its blitz or warp cost, and no other.
    YardAlt,
    // given abilities (D-LABEL append)
    /// CR 601.3, 702.8a, 603.7: it may be cast as though it had flash, for no more mana. Cast when only this let it be, the
    /// permanent it becomes is sacrificed by its controller at the beginning of the next cleanup step.
    FlashUntilCleanup,
    /// CR 601.2b, 601.2i, 118.8b: an optional additional cost paid at most once, as
    /// [`Self::KickerCost`] is, and a condition whose answer is noted once, as the spell becomes cast:
    /// [`Kicked`](crate::flow::Cond::Kicked) then says that the cost was paid or that the condition
    /// held. A copy wasn't cast, so of the two it has the cost alone (CR 707.10).
    OptionalOr(Box<crate::cost::Cost>, Box<crate::flow::Cond>),
    /// CR 601.2i, 608.2h: a condition whose answer is noted once, as the spell becomes cast, on a face
    /// without an optional cost: [`KickedWith(1)`](crate::flow::Cond::KickedWith) then says that it held.
    /// A copy wasn't cast, so it has no such note (CR 707.10).
    Noted(Box<crate::flow::Cond>),
    /// CR 702.162a: More Than Meets the Eye — may cast this card converted (back face up) from any
    /// zone from which it may be played, by paying this mana cost rather than its mana cost.
    MoreThanMeetsTheEye(Box<crate::cost::Cost>),
    /// CR 118.8b, 601.2b, 601.2f: an optional additional cost paid any number of times, and what the spell costs less
    /// for each ("you may sacrifice any number of creatures; this spell costs {2} less for each"). It is no kicker.
    OptionalEach(Box<crate::cost::Cost>, Pips),
    /// Mayhem without a cost (CR 702.187c): its owner may play the card from their graveyard if they discarded it
    /// this turn. Appended under D-LABEL.
    MayhemLand,
}

/// A combat-phase timing window for spells and activated abilities (CR 506.8, 506.8g).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CombatWindow {
    /// "Only during combat" (CR 506.8c).
    DuringCombat,
    /// "Only during your turn, before attackers are declared" (CR 506.8a, 506.8d, 506.8e).
    YourTurnBeforeAttackers,
    /// "Only before the combat damage step" (CR 506.8d, 506.8e).
    BeforeCombatDamage,
    // fam-periods
    /// A part of the turn, in the turns named (CR 500.1, 102.1, 506.8).
    During(Period, Turns),
}

/// A part of a turn a [`CombatWindow::During`] names (CR 500.1, 506.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Period {
    /// The whole turn.
    Turn,
    /// One step or main phase: any turn's, so "during any upkeep step".
    Step(crate::ability::Step),
    /// Every step of a combat phase (CR 506.1, 506.8c).
    Combat,
    /// Every time but a combat phase's (CR 506.1).
    NotCombat,
    /// Before the first combat phase's blockers are declared (CR 506.8b, 506.8d, 506.8e).
    BeforeBlockers,
    /// Before the first combat phase's end of combat step (CR 506.8d, 506.8e).
    BeforeEndOfCombat,
    /// Once the upkeep step is over (CR 503.1).
    AfterUpkeep,
    /// Until the end step begins (CR 513.1).
    BeforeEndStep,
    /// Either main phase (CR 505.1).
    Main,
    /// The first combat phase of the turn (CR 506.1, 500.8).
    FirstCombat,
    /// Any combat phase before its blockers are declared (CR 506.8b, 506.8c, 506.8e).
    CombatBeforeBlockers,
    /// Any combat phase after its blockers are declared (CR 506.8c, 506.8f); closed
    /// for one whose declare blockers step is skipped.
    CombatAfterBlockers,
    /// Before the first combat phase's attackers are declared (CR 506.8a, 506.8d, 506.8e).
    BeforeAttackers,
    /// Before the first combat phase begins (CR 506.8d, 506.8e).
    BeforeCombat,
    /// After the first combat phase ends (CR 506.8d).
    AfterCombat,
    /// Before the first combat phase begins, or during any combat phase before its blockers are declared
    /// (CR 506.8b, 506.8c, 506.8e).
    BeforeCombatOrBeforeBlockers,
    /// The first end step of the turn (CR 513.1, 500.8).
    FirstEndStep,
    /// Any extra turn (CR 500.7).
    ExtraTurn,
}

/// Whose turns a [`Period`] is in (CR 102.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Turns {
    /// Every player's.
    Any,
    /// Only those of the player who casts or activates.
    Yours,
    /// Only those of that player's opponents.
    Opponents,
}
