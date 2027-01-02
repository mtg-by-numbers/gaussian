//! `gx-compile::routine::m1p_costred`: a spell's own cost reductions by its target and by a number
//! (CR 601.2f, 118.7).
//!
//! `Casting::If(Is(Target(0), F), ReduceSelf(pips))`, "costs {3} less if it
//! targets a tapped creature" (CR 601.2c, 601.2f), becomes a `REDUCE` record
//! with `flag::TARGETS_MATCH` and F in `alt.filter`: stage `TOTAL` reads the
//! chosen targets, the listing any legal target passing F, and one of several is enough. A face whose
//! spell has no target slot, or modes, refuses (`engine:targets match slots`, [`has_targets`]).
//! "Costs {2} more if ..." is that much more always, and that much less if not ([`dearer`]). A filter that reads a fact the
//! target test does not fill refuses by its name (`engine:target reduction of
//! unblocked attackers`). Any other condition is a number the spell's routine
//! counts ([`castcond`](super::castcond)).
//!
//! A reduction whose count is a battlefield filter of several clauses (an
//! opponent's, a keyword, a colour, attacking, legendary, not a land) keeps the compiled filter in `alt.filter` with no type mask and no
//! subtype (`gx_prog::casting::Casting::filtered`): the engine's counted walk
//! tests each permanent against it, the caster being "you". A filter that reads
//! a fact the walk does not fill is counted by the spell's routine instead
//! ([`unfilled`](crate::filter::sites::unfilled)).

use crate::casting::pips_of;
use crate::filter::{Refusal, Subtypes};
use gx_ir::casting::Casting;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Value;
use gx_prog::casting::{self as prog, flag};

/// Appends the record of `Casting::If(cond, rule)` to `rows` (CR 601.2f, 118.7, 118.9): a reduction
/// read from the target, else a record whose number is the condition (`castcond::row`).
pub(crate) fn conditional_row(
    cond: &Cond,
    rule: &Casting,
    st: &Subtypes,
    rows: &mut crate::casting::Rows,
) -> Result<(), Refusal> {
    if let (Cond::Kicked, Casting::ReduceSelf(pips)) = (cond, rule) {
        return cheaper(pips_of(pips)?, rows);
    }
    if let Casting::AdditionalMana(more) = rule {
        return dearer(cond, more, st, rows);
    }
    let (Cond::Is(ObjRef::Target(0), f), Casting::ReduceSelf(pips)) = (cond, rule) else {
        return super::castcond::row(cond, rule, st, rows);
    };
    let mut alt = prog::Casting::NONE.alt;
    // The reduction tests the target from its characteristics alone
    // (`target_match::passes`), as the counted walk does: it fills no
    // table fact, and an attachment read refuses by `unfilled`'s name.
    let site = crate::filter::Site::SpellTarget;
    alt.filter = crate::filter::compile_with(f, site, st, gx_prog::filter::needs::ATTACHED)?;
    if let Some(fact) = crate::filter::sites::unfilled(&alt.filter, false) {
        return Err(format!("engine:target reduction of {fact}"));
    }
    if rows.records.len() >= prog::MAX_PER_FACE {
        return Err("engine:casting records".into());
    }
    rows.records.push(prog::Casting {
        flags: flag::REDUCE | flag::TARGETS_MATCH,
        pips: pips_of(pips)?,
        alt,
        ..Default::default()
    });
    Ok(())
}

/// Appends "costs `more` more while `cond` holds" as `more` always and as much less while it does not (CR 601.2f).
/// What is more is added before anything is taken off, and both are generic mana, so the total is the same. A
/// target is the only one that the spell has: of several, one that fails would not mean that all do ([`has_targets`]).
fn dearer(
    cond: &Cond,
    more: &[(Option<gx_ir::effect::Mana>, u8)],
    st: &Subtypes,
    rows: &mut crate::casting::Rows,
) -> Result<(), Refusal> {
    let mut pips = pips_of(more)?;
    let always = prog::Casting {
        flags: flag::ADDITIONAL,
        pips,
        ..Default::default()
    };
    if std::mem::take(&mut pips[gx_prog::spell::GENERIC]) == 0
        || pips != [0; 8]
        || rows.records.iter().any(prog::Casting::targets_match)
        || rows.records.len() >= prog::MAX_PER_FACE
    {
        return Err("engine:conditional cast cost rule".into());
    }
    let not = match cond {
        Cond::Is(o @ ObjRef::Target(0), f) => Cond::Is(*o, Filter::Not(Box::new(f.clone()))),
        Cond::Not(k) => (**k).clone(),
        k => Cond::Not(Box::new(k.clone())),
    };
    rows.records.push(always);
    // Wrong compile (CR 601.2f): it costs that much more whatever holds.
    if crate::toggle::on("conditional-increase-always") {
        return Ok(());
    }
    conditional_row(&not, &Casting::ReduceSelf(more.to_vec()), st, rows)
}

/// Makes the one optional cost of the face a choice of two ways, of which the second pays it and costs `cut`
/// less (CR 118.8b, 601.2b, 601.2f): the first pays nothing. Only for a cost without mana, and beside no other
/// cost with a part that is no mana.
fn cheaper(cut: gx_prog::spell::Pips, rows: &mut crate::casting::Rows) -> Result<(), Refusal> {
    let why = || Err("engine:reduction for an optional cost".into());
    let recs = &mut rows.records;
    let other = |r: &prog::Casting| r.alternative() || r.choice() || r.alt.kind != 0 || r.is_kick();
    let mut paid = recs.iter().enumerate().filter(|(_, r)| other(r));
    let (Some((at, cost)), None) = (paid.next(), paid.next()) else {
        return why();
    };
    let cost = *cost;
    let bare = cost.kicker() && cost.pips == [0; 8] && cost.alt.kind != 0;
    if !bare || recs.len() >= prog::MAX_PER_FACE || !rows.numbers.is_empty() || rows.rider != 0 {
        return why();
    }
    let way = |flags, pips, alt| prog::Casting {
        flags,
        pips,
        alt,
        ..Default::default()
    };
    recs.remove(at);
    recs.push(way(flag::CHOICE, [0; 8], prog::Casting::NONE.alt));
    recs.push(way(flag::CHOICE | flag::REDUCE, cut, cost.alt));
    Ok(())
}

/// The refusal of a count the record cannot hold.
pub(crate) const COUNT: &str = "engine:cast cost count";

/// The battlefield count of `set` as one compiled filter (CR 601.2f, 118.7a):
/// the engine tests each battlefield object against it with the caster as
/// "you", so a controller, keyword, colour, attacking, legendary or negated
/// clause rides in the filter. A set that is not the battlefield, or whose
/// filter holds no clause at all, refuses; so does one that reads a fact the
/// count does not fill ([`unfilled`](crate::filter::sites::unfilled)), by that fact's name. `counters`: this count fills those on the object.
pub(crate) fn filtered(
    set: &ObjSet,
    st: &Subtypes,
    counters: bool,
) -> Result<gx_prog::filter::Filter, Refusal> {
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
    match crate::filter::sites::unfilled(&f, counters) {
        Some(fact) => Err(format!("engine:count reduction of {fact}")),
        None => Ok(f),
    }
}

/// Refuses a face whose `TARGETS_MATCH` reduction would read targets the spell does not have: it has a target slot
/// and no modes (CR 601.2c). One that is [`dearer`] for its target has one target, neither more nor none.
pub(crate) fn has_targets(row: &crate::layout::Row) -> Result<(), Refusal> {
    let recs = &row.casting.records;
    if !recs.iter().any(prog::Casting::targets_match) {
        return Ok(());
    }
    let always = |r: &prog::Casting| r.flags == flag::ADDITIONAL && r.alt.kind == 0;
    let one = row.targets.len() == 1 && row.divide == 0;
    if row.targets.is_empty() || row.modes != 0 || recs.iter().any(always) && !one {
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
            let f = filtered(set, st, false).map_err(|err| match err.as_str() {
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
        // CR 601.2f, 102.3: each spell the caster's opponents have cast, not its own.
        Expr::WatchedBy {
            who: PlayerSet::Opponents(PlayerRef::You),
            edge: edge @ gx_ir::arith::WatchEdge::Cast,
            filter,
        } => reduce_by_watch(*edge, filter, tally::ANY_OPPONENT, st, watches),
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
