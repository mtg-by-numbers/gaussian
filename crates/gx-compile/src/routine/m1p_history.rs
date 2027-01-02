//! `gx-compile::routine::m1p_history`: the M1P-5c lane's compile path
//! (CR 102.2, 120.3a, 500.4).
//!
//! | IR | Ops |
//! |---|---|
//! | `Cond::OpponentHistory(h, op, n)` | the number `n`, then `FOR_EACH_SEAT` over the opponents: `GET_TALLY` of `h` for the seat, the comparison with `n`, `MAX` into the result (1 when some opponent passes, else 0) |
//! | `Expr::TurnHistory(One(p), h)` | `GET_TALLY` of `h` for the seat `p` names |
//! | `Expr::OpponentsAttacked(p)` | `GET_TALLY` of the seat `p` names with `tally::BIT_COUNT` on `tally::OPPONENTS_ATTACKED`: the number of bits of the mask of seats it attacked this turn (CR 508.6) |
//! | `Expr::TurnHistory(All, h)` | `GET_TALLY` of `h` with `tally::EVERY_SEAT`: the sum over every seat, a seat that left included (CR 700.4, 800.4a) |
//! | `Compare(TurnHistory(..), op, n)` as a trigger's intervening if | the row `cond::TURN_HISTORY` of the same tally, tested when the event occurs (CR 603.4); the routine tests the read again on resolution |
//! | `Expr::Watched { edge, filter }` | `GET_TALLY` of the controller's watch tally: the routine lists the watch (`Compiled::watches`) and the op names it by its routine-local id (`tally::watch_local`); the program's link gives it the program's id |
//! | `Expr::Earlier(turns, of)` | the read of `of` with a watch of those turns (`Watch::span`), which the link makes a row kept as a turn begins (CR 500.1) |
//! | `ActivePlayerIs(p)` | `EQ` of the active seat with the seat `p` names; as an event condition (or its `Not`) the row `cond::ACTIVE` (CR 102.1, 603.2) |
//!
//! The seat loop walks the opponents still in the game (CR 800.4a), and for a tally of the player
//! (`tally::found_after_leaving`) those who left it too (CR 800.4i). The tally is the seat's own
//! `history` row, which the damage fold writes (`gx_state::event::tally`).
//! Every other tally refuses by name until a lane reads it.

use crate::filter::{Refusal, Site, fills};
use crate::routine::{Compiled, Text, amount, players};
use gx_ir::arith::{Expr, History, Together, Turns, WatchEdge};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet, Prop};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::{cmp, seats};
use gx_prog::spell::tally::{self as watch_tally, Watch};
use gx_prog::spell::{self, tally};

/// The lane's refusal: a tally no compile path reads yet.
pub(crate) fn not_built<T>() -> Result<T, Refusal> {
    Err("engine:m1p history not built".into())
}

/// The id of the seat's tally `h`. "Attacked" is no tally: the raid lane's.
pub(crate) fn id(h: History) -> Result<u16, Refusal> {
    match h {
        History::LifeGained => Ok(tally::LIFE_GAINED),
        History::LifeLost => Ok(tally::LIFE_LOST),
        History::CreaturesDied => Ok(tally::CREATURES_DIED),
        History::DamageTaken => Ok(tally::DAMAGE_TAKEN),
        History::NonlandEntered => Ok(tally::NONLAND_ENTERED),
        History::Draws => Ok(tally::DRAWS),
        History::LeftBattlefield => Ok(tally::LEFT_BATTLEFIELD),
        History::CreatureLeftBattlefield => Ok(tally::CREATURE_LEFT_BATTLEFIELD),
        History::CreatureDiedControlled => Ok(tally::CREATURE_DIED_CONTROLLED),
        History::CreatureEntered => Ok(tally::CREATURE_ENTERED),
        History::FreerunningDamage => Ok(tally::FREERUNNING_DAMAGE),
        History::SpellsCast => Ok(tally::CASTS),
        History::NoncreatureSpellsCast => Ok(tally::NONCREATURE_SPELLS_CAST),
        History::InstantSorcerySpellsCast => Ok(tally::INSTANT_SORCERY_SPELLS_CAST),
        History::Sacrifices => Ok(tally::SACRIFICES),
        History::Crimes => Ok(tally::CRIMES),
        History::Descended => Ok(tally::DESCENDED),
        History::TokensCreated => Ok(tally::TOKENS_CREATED),
        History::CastFromGraveyard => Ok(tally::CAST_FROM_YARD),
        History::ActivatedFromGraveyard => Ok(tally::ACTIVATED_FROM_YARD),
        History::LandsPlayed => Ok(tally::LANDS_PLAYED),
        History::Dilemmas => Ok(tally::DILEMMAS),
        History::LeftGraveyard => Ok(tally::LEFT_GRAVEYARD),
        History::Attacked => super::raid::not_built(),
    }
}

/// The tally id (with `EVERY_SEAT` for every seat's sum) a read of `h` over
/// `p` makes, and the seat it names. A creature's death counts for its owner
/// (CR 700.4), so only the every-seat sum is "a creature died"; an
/// opponents' sum is not built.
fn read(p: &PlayerSet, h: History) -> Result<(u16, Option<PlayerRef>), Refusal> {
    let tally = id(h)?;
    // A mask of seats is no count: only `opponents_attacked` reads one.
    if !spell::tally::readable(tally) {
        return Err("engine:tally of a mask of seats read as a number".into());
    }
    match p {
        PlayerSet::All => Ok((tally | tally::EVERY_SEAT, None)),
        // "Creatures put into your graveyard": the tally counts by owner (CR 404.1).
        PlayerSet::One(r) if h == History::CreaturesDied && *r != PlayerRef::You => {
            Err("engine:creatures died by one player".into())
        }
        PlayerSet::One(r) => Ok((tally, Some(*r))),
        PlayerSet::Opponents(_) | PlayerSet::OpponentsExcept(_) => {
            Err("engine:turn history over opponents".into())
        }
    }
}

/// A watched filter is tested by the core on the permanent's characteristics
/// alone (`gx-core` `act::tally::watch_hits` fills no counters, tapped or
/// combat status, attachments or turn history), so any other clause refuses
/// by name here rather than counting wrong.
fn reads_characteristics(f: &gx_ir::filter::Filter, edge: WatchEdge) -> Result<(), Refusal> {
    use gx_ir::filter::{Filter as F, Prop};
    match f {
        F::Any
        | F::Type(_)
        | F::Subtype(_)
        | F::Supertype(_)
        | F::Colour(_)
        | F::Colourless
        | F::Multicoloured
        | F::Token
        | F::Card
        | F::Permanent
        | F::Named(_)
        | F::Compare(Prop::ManaValue | Prop::Power | Prop::Toughness, _, Value::Fixed(_)) => Ok(()),
        // CR 708.3: the status it has as it enters, which the slot of the permanent keeps.
        F::FaceDown if matches!(edge, WatchEdge::Entered | WatchEdge::AnotherEntered) => Ok(()),
        // CR 700.9, 608.2h: what is on it and attached to it as it dies.
        F::Modified if edge == WatchEdge::Died => Ok(()),
        // CR 702.185a: the cost a spell was cast for, as it becomes cast.
        F::Warped if casts(edge) => Ok(()),
        // CR 601.2i: an ability the spell has as it becomes cast, read from its characteristics.
        F::Keyword(_) if casts(edge) => Ok(()),
        // CR 109.4: "on a creature you control", asked for the player who puts the counters.
        F::Controller(gx_ir::filter::Relation::You)
            if matches!(edge, WatchEdge::CountersPut | WatchEdge::PlusOnePut) =>
        {
            Ok(())
        }
        // CR 601.2a: the zone it was cast from, and whose card it is (a hand is its owner's, CR 402.1).
        F::CastFrom(_) | F::Owner(gx_ir::filter::Relation::You) if casts(edge) => Ok(()),
        // CR 305.1: the zone a land was played from.
        F::CastFrom(_) if edge == WatchEdge::LandPlayed => Ok(()),
        // CR 107.3: {X} in the mana cost of the spell cast, read from its face (a copy's is not cast).
        F::HasFamily(gx_ir::filter::KeywordFamily::HasX) if casts(edge) => Ok(()),
        // The damaged permanent, which the engine gives this watch as its source.
        F::SameObject(gx_ir::filter::ObjRef::Source) if edge == WatchEdge::DealtToPermanent => {
            Ok(())
        }
        F::Not(x) => reads_characteristics(x, edge),
        F::AllOf(xs) | F::AnyOf(xs) => xs.iter().try_for_each(|x| reads_characteristics(x, edge)),
        other => {
            let d = format!("{other:?}");
            let name = d.split(['(', ' ', '{']).next().unwrap_or("filter");
            Err(format!("engine:watched filter reads {name}"))
        }
    }
}

/// The routine-local id of the watch of `edge` over `f` (#4400): lists it in
/// `c.watches` once, whatever the number of reads. The filter holds no
/// controller test (the tally is the controller's, CR 109.4).
pub(crate) fn watch(
    edge: WatchEdge,
    f: &gx_ir::filter::Filter,
    c: &mut Compiled,
    t: &Text<'_>,
) -> Result<u16, Refusal> {
    watch_of_source(edge, f, &mut c.watches, t.st)
}

/// Whether `edge` is of the spells cast (CR 601.2i), counted or by what they come to.
const fn casts(edge: WatchEdge) -> bool {
    matches!(edge, WatchEdge::Cast | WatchEdge::CastOf(_))
}

/// The `tally::edge` code of `edge`.
fn edge_code(edge: WatchEdge) -> u8 {
    match edge {
        WatchEdge::Entered => watch_tally::edge::ENTERED,
        WatchEdge::Died => watch_tally::edge::DIED,
        WatchEdge::Attacked => watch_tally::edge::ATTACKED,
        WatchEdge::Created => watch_tally::edge::CREATED,
        WatchEdge::Cast => watch_tally::edge::CAST,
        WatchEdge::Discarded => watch_tally::edge::DISCARDED,
        WatchEdge::Sacrificed => watch_tally::edge::SACRIFICED,
        WatchEdge::PutIntoGraveyard => watch_tally::edge::PUT_INTO_GRAVEYARD,
        WatchEdge::LeftBattlefield => watch_tally::edge::LEFT_BATTLEFIELD,
        WatchEdge::LandPlayed => watch_tally::edge::LAND_PLAYED,
        WatchEdge::EnergyLost => watch_tally::edge::ENERGY_LOST,
        WatchEdge::LeftTo(zone) => watch_tally::edge::left_to(zone_code(zone)),
        WatchEdge::CombatDamage => watch_tally::edge::COMBAT_DAMAGE,
        WatchEdge::NoncombatDamage => watch_tally::edge::NONCOMBAT_DAMAGE,
        WatchEdge::NoncombatDealtBy => watch_tally::edge::NONCOMBAT_DEALT_BY,
        WatchEdge::AnotherEntered => watch_tally::edge::ANOTHER_ENTERED,
        WatchEdge::CountersPut => watch_tally::edge::COUNTERS_PUT,
        WatchEdge::PlusOnePut => watch_tally::edge::PLUS_ONE_PUT,
        WatchEdge::Scried => watch_tally::edge::SCRIED,
        WatchEdge::Surveilled => watch_tally::edge::SURVEILLED,
        WatchEdge::Cycled => watch_tally::edge::CYCLED,
        WatchEdge::UpkeepBegan => watch_tally::edge::UPKEEP_BEGAN,
        WatchEdge::Investigated => watch_tally::edge::INVESTIGATED,
        WatchEdge::DealtToPermanent => watch_tally::edge::DEALT_TO,
        WatchEdge::DealtBySource { combat: false } => watch_tally::edge::DEALT_BY,
        WatchEdge::DealtBySource { combat: true } => watch_tally::edge::COMBAT_DEALT_BY,
        WatchEdge::ExcessDealt => watch_tally::edge::EXCESS_DEALT,
        WatchEdge::LoyaltyActivated => watch_tally::edge::LOYALTY_ACTIVATED,
        WatchEdge::ExhaustBegun => watch_tally::edge::EXHAUST_BEGUN,
        WatchEdge::ExtraTurnBegan => watch_tally::edge::EXTRA_TURN_BEGAN,
        WatchEdge::CastOf(Together::TotalValue) => watch_tally::edge::CAST_VALUES,
        WatchEdge::CastOf(Together::GreatestValue) => watch_tally::edge::CAST_GREATEST,
        WatchEdge::CastOf(Together::CardTypes) => watch_tally::edge::CAST_TYPES,
        WatchEdge::Visited => watch_tally::edge::VISITED,
        WatchEdge::TurnedUp => watch_tally::edge::TURNED_UP,
        WatchEdge::OpponentCrowned => watch_tally::edge::OPPONENT_CROWNED,
        WatchEdge::CombatDealtByPlayer => watch_tally::edge::COMBAT_DEALT_BY_PLAYER,
        WatchEdge::DestroyedByOpponent => watch_tally::edge::DESTROYED_BY_OPPONENT,
        WatchEdge::AttackPower => watch_tally::edge::ATTACK_POWER,
        WatchEdge::Moved { from, to } => watch_tally::edge::moved(
            from.map_or(watch_tally::edge::ANY_ZONE, zone_code),
            zone_code(to),
        ),
    }
}

/// The zone code of [`watch_tally::edge::moved`].
const fn zone_code(z: gx_ir::filter::Zone) -> u8 {
    use gx_ir::filter::Zone as Z;
    use watch_tally::edge;
    match z {
        Z::Library => edge::LIBRARY,
        Z::Hand => edge::HAND,
        Z::Graveyard => edge::GRAVEYARD,
        Z::Battlefield => edge::BATTLEFIELD,
        Z::Stack => edge::STACK,
        Z::Exile => edge::EXILE,
        Z::Command => edge::COMMAND,
    }
}

/// The watch one opponent's own number of which is compared: "an opponent had two or more lands
/// enter this turn" (CR 102.2).
pub(crate) fn one_opponents(k: &Cond) -> Option<(WatchEdge, &gx_ir::filter::Filter, Cmp, &Value)> {
    let Cond::SomePlayer(x) = k else { return None };
    match &x.cond {
        Cond::Compare(Value::Expr(e), op, n) if x.seats == gx_ir::players::Seats::Opponents => {
            match &**e {
                Expr::WatchedBy {
                    who: PlayerSet::One(PlayerRef::Bound(b)),
                    edge,
                    filter,
                } if *b == x.binding => Some((*edge, filter, *op, n)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// [`watch`] into the list `watches` (an activation leg's, CR 602.5b).
pub(crate) fn watch_in(
    edge: WatchEdge,
    f: &gx_ir::filter::Filter,
    watches: &mut Vec<Watch>,
    st: &crate::filter::Subtypes,
) -> Result<u16, Refusal> {
    // CR 400.7: the count alone does not tell the source's own entry from another's.
    if edge == WatchEdge::AnotherEntered {
        return Err("engine:another entry read without its source".into());
    }
    watch_of_source(edge, f, watches, st)
}

/// [`watch_in`] for a reader that knows its source, which leaves out the source's own entry
/// (`gx-core::exec::tally::read_for` and the statics' `history_holds`).
pub(crate) fn watch_of_source(
    edge: WatchEdge,
    f: &gx_ir::filter::Filter,
    watches: &mut Vec<Watch>,
    st: &crate::filter::Subtypes,
) -> Result<u16, Refusal> {
    list(edge, f, false, watches, st)
}

/// The watch over the batches of `edge` that hold one or more objects of `f` ("for the first time
/// each turn" of "one or more", CR 603.2, 603.2c).
pub(crate) fn batches_of(
    edge: WatchEdge,
    f: &gx_ir::filter::Filter,
    watches: &mut Vec<Watch>,
    st: &crate::filter::Subtypes,
) -> Result<u16, Refusal> {
    list(edge, f, true, watches, st)
}

/// The id of the watch of `edge` over `f`, listed in `watches` once.
fn list(
    edge: WatchEdge,
    f: &gx_ir::filter::Filter,
    batches: bool,
    watches: &mut Vec<Watch>,
    st: &crate::filter::Subtypes,
) -> Result<u16, Refusal> {
    let w = watch_row(edge, f, batches, st)?;
    enlist(w, watches)
}

/// The watch of `edge` over `f` in this turn.
fn watch_row(
    edge: WatchEdge,
    f: &gx_ir::filter::Filter,
    batches: bool,
    st: &crate::filter::Subtypes,
) -> Result<Watch, Refusal> {
    reads_characteristics(f, edge)?;
    let (site, fills) = match edge {
        e if casts(e) => (Site::CastWatch, fills::CAST_WATCH),
        WatchEdge::LandPlayed => (Site::CastWatch, 0),
        // CR 700.9: `gx-core::act::tally::worn` reads the counters of what dies.
        WatchEdge::Died => (Site::Other, fills::DIED_WATCH),
        _ => (Site::Other, 0),
    };
    Ok(Watch {
        edge: edge_code(edge),
        filter: crate::filter::compile_with(f, site, st, fills)?,
        batches,
        span: watch_tally::span::THIS_TURN,
    })
}

/// The id of `w` in `watches`, which lists it once.
fn enlist(w: Watch, watches: &mut Vec<Watch>) -> Result<u16, Refusal> {
    let k = match watches.iter().position(|x| *x == w) {
        Some(k) => k,
        None if watches.len() < watch_tally::MAX_WATCHES => {
            watches.push(w);
            watches.len() - 1
        }
        None => return Err("engine:watched filters in one routine".into()),
    };
    Ok(watch_tally::watch_local(k))
}

/// The players and the routine-local id of what [`Expr::Earlier`] reads of `turns` (CR 500.1): a
/// watch of those turns over the fixed tally or the watch that `of` counts in one turn.
fn kept(
    turns: Turns,
    of: &Expr,
    watches: &mut Vec<Watch>,
    st: &crate::filter::Subtypes,
) -> Result<(PlayerSet, u16), Refusal> {
    let you = PlayerSet::One(PlayerRef::You);
    let (who, w) = match of {
        // Not in the row, or a mask of seats: neither is a count that is kept.
        Expr::TurnHistory(_, History::LandsPlayed | History::Attacked) => {
            return Err("engine:earlier turn of that count".into());
        }
        Expr::TurnHistory(who, h) => (
            *who,
            Watch {
                edge: watch_tally::edge::tally(id(*h)?),
                filter: gx_prog::filter::Filter::ANY,
                batches: false,
                span: watch_tally::span::THIS_TURN,
            },
        ),
        // CR 400.7: the source's own entry is told from another's in the turn it entered alone.
        Expr::Watched { edge, .. } | Expr::WatchedBy { edge, .. }
            if *edge == WatchEdge::AnotherEntered =>
        {
            return Err("engine:earlier turn of another entry".into());
        }
        Expr::Watched { edge, filter } => (you, watch_row(*edge, filter, false, st)?),
        Expr::WatchedBy { who, edge, filter } => (*who, watch_row(*edge, filter, false, st)?),
        _ => return Err("engine:earlier turn of that count".into()),
    };
    let span = match turns {
        Turns::Last => watch_tally::span::LAST_TURN,
        Turns::SinceTheirs => watch_tally::span::SINCE_OWN_TURN,
        Turns::Game => watch_tally::span::THIS_GAME,
    };
    Ok((who, enlist(Watch { span, ..w }, watches)?))
}

/// The id of the watch that `e` reads, listed in `watches`; `None` when it reads none.
pub(crate) fn own_watch(
    e: &Expr,
    watches: &mut Vec<Watch>,
    st: &crate::filter::Subtypes,
) -> Option<Result<u16, Refusal>> {
    match e {
        // Its row is no number to compare or to cap: a bit for each type (`edge::CAST_TYPES`).
        Expr::Watched { edge, .. } if bits(*edge) != 0 => Some(Err(
            "engine:card types of the spells cast in a condition".into(),
        )),
        Expr::Watched { edge, filter } | Expr::WatchedBy { edge, filter, .. } => {
            Some(watch_of_source(*edge, filter, watches, st))
        }
        // A row of the turns before and one of this turn: no one count holds both.
        Expr::Earlier(Turns::Game, _) => {
            Some(Err("engine:a count of the game as one tally".into()))
        }
        Expr::Earlier(turns, of) => Some(kept(*turns, of, watches, st).map(|(_, id)| id)),
        Expr::AtTurnStart(what, _) => Some(turn_began_id(*what, watches)),
        Expr::DealtBy { combat, from, .. } => {
            let edge = WatchEdge::DealtBySource { combat: *combat };
            Some(watch_of_source(edge, from, watches, st))
        }
        Expr::DealtTo { from, .. } => {
            let edge = WatchEdge::DealtToPermanent;
            Some(watch_of_source(edge, from, watches, st))
        }
        _ => None,
    }
}

/// The routine-local id of what [`Expr::AtTurnStart`] records as the turn begins (CR 500.1).
fn turn_began_id(what: gx_ir::arith::TurnStart, watches: &mut Vec<Watch>) -> Result<u16, Refusal> {
    use gx_ir::arith::TurnStart;
    use watch_tally::turn_began;
    let code = match what {
        TurnStart::Life => turn_began::LIFE,
        TurnStart::CardsInHand => turn_began::CARDS_IN_HAND,
        TurnStart::UntappedLands => turn_began::UNTAPPED_LANDS,
        TurnStart::Monarch => turn_began::MONARCH,
    };
    enlist(
        Watch {
            edge: watch_tally::edge::tally(code),
            filter: gx_prog::filter::Filter::ANY,
            batches: false,
            span: watch_tally::span::TURN_BEGAN,
        },
        watches,
    )
}

/// The register holding what `of` came to in the earlier turns `turns` (CR 500.1).
fn earlier(turns: Turns, of: &Expr, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    let (who, id) = kept(turns, of, &mut c.watches, t.st)?;
    let before = match who {
        PlayerSet::One(r) => {
            let seat = super::super::player(&r, t)?;
            let d = t.reg()?;
            t.lines.push(format!("GET_TALLY r{d}, {seat}, #{id}"));
            format!("r{d}")
        }
        who => summed(&who, "ctx.controller".to_owned(), id, c, t)?,
    };
    // Wrong compile (scenario mutant, CR 104.1): "this game" is the turns before this one.
    if turns != Turns::Game || crate::toggle::on("this-game-leaves-this-turn-out") {
        return Ok(before);
    }
    let now = super::super::arith::amount(of, c, t)?;
    let d = t.reg()?;
    t.lines.push(format!("ADD r{d}, {before}, {now}"));
    Ok(format!("r{d}"))
}

/// The tally id of a cast of `spells` (CR 601.2i): the seat's fixed tally of any spell, "not a
/// creature" and "an instant or a sorcery" (CR 205.2a), and for any other kind a watch in
/// `watches`, its id local to that list.
pub(crate) fn cast_tally(
    spells: &gx_ir::filter::Filter,
    watches: &mut Vec<Watch>,
    st: &crate::filter::Subtypes,
) -> Result<u16, Refusal> {
    use gx_ir::filter::{CardType as T, Filter};
    match spells {
        Filter::Any => return Ok(tally::CASTS),
        Filter::Not(x) if **x == Filter::Type(T::Creature) => {
            return Ok(tally::NONCREATURE_SPELLS_CAST);
        }
        Filter::AnyOf(xs)
            if matches!(
                xs.as_slice(),
                [Filter::Type(T::Instant), Filter::Type(T::Sorcery)]
                    | [Filter::Type(T::Sorcery), Filter::Type(T::Instant)]
            ) =>
        {
            return Ok(tally::INSTANT_SORCERY_SPELLS_CAST);
        }
        _ => {}
    }
    watch_in(WatchEdge::Cast, spells, watches, st)
}

/// `f` without its "other than the source", `None` when it does not leave the source out.
pub(crate) fn but_source(f: &Filter) -> Option<Filter> {
    let itself = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    match f {
        x if *x == itself => Some(Filter::Any),
        Filter::AllOf(v) if v.contains(&itself) => {
            let mut rest: Vec<_> = v.iter().filter(|x| **x != itself).cloned().collect();
            let one = rest.pop()?;
            Some(if rest.is_empty() {
                one
            } else {
                rest.push(one);
                Filter::AllOf(rest)
            })
        }
        _ => None,
    }
}

/// The number of spells of `kind` the controller cast this turn (CR 601.2i).
pub(crate) fn casts_of(kind: Filter) -> Expr {
    match kind {
        Filter::Any => Expr::TurnHistory(PlayerSet::One(PlayerRef::You), History::SpellsCast),
        kind => Expr::Watched {
            edge: WatchEdge::Cast,
            filter: Box::new(kind),
        },
    }
}

/// Whether `f` reads card types alone: nothing changes those between a spell's cast and its
/// resolution, so a test of the spell as it resolves says whether its own cast was counted.
fn types_alone(f: &Filter) -> bool {
    match f {
        Filter::Any | Filter::Type(_) => true,
        Filter::Not(x) => types_alone(x),
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().all(types_alone),
        _ => false,
    }
}

/// The register holding how many other spells of `kind` the controller of the resolving spell
/// cast this turn, or their total mana value, as `edge` says (CR 601.2i, 608.2h): that of every one,
/// less the spell itself. A copy of a spell was not cast (CR 707.10), so it leaves nothing out.
fn other_casts(
    edge: WatchEdge,
    kind: Filter,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    // CR 400.7: a permanent keeps no record of the turn its spell was cast in.
    if !t.spell {
        return Err("engine:another cast in an ability".into());
    }
    if !types_alone(&kind) {
        return Err("engine:another cast of a changing kind".into());
    }
    let all = match edge {
        WatchEdge::Cast => casts_of(kind.clone()),
        WatchEdge::CastOf(Together::TotalValue) => Expr::Watched {
            edge,
            filter: Box::new(kind.clone()),
        },
        _ => return Err("engine:the greatest or the types of the other casts".into()),
    };
    let d = super::super::arith::amount(&all, c, t)?;
    if crate::toggle::on("another-cast-counts-itself") {
        return Ok(d);
    }
    let own = super::super::flow::test(&Cond::SourceCast(None), c, t)?;
    if kind != Filter::Any {
        let passes = super::super::flow::test(&Cond::Is(ObjRef::Source, kind), c, t)?;
        t.lines.push(format!("MUL {own}, {own}, {passes}"));
    }
    if edge != WatchEdge::Cast {
        let value = Expr::Of(Prop::ManaValue, ObjRef::Source);
        let value = super::super::arith::amount(&value, c, t)?;
        t.lines.push(format!("MUL {own}, {own}, {value}"));
    }
    t.lines.push(format!("SUB {d}, {d}, {own}"));
    Ok(d)
}

/// The register holding the count `x` of a watch: of this turn, or what was kept of an earlier one.
pub(in crate::routine) fn of_watch(
    x: &Expr,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    match x {
        Expr::Watched { edge, filter } => watched(*edge, filter, c, t),
        Expr::WatchedBy { who, edge, filter } => watched_by(who, *edge, filter, c, t),
        Expr::Earlier(turns, of) => earlier(*turns, of, c, t),
        Expr::AtTurnStart(what, who) => {
            let id = turn_began_id(*what, &mut c.watches)?;
            let seat = super::super::player(who, t)?;
            let d = t.reg()?;
            t.lines.push(format!("GET_TALLY r{d}, {seat}, #{id}"));
            Ok(format!("r{d}"))
        }
        Expr::DealtTo { to, by, from } => dealt_to(*to, by.as_ref(), from, c, t),
        Expr::DealtBy { combat, from, most } => {
            let edge = WatchEdge::DealtBySource { combat: *combat };
            let id = watch(edge, from, c, t)? | sources(*most);
            let seat = asker(edge, "ctx.controller".to_owned(), t)?;
            let d = t.reg()?;
            t.lines.push(format!("GET_TALLY r{d}, {seat}, #{id}"));
            Ok(format!("r{d}"))
        }
        _ => Err("engine:watched filter".into()),
    }
}

/// The flag of the id of an [`Expr::DealtBy`]: the most points of one source, or their number.
const fn sources(most: bool) -> u16 {
    if most { 0 } else { tally::BIT_COUNT }
}

/// The flag of the id of a watch whose row holds a bit for each thing it counts.
const fn bits(edge: WatchEdge) -> u16 {
    match edge {
        WatchEdge::CastOf(Together::CardTypes) => tally::BIT_COUNT,
        _ => 0,
    }
}

/// The flag a row carries on the id of the controller's watch that `e` reads; `None` for any other number.
fn own_flag(e: &Expr) -> Option<u16> {
    match e {
        Expr::Watched { .. } | Expr::Earlier(..) | Expr::AtTurnStart(_, PlayerRef::You) => Some(0),
        Expr::DealtBy { most, .. } => Some(sources(*most)),
        // Scoped wrong compile (CR 120.3): only the asking player's own sources count.
        Expr::DealtTo { .. } if crate::toggle::on("own-damage-of-one-player") => Some(0),
        // CR 120.3: by every player's sources, to the source of the ability that asks.
        Expr::DealtTo {
            to: ObjRef::Source,
            by: None,
            ..
        } => Some(tally::EVERY_SEAT),
        _ => None,
    }
}

/// The register holding the damage dealt this turn to `to` (CR 120.3, 608.2h): `GET_TALLY` of the
/// permanent, or of the player `by` for what that player's sources dealt the ability's own source.
fn dealt_to(
    to: ObjRef,
    by: Option<&PlayerRef>,
    from: &gx_ir::filter::Filter,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let id = watch(WatchEdge::DealtToPermanent, from, c, t)?;
    let whose = match by {
        None => super::super::guards::resolve_obj(to, t)?,
        Some(p) if to == ObjRef::Source => {
            let seat = super::super::player(p, t)?;
            asker(WatchEdge::DealtToPermanent, seat, t)?
        }
        Some(_) => {
            return Err("engine:damage dealt to another object by a player's sources".into());
        }
    };
    let d = t.reg()?;
    t.lines.push(format!("GET_TALLY r{d}, {whose}, #{id}"));
    Ok(format!("r{d}"))
}

/// The register holding the controller's tally of the watch (CR 603.4, 608.2h).
fn watched(
    edge: WatchEdge,
    f: &gx_ir::filter::Filter,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    if casts(edge)
        && let Some(kind) = but_source(f)
    {
        return other_casts(edge, kind, c, t);
    }
    let id = watch(edge, f, c, t)? | bits(edge);
    let seat = asker(edge, "ctx.controller".to_owned(), t)?;
    let d = t.reg()?;
    t.lines.push(format!("GET_TALLY r{d}, {seat}, #{id}"));
    Ok(format!("r{d}"))
}

/// The seat operand `seat` of the `GET_TALLY` of a watch of `edge`. A sum kept on an object, which
/// is no count of a seat's row, and a count of "another" permanent take it from a register: the readers of mana abilities that keep no source
/// (`gx-core::control::activate`, `potential::branch` and `question::exact`) read a tally only
/// of `ctx.controller`, so they answer "unknown" and never the count with the source's own
/// entry in it (CR 400.7).
fn asker(edge: WatchEdge, seat: String, t: &mut Text<'_>) -> Result<String, Refusal> {
    let row = !matches!(
        edge,
        WatchEdge::AnotherEntered | WatchEdge::DealtToPermanent | WatchEdge::DealtBySource { .. }
    );
    if row {
        return Ok(seat);
    }
    let r = t.reg()?;
    t.lines.push(format!("LOAD r{r}, {seat}"));
    Ok(format!("r{r}"))
}

/// The register holding the tally of the watch over the players `who` (CR
/// 603.4, 608.2h, 700.4): every seat's sum for `All` (a seat that left
/// included), and for the controller's opponents that sum less the
/// controller's own (CR 102.3), the tally kept whole. Any other set refuses
/// by name.
fn watched_by(
    who: &PlayerSet,
    edge: WatchEdge,
    f: &gx_ir::filter::Filter,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    if matches!(edge, WatchEdge::CastOf(_)) {
        return Err("engine:what the spells of other players come to".into());
    }
    if let PlayerSet::One(r) = who {
        let id = watch(edge, f, c, t)?;
        let seat = super::super::player(r, t)?;
        let seat = asker(edge, seat, t)?;
        let d = t.reg()?;
        t.lines.push(format!("GET_TALLY r{d}, {seat}, #{id}"));
        return Ok(format!("r{d}"));
    }
    let id = watch(edge, f, c, t)?;
    let seat = asker(edge, "ctx.controller".to_owned(), t)?;
    summed(who, seat, id, c, t)
}

/// The register holding tally `id` summed over every seat, or over the opponents of `seat`: that sum
/// less its own.
fn summed(
    who: &PlayerSet,
    seat: String,
    id: u16,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    if !matches!(who, PlayerSet::All | PlayerSet::Opponents(PlayerRef::You)) {
        return Err("engine:watched filter over those players".into());
    }
    let d = t.reg()?;
    t.lines.push(format!(
        "GET_TALLY r{d}, {seat}, #{}",
        id | tally::EVERY_SEAT
    ));
    if matches!(who, PlayerSet::Opponents(_)) {
        c.tally.unbounded(id);
        let own = t.reg()?;
        t.lines.push(format!("GET_TALLY r{own}, {seat}, #{id}"));
        t.lines.push(format!("SUB r{d}, r{d}, r{own}"));
    }
    Ok(format!("r{d}"))
}

/// The tally id an activation condition reads (CR 602.5b, 500.4): the
/// controller's own tally, or every seat's sum (with `EVERY_SEAT`) for the
/// players `p`. A tally no lane reads refuses by name, as in [`turn`].
pub(crate) fn activation_tally(p: &PlayerSet, h: History) -> Result<u16, Refusal> {
    match read(p, h)? {
        (id, None | Some(PlayerRef::You)) => Ok(id),
        _ => Err("engine:activation turn history".into()),
    }
}

/// The register holding the this-turn tally `h` over the players `p` (CR
/// 500.4): `Expr::TurnHistory` as a number.
pub(in crate::routine) fn turn(
    p: &PlayerSet,
    h: History,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let (tally, seat) = read(p, h)?;
    // A gated tally `act` writes only for a program that reads it
    // (`Program::tally_reads`): a read as an amount, compared with nothing,
    // still sets its bit (a cap of at least 1; a comparison keeps its own).
    if tally::GATED & (1 << (tally & 0xFF)) != 0 {
        c.tally.compares(tally, 0);
    }
    let seat = match seat {
        Some(r) => super::super::player(&r, t)?,
        None => "ctx.controller".to_owned(),
    };
    let d = t.reg()?;
    t.lines.push(format!("GET_TALLY r{d}, {seat}, #{tally}"));
    Ok(format!("r{d}"))
}

/// The register holding the number of different opponents the player `p`
/// attacked this turn (CR 508.6, 500.4): `GET_TALLY` of the mask of seats
/// with `tally::BIT_COUNT`, which counts its bits. The tally is gated, so the
/// read sets its bit; its value is kept whole in the loop fingerprint, as a
/// mask is no threshold. `span` is 0 for the turn or `tally::THIS_COMBAT`.
pub(in crate::routine) fn opponents_attacked(
    p: &PlayerRef,
    span: u16,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let id = tally::OPPONENTS_ATTACKED | tally::BIT_COUNT | span;
    c.tally.unbounded(id);
    let seat = super::super::player(p, t)?;
    let d = t.reg()?;
    t.lines.push(format!("GET_TALLY r{d}, {seat}, #{id}"));
    Ok(format!("r{d}"))
}

/// The players whose rows the watch that `e` reads is asked of, when they are not "you" alone. What
/// was kept of an earlier turn is a watch, as a count of this turn is.
fn watched_players(e: &Expr) -> Option<&PlayerSet> {
    match e {
        Expr::WatchedBy { who, .. } => Some(who),
        Expr::Earlier(_, of) => match &**of {
            Expr::WatchedBy { who, .. } | Expr::TurnHistory(who, _) => {
                (*who != PlayerSet::One(PlayerRef::You)).then_some(who)
            }
            _ => None,
        },
        _ => None,
    }
}

/// The row that compares the tally `h` of the players `p` (CR 500.4).
fn of_turn(p: &PlayerSet, h: History, op: Cmp, n: i32) -> Result<spell::Cond, Refusal> {
    let (tally, seat) = read(p, h)?;
    let tally = match seat {
        None | Some(PlayerRef::You) => tally,
        Some(PlayerRef::EventSubject) => tally | tally::EVENT_SEAT,
        _ => return Err("engine:intervening if turn history".into()),
    };
    let n = i16::try_from(n).map_err(|_| "compile:intervening if count")?;
    Ok(spell::turn_history(tally, code(op), n))
}

/// The row that compares the watch counted for the players `who`: every seat's sum, the event's
/// player's, or some opponent's, which is asked only whether it is at least one (CR 102.2).
fn of_players(who: &PlayerSet, op: Cmp, n: i32) -> Result<spell::Cond, Refusal> {
    let (flag, once) = match who {
        PlayerSet::All => (tally::EVERY_SEAT, true),
        PlayerSet::One(PlayerRef::EventSubject) => (tally::EVENT_SEAT, true),
        PlayerSet::Opponents(PlayerRef::You) => (
            tally::ANY_OPPONENT,
            matches!((op, n), (Cmp::Ge, 1) | (Cmp::Gt, 0)),
        ),
        _ => (0, false),
    };
    if !once {
        return Err("engine:intervening if watched filter over opponents".into());
    }
    let n = i16::try_from(n).map_err(|_| "compile:intervening if count")?;
    Ok(spell::turn_history(
        watch_tally::watch_local(0) | flag,
        code(op),
        n,
    ))
}

/// The trigger row of an intervening "if" that compares a this-turn tally
/// of the controller, the event's player (`tally::EVENT_SEAT`), or every seat
/// with a fixed number (CR 603.4): "if a creature died this turn", "if an
/// opponent lost life this turn". Any other condition refuses.
pub(crate) fn row(k: &Cond) -> Result<spell::Cond, Refusal> {
    // CR 102.1, 603.2, 603.4: "during your turn" (1), "during an opponent's
    // turn" (0, every other seat being an opponent, CR 102.3), "during their
    // turn" (3) or "if it's not their turn" (2) for the event's player.
    let active = |value| spell::Cond {
        kind: spell::cond::ACTIVE,
        value,
        ..spell::Cond::NONE
    };
    match k {
        Cond::ActivePlayerIs(PlayerRef::You) => return Ok(active(1)),
        Cond::Not(x) if **x == Cond::ActivePlayerIs(PlayerRef::You) => return Ok(active(0)),
        Cond::ActivePlayerIs(PlayerRef::EventSubject) => return Ok(active(3)),
        Cond::Not(x) if **x == Cond::ActivePlayerIs(PlayerRef::EventSubject) => {
            return Ok(active(2));
        }
        Cond::ActivePlayerIs(_) | Cond::Not(_) => {
            return Err("engine:intervening if active player".into());
        }
        _ => {}
    }
    // CR 102.2, 800.4a: some opponent still in the game.
    if let Cond::OpponentHistory(h, op, Value::Fixed(n)) = k {
        finds_who_left(*h, *op, &Value::Fixed(*n))?;
        let n = i16::try_from(*n).map_err(|_| "compile:intervening if count")?;
        return Ok(spell::turn_history(
            id(*h)? | tally::ANY_OPPONENT,
            code(*op),
            n,
        ));
    }
    if let Some((edge, _, op, Value::Fixed(n))) = one_opponents(k) {
        watch_finds_who_left(edge, op, &Value::Fixed(*n))?;
        let n = i16::try_from(*n).map_err(|_| "compile:intervening if count")?;
        return Ok(spell::turn_history(
            watch_tally::watch_local(0) | tally::ANY_OPPONENT,
            code(op),
            n,
        ));
    }
    let Cond::Compare(Value::Expr(e), op, Value::Fixed(n)) = k else {
        return Err("engine:intervening if".into());
    };
    // #4400: every seat's sum, or "some opponent has one" (the same as the sum
    // for at least one), of the condition's first watch.
    if let Some(who) = watched_players(e) {
        return of_players(who, *op, *n);
    }
    // #4400: the condition's watch is its routine's first (the intervening
    // "if" compiles first); a compound condition refuses
    // (`flow::row::compound`).
    if let Some(flag) = own_flag(e) {
        let n = i16::try_from(*n).map_err(|_| "compile:intervening if count")?;
        return Ok(spell::turn_history(
            watch_tally::watch_local(0) | flag,
            code(*op),
            n,
        ));
    }
    match &**e {
        Expr::TurnHistory(p, h) => of_turn(p, *h, *op, *n),
        _ => Err("engine:intervening if".into()),
    }
}

/// A routine's condition compares `l` with `r`: notes in `clamp` the tally a
/// side reads (the loop fingerprint's cap, CR 104.4b, 733.4). A tally against
/// a constant caps at that constant plus one; against anything else it is
/// kept whole, and so is every tally a side computes with (a sum, a product)
/// without being one itself.
pub(in crate::routine) fn compares(l: &Value, r: &Value, c: &mut Compiled, t: &Text<'_>) {
    let direct = |v: &Value, c: &mut Compiled| match v {
        Value::Expr(e) => match &**e {
            Expr::TurnHistory(p, h) => Some(read(p, *h).map(|(id, _)| id).ok()),
            e => own_watch(e, &mut c.watches, t.st).map(Result::ok),
        },
        _ => None,
    };
    let sides = [(l, r), (r, l)];
    let mut seen = false;
    for (v, other) in sides {
        let Some(id) = direct(v, c) else { continue };
        seen = true;
        match (id, other) {
            (Some(id), Value::Fixed(n)) => c.tally.compares(id, *n),
            (Some(id), _) => c.tally.unbounded(id),
            (None, _) => c.tally.unbounded_all(),
        }
    }
    // Some other expression holds a tally read: which one is not known.
    let holds = |v: &Value| {
        let d = format!("{v:?}");
        ["TurnHistory", "Watched", "DealtTo", "DealtBy"]
            .iter()
            .any(|x| d.contains(x))
    };
    if !seen && (holds(l) || holds(r)) {
        c.tally.unbounded_all();
    }
}

/// The register holding 1 when the player `p` names is the active player,
/// else 0 (CR 102.1).
pub(in crate::routine) fn active(p: &PlayerRef, t: &mut Text<'_>) -> Result<String, Refusal> {
    let seat = super::super::player(p, t)?;
    let d = t.reg()?;
    t.lines.push(format!("EQ r{d}, ctx.active, {seat}"));
    Ok(format!("r{d}"))
}

/// Whether `a` and `b` are one player, as a register (CR 102.1).
pub(in crate::routine) fn same(
    a: &PlayerRef,
    b: &PlayerRef,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let (a, b) = (super::super::player(a, t)?, super::super::player(b, t)?);
    let d = t.reg()?;
    t.lines.push(format!("EQ r{d}, {a}, {b}"));
    Ok(format!("r{d}"))
}

/// The `gx_prog::filter::cmp` code of `op`.
pub(crate) fn code(op: Cmp) -> u8 {
    match op {
        Cmp::Eq => cmp::EQ,
        Cmp::Ne => cmp::NE,
        Cmp::Lt => cmp::LT,
        Cmp::Le => cmp::LE,
        Cmp::Gt => cmp::GT,
        Cmp::Ge => cmp::GE,
    }
}

/// [`finds_who_left`] of a watch of `edge`.
pub(crate) fn watch_finds_who_left(edge: WatchEdge, op: Cmp, n: &Value) -> Result<bool, Refusal> {
    found(watch_tally::edge::of_the_player(edge_code(edge)), op, n)
}

/// Whether a test of each opponent's own history `h` is asked of those who left the game too: what
/// they did this turn stays true (CR 800.4i). A player who did nothing passes any other test than
/// "at least one", and of those only one still in the game is meant: it refuses by name.
pub(crate) fn finds_who_left(h: History, op: Cmp, n: &Value) -> Result<bool, Refusal> {
    found(tally::found_after_leaving(id(h)?), op, n)
}

/// [`finds_who_left`], `stays` whether the count is still found once the player has left.
fn found(stays: bool, op: Cmp, n: &Value) -> Result<bool, Refusal> {
    if !stays {
        return Ok(false);
    }
    match (op, n) {
        (Cmp::Ge, Value::Fixed(1..)) | (Cmp::Gt, Value::Fixed(0..)) => Ok(true),
        _ => Err("engine:m1p history of those who did not".into()),
    }
}

/// The register holding 1 when some opponent of the controller has a tally `h`
/// that compares with `n` as `op` says, else 0 (CR 102.2, 500.4, 800.4i).
pub(in crate::routine) fn opponent(
    h: History,
    op: Cmp,
    n: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let tally = id(h)?;
    // Test-only wrong compiles (docs/hld/16-scenarios.md, "Oracle faces").
    let strict = crate::toggle::on("opponent-history-strict") && op == Cmp::Ge;
    let every = crate::toggle::on("opponent-history-every");
    let op = if strict { Cmp::Gt } else { op };
    match n {
        Value::Fixed(k) => c.tally.compares(tally, *k),
        _ => c.tally.unbounded(tally),
    }
    // CR 800.4i: a player's own history is found after they left the game too.
    let set = match finds_who_left(h, op, n)? {
        true => seats::EVERY_OPPONENT,
        false => seats::OPPONENTS,
    };
    let bound = amount(n, c, t)?;
    // Only the result stays taken (a routine has eight registers).
    let acc = t.reg()?;
    let mark = t.next;
    let (s, k) = (t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{acc}, #{}", u8::from(every)));
    let head = players::open(t);
    t.lines.push(format!("GET_TALLY r{k}, r{s}, #{tally}"));
    let (name, x, y) = match op {
        Cmp::Lt => ("LT", format!("r{k}"), bound),
        Cmp::Le => ("LE", format!("r{k}"), bound),
        Cmp::Gt => ("LT", bound, format!("r{k}")),
        Cmp::Ge => ("LE", bound, format!("r{k}")),
        Cmp::Eq => ("EQ", format!("r{k}"), bound),
        Cmp::Ne => ("NE", format!("r{k}"), bound),
    };
    t.lines.push(format!("{name} r{k}, {x}, {y}"));
    let fold = if every { "MIN" } else { "MAX" };
    t.lines.push(format!("{fold} r{acc}, r{acc}, r{k}"));
    players::close(head, |e| format!("FOR_EACH_SEAT r{s}, #{set}, #{e}"), t);
    t.next = mark;
    Ok(format!("r{acc}"))
}
