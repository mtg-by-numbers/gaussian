//! `gx-compile::routine::m1p_costred`: the M1P-13b lane's compile path: a
//! spell's own conditional cost reduction (CR 601.2f, 118.7).
//!
//! `Casting::If(cond, ReduceSelf(pips))` whose condition counts permanents on
//! the battlefield, "if you control N or more X" or "if there are N or more X
//! on the battlefield", becomes one counted `PER_TYPE` record with
//! `flag::AT_LEAST` and `at_least` N: the engine's counted walk
//! (`gx-core::control::cast::affinity`) applies `pips` once while the count
//! reaches N, read as the total cost is determined. X is card types (one, or
//! any of several) or one subtype.
//!
//! `Casting::If(cond, AlternativeCost(cost))` under the same condition ("you
//! may pay {B} rather than pay this spell's mana cost if there are thirteen
//! or more creatures on the battlefield", CR 118.9, 601.2b) becomes the
//! alternative-cost record (`casting::alternative`) with `flag::AT_LEAST` and
//! the same count fields, or with `flag::AT_LEAST | flag::TALLY` and the
//! `gx_prog::spell::tally` id (with `ANY_OPPONENT`) in `subtype` for
//! `Cond::OpponentHistory(h, Ge, n)` (CR 702.137a spectacle) or for a caster
//! this-turn tally comparison (CR 702.173a freerunning): the engine offers it,
//! in the listing and at the announce stage, only while the count or tally
//! reaches N (`gx-core::control::cast::origin::alt_cast`). One alternative cost
//! and one leg a face, as an unconditional alternative cost.
//!
//! `Casting::If(Is(Target(0), F), ReduceSelf(pips))`, "costs {3} less if it
//! targets a tapped creature" (CR 601.2c, 601.2f), becomes a `REDUCE` record
//! with `flag::TARGETS_MATCH` and F in `alt.filter`: stage `TOTAL` reads the
//! chosen target, the listing any legal target passing F. A face whose spell
//! has another number of target slots than one, or modes, refuses
//! (`engine:targets match slots`, [`one_target`]); a filter that reads a fact the
//! target test does not fill refuses by its name (`engine:target reduction of
//! unblocked attackers`).
//!
//! The same condition over the caster's own graveyard ("if there are N or
//! more instant and sorcery cards in your graveyard") adds `flag::FROM_YARD`
//! (a type mask only, never the card cast: CR 601.2a).
//!
//! `Casting::If(cond, ReduceSelf(pips))` under a this-turn tally ("costs {3}
//! less if you've gained 3 or more life this turn", "if a creature died this
//! turn", "if an opponent cast two or more spells this turn", CR 601.2f, 118.7,
//! 700.4) becomes a `REDUCE | AT_LEAST | TALLY` record with the tally id
//! in `subtype` (`EVERY_SEAT` or `ANY_OPPONENT` as the condition names them):
//! the engine applies `pips` once while the tally reaches N, read as the total
//! cost is determined. A tally `act` writes only for a program that reads it, or
//! one no compile path reads, refuses as the condition.
//!
//! Refused by name, never read wrongly: another rule under the condition
//! (`engine:conditional cast cost rule`: an additional cost, flash), a second
//! alternative cost or leg (`engine:alternative cost`), another condition
//! (`engine:conditional cast cost condition`), and a count of another set or
//! filter (`engine:conditional cast cost count`).
//!
//! A reduction whose count is a battlefield filter of several clauses (an
//! opponent's, a keyword, a colour, attacking, legendary, not a land) keeps the compiled filter in `alt.filter` with no type mask and no
//! subtype (`gx_prog::casting::Casting::filtered`): the engine's counted walk
//! tests each permanent against it, the caster being "you". A filter that reads
//! a fact the walk does not fill refuses by the fact's name
//! (`engine:count reduction of counters`, [`unfilled`](crate::filter::sites::unfilled)).
//! A filtered count under an alternative cost of mana alone ("you may pay {B}
//! rather than pay this spell's mana cost if two or more creatures are
//! attacking", CR 118.9, 601.2b) holds the same filter; one whose cost has a leg
//! of its own refuses, the leg using the record's filter.

use crate::casting::{pips_of, type_mask};
use crate::filter::{Refusal, Subtypes};
use gx_ir::casting::Casting;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::casting::{self as prog, flag};

/// The record of `Casting::If(cond, rule)` (CR 601.2f, 118.7, 118.9),
/// beside the face's `earlier` records.
fn conditional(
    cond: &Cond,
    rule: &Casting,
    st: &Subtypes,
    earlier: &[prog::Casting],
    watches: Option<&mut Vec<gx_prog::spell::tally::Watch>>,
) -> Result<prog::Casting, Refusal> {
    if !matches!(rule, Casting::ReduceSelf(_) | Casting::AlternativeCost(_)) {
        return Err("engine:conditional cast cost rule".into());
    }
    if let (Cond::Is(ObjRef::Target(0), f), Casting::ReduceSelf(pips)) = (cond, rule) {
        let mut alt = prog::Casting::NONE.alt;
        // The reduction tests the target from its characteristics alone
        // (`target_match::passes`), as the counted walk does: it fills no
        // table fact, and an attachment read refuses by `unfilled`'s name.
        let site = crate::filter::Site::SpellTarget;
        alt.filter = crate::filter::compile_with(f, site, st, gx_prog::filter::needs::ATTACHED)?;
        if let Some(fact) = crate::filter::sites::unfilled(&alt.filter) {
            return Err(format!("engine:target reduction of {fact}"));
        }
        return Ok(prog::Casting {
            flags: flag::REDUCE | flag::TARGETS_MATCH,
            pips: pips_of(pips)?,
            alt,
            ..Default::default()
        });
    }
    if let Some(rec) = tally(cond, rule, st, earlier, watches)? {
        return Ok(rec);
    }
    if let Some(rec) = seat_counter(cond, rule, st, earlier)? {
        return Ok(rec);
    }
    if let Some(rec) = no_hand_cards(cond, rule, st, earlier)? {
        return Ok(rec);
    }
    let (set, at_least) = cond_set(cond)?;
    let (mine, per_types, subtype, filter) = match counted(&set, st) {
        Ok((m, p, s)) => (m, p, s, None),
        // CR 601.2f, 118.7a: the caster's own graveyard, by card types; a
        // reduction only (an alternative cost under it refuses).
        Err(e)
            if e == COUNT
                && matches!(rule, Casting::ReduceSelf(_))
                && yard_mask(&set).is_some() =>
        {
            (true, yard_mask(&set).unwrap_or(0), 0, None)
        }
        // A battlefield count of more than one clause: the filter itself.
        Err(e) if e == COUNT => (false, 0, 0, Some(filtered(&set, st)?)),
        Err(e) => return Err(e),
    };
    let base = match rule {
        Casting::AlternativeCost(c) => {
            // CR 118.9a: one alternative cost; the stage pays one leg a cast.
            if earlier.iter().any(|r| r.alternative() || r.alt.kind != 0) {
                return Err("engine:alternative cost".into());
            }
            let alt = crate::casting::alternative(c, st)?;
            // The record's filter holds the count's, so a cost with a leg of
            // its own (a tap or a sacrifice) keeps refusing.
            if filter.is_some() && alt.alt.kind != 0 {
                return Err(COUNT.into());
            }
            alt
        }
        Casting::ReduceSelf(pips) => prog::Casting {
            flags: flag::REDUCE | flag::PER_TYPE,
            pips: pips_of(pips)?,
            ..Default::default()
        },
        _ => return Err("engine:conditional cast cost rule".into()),
    };
    let yard = if yard_mask(&set).is_some() {
        flag::FROM_YARD
    } else {
        0
    };
    let whose = if mine { 0 } else { flag::ANY_CONTROLLER } | yard;
    let mut alt = base.alt;
    if let Some(f) = filter {
        alt.filter = f;
    }
    Ok(prog::Casting {
        flags: base.flags | flag::AT_LEAST | whose,
        per_types,
        subtype,
        at_least,
        alt,
        ..base
    })
}

/// A reduction or alternative cost gated on a this-turn tally reaching N
/// (CR 702.137a, 702.173a, 601.2f, 118.7, 118.9, 601.2b, 700.4), else `None`.
fn tally(
    cond: &Cond,
    rule: &Casting,
    st: &Subtypes,
    earlier: &[prog::Casting],
    watches: Option<&mut Vec<gx_prog::spell::tally::Watch>>,
) -> Result<Option<prog::Casting>, Refusal> {
    let Some((h, mask, n)) = tally_cond(cond) else {
        return Ok(None);
    };
    if !matches!(rule, Casting::AlternativeCost(_) | Casting::ReduceSelf(_)) {
        return Ok(None);
    }
    let at_least =
        u8::try_from(n).map_err(|_| "engine:conditional cast cost condition".to_owned())?;
    if at_least == 0 {
        return Err("engine:conditional cast cost condition".into());
    }
    let tally = match (h, watches) {
        (Counted::Kept(h), _) => crate::routine::m1p::history::id(h)?,
        (Counted::Watch(edge, f), Some(ws)) => {
            crate::routine::m1p::history::watch_in(edge, f, ws, st)?
        }
        (Counted::Watch(..), None) => {
            return Err("engine:conditional cast cost condition".into());
        }
    };
    // CR 601.2f, 118.7: a reduction while the tally reaches N, read as the
    // total cost is determined. `layout::Row::tally_clamp` registers casting
    // tally records for `LEFT_GRAVEYARD`; other gated tallies keep refusing.
    if let Casting::ReduceSelf(pips) = rule {
        if tally < 32
            && gx_prog::spell::tally::GATED & (1 << tally) != 0
            && tally != gx_prog::spell::tally::LEFT_GRAVEYARD
        {
            return Err("engine:conditional cast cost condition".into());
        }
        return Ok(Some(prog::Casting {
            flags: flag::REDUCE | flag::AT_LEAST | flag::TALLY,
            pips: pips_of(pips)?,
            subtype: tally | mask,
            at_least,
            ..Default::default()
        }));
    }
    let Casting::AlternativeCost(c) = rule else {
        return Err("engine:conditional cast cost rule".into());
    };
    if mask & gx_prog::spell::tally::EVERY_SEAT != 0 {
        return Err("engine:conditional cast cost condition".into());
    }
    // CR 118.9a: one alternative cost; the stage pays one leg a cast.
    if earlier.iter().any(|r| r.alternative() || r.alt.kind != 0) {
        return Err("engine:alternative cost".into());
    }
    let base = crate::casting::alternative(c, st)?;
    Ok(Some(prog::Casting {
        flags: base.flags | flag::AT_LEAST | flag::TALLY,
        subtype: tally | mask,
        at_least,
        ..base
    }))
}

/// Chained records for `Casting::If(Cond::All(conds), ReduceSelf(pips))`
/// (CR 601.2f, 118.7): records `0..k-1` set [`flag::AND_NEXT`] with zero pips.
pub(crate) fn conditional_all(
    conds: &[Cond],
    rule: &Casting,
    st: &Subtypes,
    earlier: &[prog::Casting],
    mut watches: Option<&mut Vec<gx_prog::spell::tally::Watch>>,
) -> Result<Vec<prog::Casting>, Refusal> {
    if conds.len() < 2 || !matches!(rule, Casting::ReduceSelf(_)) {
        return Err("engine:conditional cast cost condition".into());
    }
    let mut recs = Vec::with_capacity(conds.len());
    for c in conds {
        let rec = conditional(c, rule, st, earlier, watches.as_deref_mut())?;
        if !rec.at_least() || !(rec.counted() || rec.seat_counter() || rec.tally()) {
            return Err("engine:conditional cast cost condition".into());
        }
        recs.push(rec);
    }
    let last = recs.len() - 1;
    for rec in &mut recs[..last] {
        rec.flags |= flag::AND_NEXT;
        rec.pips = [0; 8];
    }
    Ok(recs)
}

/// Compiles `Casting::If(cond, rule)` into `rows` (CR 601.2f, 118.7, 118.9):
/// the packed record that holds its condition ([`packed_row`]), else one whose
/// condition sits beside it (`castcond::row`), else the first one's refusal.
pub(crate) fn conditional_row(
    cond: &Cond,
    rule: &Casting,
    st: &Subtypes,
    rows: &mut crate::casting::Rows,
    watches: Option<&mut Vec<gx_prog::spell::tally::Watch>>,
) -> Result<(), Refusal> {
    packed_row(cond, rule, st, rows, watches)
        .or_else(|e| crate::routine::m1p::castcond::row(cond, rule, st, rows, e))
}

/// The records that hold their condition themselves, chaining conjunctive
/// reductions via [`flag::AND_NEXT`].
fn packed_row(
    cond: &Cond,
    rule: &Casting,
    st: &Subtypes,
    rows: &mut crate::casting::Rows,
    watches: Option<&mut Vec<gx_prog::spell::tally::Watch>>,
) -> Result<(), Refusal> {
    let recs = match (cond, rule) {
        (Cond::All(cs), Casting::ReduceSelf(_)) if cs.len() >= 2 => {
            conditional_all(cs, rule, st, &rows.records, watches)?
        }
        _ => vec![conditional(cond, rule, st, &rows.records, watches)?],
    };
    if rows.records.len() + recs.len() > prog::MAX_PER_FACE {
        return Err("engine:casting records".into());
    }
    rows.records.extend(recs);
    Ok(())
}

/// CR 702.125a: a reduction counted by the caster's living opponents.
pub(crate) fn per_opponent(m: &gx_ir::casting::Pips) -> Result<prog::Casting, Refusal> {
    Ok(prog::Casting {
        flags: flag::REDUCE | flag::SEAT_COUNTER,
        pips: pips_of(m)?,
        subtype: gx_prog::spell::tally::ANY_OPPONENT | prog::LIVING_OPPONENTS,
        ..Default::default()
    })
}

/// The refusal of a count the record cannot hold.
pub(crate) const COUNT: &str = "engine:conditional cast cost count";

/// A casting reduction or alternative cost gated on a living opponent having
/// at least `n` seat counters (CR 122.1f, 601.2f, 118.7, 118.9; corrupted).
fn seat_counter(
    cond: &Cond,
    rule: &Casting,
    st: &Subtypes,
    earlier: &[prog::Casting],
) -> Result<Option<prog::Casting>, Refusal> {
    let Cond::OpponentCounters(k, Cmp::Ge, Value::Fixed(n)) = cond else {
        return Ok(None);
    };
    let at_least =
        u8::try_from(*n).map_err(|_| "engine:conditional cast cost condition".to_owned())?;
    if at_least == 0 {
        return Err("engine:conditional cast cost condition".into());
    }
    let id = u16::from(crate::routine::counter::seat_of(*k)?) | gx_prog::spell::tally::ANY_OPPONENT;
    let base = match rule {
        Casting::ReduceSelf(pips) => prog::Casting {
            flags: flag::REDUCE,
            pips: pips_of(pips)?,
            ..Default::default()
        },
        Casting::AlternativeCost(c) => {
            if earlier.iter().any(|r| r.alternative() || r.alt.kind != 0) {
                return Err("engine:alternative cost".into());
            }
            crate::casting::alternative(c, st)?
        }
        _ => return Err("engine:conditional cast cost rule".into()),
    };
    Ok(Some(prog::Casting {
        flags: base.flags | flag::AT_LEAST | flag::SEAT_COUNTER,
        subtype: id,
        at_least,
        ..base
    }))
}

/// What a cost condition counts this turn: a tally kept for every game, or a watch.
enum Counted<'c> {
    /// A fixed tally.
    Kept(gx_ir::arith::History),
    /// The events of one edge that a filter passes.
    Watch(gx_ir::arith::WatchEdge, &'c Filter),
}

/// A this-turn tally threshold condition for a tally-gated alternative cost:
/// `(what is counted, tally_flag_mask, threshold)` for `OpponentHistory` (CR 702.137a)
/// or caster's own `TurnHistory` (CR 702.173a).
fn tally_cond(cond: &Cond) -> Option<(Counted<'_>, u16, i32)> {
    match cond {
        Cond::OpponentHistory(h, Cmp::Ge, Value::Fixed(n)) => {
            Some((Counted::Kept(*h), gx_prog::spell::tally::ANY_OPPONENT, *n))
        }
        Cond::Compare(Value::Expr(e), Cmp::Ge, Value::Fixed(n)) => match &**e {
            gx_ir::arith::Expr::TurnHistory(PlayerSet::One(PlayerRef::You), h) => {
                Some((Counted::Kept(*h), 0, *n))
            }
            // "A creature died this turn": the sum over every seat (CR 700.4).
            gx_ir::arith::Expr::TurnHistory(PlayerSet::All, h) => {
                Some((Counted::Kept(*h), gx_prog::spell::tally::EVERY_SEAT, *n))
            }
            gx_ir::arith::Expr::Watched { edge, filter } => {
                Some((Counted::Watch(*edge, filter), 0, *n))
            }
            // "An opponent did it": some opponent has one exactly when their sum does.
            gx_ir::arith::Expr::WatchedBy {
                who: PlayerSet::Opponents(PlayerRef::You),
                edge,
                filter,
            } if *n == 1 => Some((
                Counted::Watch(*edge, filter),
                gx_prog::spell::tally::ANY_OPPONENT,
                *n,
            )),
            _ => None,
        },
        _ => None,
    }
}

/// The card-type mask of a count of cards in the caster's own hand
/// ("no land cards in hand", CR 118.9, 601.2b, 601.2f), or `None` for any
/// other set (a subtype, another player's or every hand).
fn hand_mask(set: &ObjSet) -> Option<u16> {
    let ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter,
    } = set
    else {
        return None;
    };
    type_mask(filter)
}

/// A reduction or alternative cost gated on having zero cards of a card-type
/// mask in the caster's hand ("if you have no land cards in hand", CR 118.9,
/// 601.2b, 601.2f), else `None`.
fn no_hand_cards(
    cond: &Cond,
    rule: &Casting,
    st: &Subtypes,
    earlier: &[prog::Casting],
) -> Result<Option<prog::Casting>, Refusal> {
    let Cond::Compare(Value::Count(set), Cmp::Eq, Value::Fixed(0)) = cond else {
        return Ok(None);
    };
    let Some(per_types) = hand_mask(set) else {
        return Ok(None);
    };
    let base = match rule {
        Casting::AlternativeCost(c) => {
            if earlier.iter().any(|r| r.alternative() || r.alt.kind != 0) {
                return Err("engine:alternative cost".into());
            }
            crate::casting::alternative(c, st)?
        }
        Casting::ReduceSelf(pips) => prog::Casting {
            flags: flag::REDUCE | flag::PER_TYPE,
            pips: pips_of(pips)?,
            ..Default::default()
        },
        _ => return Err("engine:conditional cast cost rule".into()),
    };
    Ok(Some(prog::Casting {
        flags: base.flags | flag::AT_LEAST | flag::AT_MOST | flag::FROM_HAND,
        per_types,
        at_least: 0,
        ..base
    }))
}

/// The card-type mask of a count of cards in the caster's own graveyard
/// ("N or more creature cards in your graveyard", CR 601.2f, 118.7a), or
/// `None` for any other set (a subtype, another player's or every graveyard).
fn yard_mask(set: &ObjSet) -> Option<u16> {
    let ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter,
    } = set
    else {
        return None;
    };
    type_mask(filter)
}

/// The battlefield count of `set` as one compiled filter (CR 601.2f, 118.7a):
/// the engine tests each battlefield object against it with the caster as
/// "you", so a controller, keyword, colour, attacking, legendary or negated
/// clause rides in the filter. A set that is not the battlefield, or whose
/// filter holds no clause at all, refuses; so does one that reads a fact the
/// count does not fill ([`unfilled`](crate::filter::sites::unfilled)), by that fact's name.
pub(crate) fn filtered(set: &ObjSet, st: &Subtypes) -> Result<gx_prog::filter::Filter, Refusal> {
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = set
    else {
        return Err(COUNT.into());
    };
    // Every `needs` bit passes here, so `unfilled` names the one that fails.
    let f = crate::filter::compile_with(filter, crate::filter::Site::Other, st, u16::MAX)?;
    if f.is_any() {
        return Err(COUNT.into());
    }
    match crate::filter::sites::unfilled(&f) {
        Some(fact) => Err(format!("engine:count reduction of {fact}")),
        None => Ok(f),
    }
}

/// The battlefield count of `set`: whether only the caster's permanents
/// count, and the card-type mask or the subtype id they must have.
fn counted(set: &ObjSet, st: &Subtypes) -> Result<(bool, u16, u16), Refusal> {
    let bad = || COUNT.to_owned();
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = set
    else {
        return Err(bad());
    };
    let mut clauses = Vec::new();
    flatten(filter, &mut clauses);
    let mut mine = false;
    let mut rest = None;
    for c in clauses {
        match c {
            Filter::Permanent => {}
            Filter::Controller(Relation::You) if !mine => mine = true,
            _ if rest.is_none() => rest = Some(c),
            _ => return Err(bad()),
        }
    }
    match rest.ok_or_else(bad)? {
        Filter::Subtype(s) => Ok((mine, 0, st.id(s)?)),
        f => Ok((mine, type_mask(f).ok_or_else(bad)?, 0)),
    }
}

/// Extracts the counted `ObjSet` and positive threshold from a conditional
/// cast-cost gate (`Compare(Count)` or `OpponentCount >= 1`).
fn cond_set(cond: &Cond) -> Result<(std::borrow::Cow<'_, ObjSet>, u8), Refusal> {
    let (set, n): (std::borrow::Cow<'_, ObjSet>, i32) = match cond {
        Cond::Compare(Value::Count(set), Cmp::Ge, Value::Fixed(n)) => {
            (std::borrow::Cow::Borrowed(set), *n)
        }
        Cond::OpponentCount(f, Cmp::Ge, Value::Fixed(1)) => {
            (std::borrow::Cow::Owned(opponent_battlefield(f)?), 1)
        }
        _ => return Err("engine:conditional cast cost condition".into()),
    };
    let at_least =
        u8::try_from(n).map_err(|_| "engine:conditional cast cost condition".to_owned())?;
    if at_least == 0 {
        return Err("engine:conditional cast cost condition".into());
    }
    Ok((set, at_least))
}

/// Rewrites `Cond::OpponentCount(f, Ge, 1)` on the battlefield (where "you"
/// names the opponent) to a shared-battlefield `ObjSet` with
/// `Filter::Controller(Relation::Opponent)` (CR 601.2f, 102.2).
fn opponent_battlefield(f: &Filter) -> Result<ObjSet, Refusal> {
    let mut leaves = Vec::new();
    flatten(f, &mut leaves);
    let has_bf = leaves.contains(&&Filter::Zone(Zone::Battlefield));
    let has_you = leaves.contains(&&Filter::Controller(Relation::You));
    let bad = leaves.iter().any(|x| {
        matches!(x, Filter::Owner(_))
            || matches!(x, Filter::Zone(z) if *z != Zone::Battlefield)
            || matches!(x, Filter::Controller(r) if *r != Relation::You)
    });
    if !has_bf || !has_you || bad {
        return Err("engine:conditional cast cost condition".into());
    }
    let mut rest: Vec<Filter> = leaves
        .into_iter()
        .filter(|x| {
            !matches!(
                x,
                Filter::Zone(Zone::Battlefield)
                    | Filter::Controller(Relation::You)
                    | Filter::Any
                    | Filter::Permanent
            )
        })
        .cloned()
        .collect();
    if rest.iter().any(mentions_you) {
        return Err("engine:conditional cast cost condition".into());
    }
    rest.push(Filter::Controller(Relation::Opponent));
    let filter = if rest.len() == 1 {
        rest.remove(0)
    } else {
        Filter::AllOf(rest)
    };
    Ok(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    })
}

/// Whether `f` mentions any player relation that would change meaning when
/// moved from an opponent's viewpoint to the caster's.
fn mentions_you(f: &Filter) -> bool {
    match f {
        Filter::Controller(_)
        | Filter::Owner(_)
        | Filter::AttackingPlayer(_)
        | Filter::AttackingPlayerOrWalker(_)
        | Filter::DealtDamageToPlayer { .. }
        | Filter::HasTargetPlayer(Some(_))
        | Filter::SharesColourAmong(gx_ir::filter::ColourAmong::YourCreatures) => true,
        Filter::AllOf(xs) | Filter::AnyOf(xs) => xs.iter().any(mentions_you),
        Filter::Not(x)
        | Filter::AttachedToMatching(x)
        | Filter::HasTargetMatching(x)
        | Filter::NthCast(x, _)
        | Filter::AbilityOf(x) => mentions_you(x),
        _ => false,
    }
}

/// The clauses of `f`, nested `AllOf`s opened.
fn flatten<'a>(f: &'a Filter, out: &mut Vec<&'a Filter>) {
    match f {
        Filter::AllOf(xs) => xs.iter().for_each(|x| flatten(x, out)),
        x => out.push(x),
    }
}

/// Refuses a face whose `TARGETS_MATCH` reduction would read a target the
/// spell does not have alone: the spell has exactly one target slot and no
/// modes (CR 601.2c), so target 0 is the target the condition names.
pub(crate) fn one_target(row: &crate::layout::Row) -> Result<(), Refusal> {
    let reads = row.casting.records.iter().any(prog::Casting::targets_match);
    if reads && (row.targets.len() != 1 || row.modes != 0) {
        return Err("engine:targets match slots".into());
    }
    Ok(())
}

/// Compiles a generic value-counted self-reduction (`Casting::ReduceByValue`,
/// CR 601.2f, 118.7a): party size, devotion, scaled zone counts, filtered
/// battlefield power sums, and this-turn / watched tallies.
pub(crate) fn reduce_by_value(
    v: &Value,
    st: &Subtypes,
    watches: Option<&mut Vec<gx_prog::spell::tally::Watch>>,
) -> Result<prog::Casting, Refusal> {
    use gx_ir::arith::Expr;
    use gx_prog::spell::GENERIC;

    let (mult, inner) = match v {
        Value::Expr(e) => match &**e {
            Expr::Mul(Value::Fixed(k), inner) | Expr::Mul(inner, Value::Fixed(k))
                if (1..=255).contains(k) =>
            {
                (*k as u8, inner)
            }
            _ => (1u8, v),
        },
        _ => (1u8, v),
    };
    let mut r = match inner {
        Value::Count(set) => crate::casting::by_count(set, st)?,
        Value::Expr(e) => reduce_by_expr(e, st, watches)?,
        _ => return Err("engine:value reduction".into()),
    };
    r.pips[GENERIC] = mult;
    Ok(r)
}

fn reduce_by_expr(
    e: &gx_ir::arith::Expr,
    st: &Subtypes,
    watches: Option<&mut Vec<gx_prog::spell::tally::Watch>>,
) -> Result<prog::Casting, Refusal> {
    use gx_ir::arith::{Expr, History};
    use gx_ir::filter::Prop;
    use gx_prog::spell::tally;

    match e {
        Expr::PartySize(PlayerRef::You) => Ok(prog::Casting {
            flags: flag::REDUCE | flag::VALUE,
            ..Default::default()
        }),
        // Wrong compile (scenario mutant): devotion to every colour.
        Expr::Devotion(mask) if mask & 0x1F != 0 => {
            let all = crate::toggle::on("devotion-reduction-any-colour");
            let mask = if all { 0x1F } else { mask & 0x1F };
            Ok(prog::Casting {
                flags: flag::REDUCE | flag::VALUE,
                subtype: u16::from(mask),
                ..Default::default()
            })
        }
        // CR 601.2f, 118.7a: sum of power of battlefield permanents passing a filter.
        Expr::Sum(Prop::Power, set) => {
            let f = filtered(set, st).map_err(|err| match err.as_str() {
                COUNT => "engine:count reduction".to_owned(),
                _ => err,
            })?;
            let mut r = prog::Casting {
                flags: flag::REDUCE | flag::PER_TYPE | flag::PER_POWER | flag::ANY_CONTROLLER,
                ..Default::default()
            };
            r.alt.filter = f;
            Ok(r)
        }
        // CR 601.2f, 118.7a, 500.4: this-turn tally of the caster or every seat.
        Expr::TurnHistory(who, h) => {
            let tid = crate::routine::m1p::history::id(*h)?;
            if !tally::readable(tid) {
                return Err("engine:value reduction".into());
            }
            let mask = match who {
                PlayerSet::All => tally::EVERY_SEAT,
                PlayerSet::One(PlayerRef::You) if *h != History::CreaturesDied => 0,
                _ => return Err("engine:value reduction".into()),
            };
            Ok(prog::Casting {
                flags: flag::REDUCE | flag::TALLY,
                subtype: tid | mask,
                ..Default::default()
            })
        }
        // CR 601.2f, 118.7a, 508.1a: watched tally of the caster or every seat.
        Expr::Watched { edge, filter } => reduce_by_watch(*edge, filter, 0, st, watches),
        Expr::WatchedBy {
            who: PlayerSet::All,
            edge,
            filter,
        } => reduce_by_watch(*edge, filter, tally::EVERY_SEAT, st, watches),
        _ => Err("engine:value reduction".into()),
    }
}

fn reduce_by_watch(
    edge: gx_ir::arith::WatchEdge,
    filter: &Filter,
    mask: u16,
    st: &Subtypes,
    watches: Option<&mut Vec<gx_prog::spell::tally::Watch>>,
) -> Result<prog::Casting, Refusal> {
    let Some(ws) = watches else {
        return Err("engine:value reduction".into());
    };
    let id = crate::routine::m1p::history::watch_in(edge, filter, ws, st)?;
    Ok(prog::Casting {
        flags: flag::REDUCE | flag::TALLY,
        subtype: id | mask,
        ..Default::default()
    })
}
