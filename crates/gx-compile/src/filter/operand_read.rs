//! `gx-compile::filter::operand_read`: a compare against a value read from the
//! game once per scan (CR 601.2c, 602.2b, 603.3d, 608.2b, 509.1b): a count
//! ([`kind::COUNT`]), a property of the source ([`kind::PROP_OF`]), the
//! greatest `prop` over a battlefield set ([`kind::MOST`]) and the
//! controller's life total ([`kind::LIFE`]), the controller's life gained or
//! lost this turn ([`kind::TALLY`], CR 500.4) and the mana spent to cast the
//! source ([`kind::MANA_SPENT`], CR 601.2h). A sum with a constant folds the
//! constant into the atom. Any other shape keeps refusing
//! `engine:filter number`. A trigger's target ([`Site::TriggerTarget`]) also
//! reads the total of a property over the trigger's event group
//! ([`kind::SUM_GROUP`], CR 603.2c, 608.2h): the group is held by the stack
//! object, so a pending trigger (checked for a legal target before it is put,
//! CR 603.3d) leaves that target to the stage that chooses it. The event's
//! amount ([`kind::EVENT_AMOUNT`], CR 603.2) is read there in the same way.

use gx_ir::arith::{Expr, History};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet, Prop};
use gx_ir::value::Value;
use gx_prog::filter::{MAX_TARGET_REFS, Operand, mana_spent, needs, operand::kind};

use super::{Refusal, Site, Subtypes, operand::NUMBER, prop_atom};
use crate::count::{COUNT_HAND, COUNT_PLUS_YARD, COUNT_YARD};

/// The [`needs`] bits a target site fills for these operands.
pub(super) const AT_TARGET: u16 = needs::OPERANDS;
/// The [`needs`] bits a blocking restriction fills for these operands.
pub(super) const AT_COMBAT: u16 = needs::OPERANDS;
/// The [`needs`] bits a trigger's subject test fills for these operands:
/// a characteristic or counter count of the source ([`kind::PROP_OF`],
/// [`kind::COUNTERS_OF`]), read as the event is seen (CR 122.1, 603.2, 603.4).
pub(super) const AT_TRIGGER: u16 = needs::OPERANDS;

/// The X the ability's source was cast with, which the amount of its own enters trigger is
/// (CR 107.3m): the operand's `reg` tells the two apart for the row's check alone.
pub(super) const CAST_X: Operand = Operand {
    kind: kind::EVENT_AMOUNT,
    reg: kind::CAST_X,
    ..Operand::NONE
};

/// The operand for `v` and the constant folded into the atom.
pub(super) fn compile(v: &Value, site: Site, st: &Subtypes) -> Result<(Operand, i16), Refusal> {
    // A routine op reads its values into registers first (`operand_reg`).
    if site == Site::Routine {
        return Err(NUMBER.into());
    }
    let (k, x) = split(v)?;
    let o = operand(x, st)?;
    // CR 603.2: the trigger path reads only the source's own characteristic, counters or choice.
    if site == Site::TriggerSubject
        && !matches!(o.kind, kind::PROP_OF | kind::COUNTERS_OF | kind::CHOSEN)
    {
        return Err(NUMBER.into());
    }
    // CR 607.2d: only the trigger path reads what the source chose as it entered.
    if o.kind == kind::CHOSEN && site != Site::TriggerSubject {
        return Err("engine:chosen value site".into());
    }
    // CR 115.3: only a later target is chosen with an earlier one known.
    if o.of_target().is_some()
        && !matches!(
            site,
            Site::SpellTarget | Site::AbilityTarget | Site::TriggerTarget
        )
    {
        return Err(NUMBER.into());
    }
    if o.of_host() && site != Site::Combat {
        return Err(NUMBER.into());
    }
    if matches!(o.kind, kind::SUM_GROUP | kind::EVENT_AMOUNT) && site != Site::TriggerTarget {
        return Err(NUMBER.into());
    }
    Ok((o, k))
}

/// The number `v` as attackers or blockers are declared (CR 508.1h, 509.1d): one that is read of the game then, with
/// nothing added to it.
pub(crate) fn declared(v: &Value, st: &Subtypes) -> Result<Operand, Refusal> {
    match compile(v, Site::Combat, st)? {
        // What was spent for a spell is noted only where a filter asks for it.
        (o, 0) if o.kind != kind::MANA_SPENT => Ok(o),
        _ => Err(NUMBER.into()),
    }
}

/// `v` as a constant and the computed value it adds to: `Add(Fixed(k), x)` or
/// `Add(x, Fixed(k))` folds `k` into the atom; any other `v` has constant 0.
fn split(v: &Value) -> Result<(i16, &Value), Refusal> {
    let Value::Expr(e) = v else {
        return Ok((0, v));
    };
    let (Expr::Add(Value::Fixed(k), x) | Expr::Add(x, Value::Fixed(k))) = &**e else {
        return Ok((0, v));
    };
    // Two constants are not a computed value.
    if matches!(x, Value::Fixed(_)) {
        return Err(NUMBER.into());
    }
    let k = i16::try_from(*k).map_err(|_| "compile:filter constant".to_owned())?;
    Ok((k, x))
}

fn with_ext(o: Operand, ext: u16) -> Operand {
    Operand { ext, ..o }
}

fn operand(x: &Value, st: &Subtypes) -> Result<Operand, Refusal> {
    let read = |kind, prop, reg, arg| Operand {
        ext: 0,
        kind,
        prop,
        reg,
        arg,
    };
    match x {
        // CR 107.1a: the number of objects, counted as the walk of a counted
        // part counts them (`crate::count`).
        Value::Count(_) => crate::count::packed(x, st)
            .map(|(a, e)| with_ext(read(kind::COUNT, 0, 0, a), e))
            .ok_or_else(|| NUMBER.into()),
        Value::Expr(e) => match &**e {
            // CR 305.6: the basic land types among permanents.
            Expr::Distinct(..) => crate::count::distinct_on_field(x, st)
                .map(|(a, e)| with_ext(read(kind::COUNT, 0, 0, a), e))
                .ok_or_else(|| NUMBER.into()),
            // Two counts of one quality in the battlefield and graveyards.
            Expr::Add(Value::Count(_), Value::Count(_)) => crate::count::packed(x, st)
                .map(|(a, e)| with_ext(read(kind::COUNT, 0, 0, a), e))
                .ok_or_else(|| NUMBER.into()),
            // CR 113.7a, 608.2h: a characteristic of the source, as it is
            // now or as it last existed.
            Expr::Of(p, ObjRef::Source) => Ok(read(kind::PROP_OF, prop_atom(*p)?, 0, 0)),
            // CR 301.5, 303.4: one of what the source is attached to, which only a combat check of an
            // attached subject reads (`compile`).
            Expr::Of(p, ObjRef::AttachedToSource) => {
                Ok(read(kind::PROP_OF, prop_atom(*p)?, kind::HOST, 0))
            }
            // CR 115.3, 601.2c: a characteristic of an earlier target of the same spell or ability.
            Expr::Of(p, ObjRef::Target(i)) if usize::from(*i) < MAX_TARGET_REFS => {
                Ok(read(kind::PROP_OF, prop_atom(*p)?, 1 + *i, 0))
            }
            // CR 608.2f: the greatest value over battlefield permanents.
            Expr::Most(p, set) => most(*p, set, st),
            // CR 603.2c, 608.2h: the total over the trigger's event group.
            Expr::Sum(p, ObjSet::EventGroup) => Ok(read(kind::SUM_GROUP, prop_atom(*p)?, 0, 0)),
            // CR 603.2, 608.2h: the triggering event's own amount; of a reflexive trigger, what the
            // instruction before it did (CR 603.12).
            // The X of the event's spell or cycling ability is that amount too (`routine::cast_x`).
            Expr::EventAmount
            | Expr::CastSpellX
            | Expr::Performed(crate::routine::reflexive::CARRIED) => {
                Ok(read(kind::EVENT_AMOUNT, 0, 0, 0))
            }
            // CR 607.2d: the number the source chose as it entered.
            Expr::ChosenNumber => {
                let number = u64::from(gx_prog::chosen::kind::NUMBER);
                Ok(read(kind::CHOSEN, 0, 0, number))
            }
            // CR 119.1: the controller's life total.
            Expr::Life(PlayerRef::You) => Ok(read(kind::LIFE, 0, 0, 0)),
            // CR 500.4, 608.2h: the controller's life gained or lost this turn.
            Expr::TurnHistory(PlayerSet::One(PlayerRef::You), h) => tally(*h),
            // CR 702.121a, 508.6: the opponents the controller attacked in this combat, bits of a mask of seats.
            Expr::OpponentsAttackedThisCombat(PlayerRef::You) => {
                use gx_prog::spell::tally as t;
                let id = t::OPPONENTS_ATTACKED | t::BIT_COUNT | t::THIS_COMBAT;
                Ok(read(kind::TALLY, 0, 0, u64::from(id)))
            }
            // CR 601.2h, 105.4: the mana (or colours of it) spent to cast the source.
            Expr::ManaSpent(ObjRef::Source, mask) => {
                Ok(read(kind::MANA_SPENT, 0, 0, u64::from(*mask)))
            }
            Expr::ManaSpentFrom(ObjRef::Source, f) => {
                Ok(read(kind::MANA_SPENT, 0, 0, u64::from(st.mana_source(f)?)))
            }
            Expr::ManaSpentColours(ObjRef::Source) => {
                Ok(read(kind::MANA_SPENT, 0, 0, u64::from(mana_spent::COLOURS)))
            }
            // CR 122.1, 608.2h: counters of a kind (or any kind) on the source.
            Expr::CountersOn(c, ObjRef::Source) => {
                let id = match c {
                    Some(k) => crate::routine::counter::of(*k, st)?,
                    None => gx_prog::filter::atom::ANY_COUNTER,
                };
                Ok(read(kind::COUNTERS_OF, 0, 0, u64::from(id)))
            }
            // CR 122.1: counters of a kind on the controller.
            Expr::PlayerCounters(c, PlayerSet::One(PlayerRef::You)) => {
                let id = crate::routine::counter::seat_of(*c)?;
                Ok(read(kind::COUNTERS_OF, 0, kind::YOU, u64::from(id)))
            }
            _ => Err(NUMBER.into()),
        },
        _ => Err(NUMBER.into()),
    }
}

/// The this-turn tally `h` of the controller as an operand. Only life gained
/// and lost are read: every other tally is gated (written only for a program
/// that reads it) or not the controller's own number.
fn tally(h: History) -> Result<Operand, Refusal> {
    if !matches!(h, History::LifeGained | History::LifeLost) {
        return Err(NUMBER.into());
    }
    let id = crate::routine::m1p::history::id(h)?;
    Ok(Operand {
        ext: 0,
        kind: kind::TALLY,
        prop: 0,
        reg: 0,
        arg: u64::from(id),
    })
}

/// The greatest `p` over a set of battlefield permanents, packed as a count's
/// set; a graveyard or hand set is another operand and refuses.
fn most(p: Prop, set: &ObjSet, st: &Subtypes) -> Result<Operand, Refusal> {
    let (arg, ext) =
        crate::count::packed(&Value::Count(Box::new(set.clone())), st).ok_or(NUMBER)?;
    if arg & (COUNT_HAND | COUNT_YARD | COUNT_PLUS_YARD) != 0 {
        return Err(NUMBER.into());
    }
    Ok(Operand {
        ext,
        kind: kind::MOST,
        prop: prop_atom(p)?,
        reg: 0,
        arg,
    })
}
