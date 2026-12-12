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
//! (`engine:targets match slots`, [`one_target`]).
//!
//! The same condition over the caster's own graveyard ("if there are N or
//! more instant and sorcery cards in your graveyard") adds `flag::FROM_YARD`
//! (a type mask only, never the card cast: CR 601.2a).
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
//! (`engine:count reduction of counters`, [`unfilled`]). A filtered count under
//! an alternative cost refuses.

use crate::casting::{pips_of, type_mask};
use crate::filter::{Refusal, Subtypes};
use gx_ir::casting::Casting;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::casting::{self as prog, flag};

/// The record of `Casting::If(cond, rule)` (CR 601.2f, 118.7, 118.9),
/// beside the face's `earlier` records.
pub(crate) fn conditional(
    cond: &Cond,
    rule: &Casting,
    st: &Subtypes,
    earlier: &[prog::Casting],
) -> Result<prog::Casting, Refusal> {
    if !matches!(rule, Casting::ReduceSelf(_) | Casting::AlternativeCost(_)) {
        return Err("engine:conditional cast cost rule".into());
    }
    if let (Cond::Is(ObjRef::Target(0), f), Casting::ReduceSelf(pips)) = (cond, rule) {
        let mut alt = prog::Casting::NONE.alt;
        alt.filter = crate::filter::compile(f, crate::filter::Site::SpellTarget, st)?;
        return Ok(prog::Casting {
            flags: flag::REDUCE | flag::TARGETS_MATCH,
            pips: pips_of(pips)?,
            alt,
            ..Default::default()
        });
    }
    // CR 702.137a, 702.173a, 118.9, 601.2b: an alternative cost offered while
    // some opponent still in the game (spectacle) or the caster (freerunning)
    // reached a this-turn tally.
    if let Casting::AlternativeCost(c) = rule
        && let Some((h, mask, n)) = tally_cond(cond)
    {
        let at_least =
            u8::try_from(n).map_err(|_| "engine:conditional cast cost condition".to_owned())?;
        if at_least == 0 {
            return Err("engine:conditional cast cost condition".into());
        }
        let tally = crate::routine::m1p::history::id(h)?;
        // CR 118.9a: one alternative cost; the stage pays one leg a cast.
        if earlier.iter().any(|r| r.alternative() || r.alt.kind != 0) {
            return Err("engine:alternative cost".into());
        }
        let base = crate::casting::alternative(c, st)?;
        return Ok(prog::Casting {
            flags: base.flags | flag::AT_LEAST | flag::TALLY,
            subtype: tally | mask,
            at_least,
            ..base
        });
    }
    if let Some(rec) = seat_counter(cond, rule, st, earlier)? {
        return Ok(rec);
    }
    let Cond::Compare(Value::Count(set), Cmp::Ge, Value::Fixed(n)) = cond else {
        return Err("engine:conditional cast cost condition".into());
    };
    let at_least =
        u8::try_from(*n).map_err(|_| "engine:conditional cast cost condition".to_owned())?;
    if at_least == 0 {
        return Err("engine:conditional cast cost condition".into());
    }
    let (mine, per_types, subtype, filter) = match counted(set, st) {
        Ok((m, p, s)) => (m, p, s, None),
        // CR 601.2f, 118.7a: the caster's own graveyard, by card types; a
        // reduction only (an alternative cost under it refuses).
        Err(e)
            if e == COUNT && matches!(rule, Casting::ReduceSelf(_)) && yard_mask(set).is_some() =>
        {
            (true, yard_mask(set).unwrap_or(0), 0, None)
        }
        // A battlefield count of more than one clause: the filter itself.
        Err(e) if e == COUNT && matches!(rule, Casting::ReduceSelf(_)) => {
            (false, 0, 0, Some(filtered(set, st)?))
        }
        Err(e) => return Err(e),
    };
    let base = match rule {
        Casting::AlternativeCost(c) => {
            // CR 118.9a: one alternative cost; the stage pays one leg a cast.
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
    let yard = if yard_mask(set).is_some() {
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

/// A this-turn tally threshold condition for a tally-gated alternative cost:
/// `(history, tally_flag_mask, threshold)` for `OpponentHistory` (CR 702.137a)
/// or caster's own `TurnHistory` (CR 702.173a).
fn tally_cond(cond: &Cond) -> Option<(gx_ir::arith::History, u16, i32)> {
    match cond {
        Cond::OpponentHistory(h, Cmp::Ge, Value::Fixed(n)) => {
            Some((*h, gx_prog::spell::tally::ANY_OPPONENT, *n))
        }
        Cond::Compare(Value::Expr(e), Cmp::Ge, Value::Fixed(n)) => match &**e {
            gx_ir::arith::Expr::TurnHistory(PlayerSet::One(PlayerRef::You), h) => Some((*h, 0, *n)),
            _ => None,
        },
        _ => None,
    }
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
/// count does not fill ([`unfilled`]), by that fact's name.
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
    match unfilled(&f) {
        Some(fact) => Err(format!("engine:count reduction of {fact}")),
        None => Ok(f),
    }
}

/// The first fact `f` reads that `gx-core::control::cast::affinity` does not
/// fill as it counts (CR 601.2f): it tests the object's signature (types,
/// colours, keywords, controller, owner, tapped, attacking, blocking, token),
/// power, toughness, mana value, subtypes, commander mark and this-turn
/// history, with the caster as "you" and no source. "Another" holds for every
/// permanent, as the spell is not one (CR 601.2a). The list names what is
/// filled, so an atom added later refuses until the count fills it.
fn unfilled(f: &gx_prog::filter::Filter) -> Option<&'static str> {
    use gx_prog::filter::{atom, cmp};
    f.atoms.iter().take(f.atoms_n.into()).find_map(|a| {
        if a.cmp & cmp::OPND_MASK != 0 {
            return Some("a computed number");
        }
        Some(match a.kind {
            atom::POWER
            | atom::TOUGHNESS
            | atom::MANA_VALUE
            | atom::SUBTYPE
            | atom::SUBTYPE_IN
            | atom::SOURCE
            | atom::TYPE_ANY
            | atom::COMMANDER
            | atom::ENTERED_THIS_TURN
            | atom::WAS_DEALT_DAMAGE_THIS_TURN
            | atom::ATTACKED_THIS_TURN
            | atom::DEALT_DAMAGE_THIS_TURN => return None,
            atom::COUNTERS => "counters",
            atom::WORN => "attachment state",
            atom::ATTACHED | atom::ATTACHED_TO_SOURCE | atom::ATTACHED_TO_TARGET => "an attachment",
            atom::ATTACKING_SEAT | atom::ATTACKED_CONTROLLER_THIS_COMBAT => "the attacked player",
            atom::UNBLOCKED => "unblocked attackers",
            atom::CHOSEN_TYPE | atom::CHOSEN_COLOUR => "a chosen value",
            atom::DEALT_TO_CONTROLLER => "damage by the source",
            atom::SEAT_OFFSET | atom::DEFENDING_PLAYER | atom::EVENT_PLAYER | atom::PROTECTOR => {
                "a named player"
            }
            atom::TARGET_REF => "a target",
            _ => "another fact",
        })
    })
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
