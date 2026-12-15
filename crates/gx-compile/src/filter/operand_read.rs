//! `gx-compile::filter::operand_read`: a compare against a value read from the
//! game once per scan (CR 601.2c, 602.2b, 603.3d, 608.2b, 509.1b): a count
//! ([`kind::COUNT`]), a property of the source ([`kind::PROP_OF`]), the
//! greatest `prop` over a battlefield set ([`kind::MOST`]) and the
//! controller's life total ([`kind::LIFE`]). A sum with a constant folds the
//! constant into the atom. Any other shape keeps refusing
//! `engine:filter number`. A trigger's target ([`Site::TriggerTarget`]) also
//! reads the total of a property over the trigger's event group
//! ([`kind::SUM_GROUP`], CR 603.2c, 608.2h): the group is held by the stack
//! object, so a pending trigger (checked for a legal target before it is put,
//! CR 603.3d) leaves that target to the stage that chooses it.

use gx_ir::arith::Expr;
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, Prop};
use gx_ir::value::Value;
use gx_prog::filter::{Operand, needs, operand::kind};

use super::{Refusal, Site, Subtypes, operand::NUMBER, prop_atom};
use crate::count::{COUNT_HAND, COUNT_PLUS_YARD, COUNT_YARD};

/// The [`needs`] bits a target site fills for these operands.
pub(super) const AT_TARGET: u16 = needs::OPERANDS;
/// The [`needs`] bits a blocking restriction fills for these operands.
pub(super) const AT_COMBAT: u16 = needs::OPERANDS;
/// The [`needs`] bits a trigger's subject test fills for these operands:
/// only a characteristic of the source ([`kind::PROP_OF`]), read as the event
/// is seen (CR 603.2, 603.4).
pub(super) const AT_TRIGGER: u16 = needs::OPERANDS;

/// The operand for `v` and the constant folded into the atom.
pub(super) fn compile(v: &Value, site: Site, st: &Subtypes) -> Result<(Operand, i16), Refusal> {
    // A routine op reads its values into registers first (`operand_reg`).
    if site == Site::Routine {
        return Err(NUMBER.into());
    }
    let (k, x) = split(v)?;
    let o = operand(x, st)?;
    // CR 603.2: the trigger path reads only the source's own characteristic.
    if site == Site::TriggerSubject && o.kind != kind::PROP_OF {
        return Err(NUMBER.into());
    }
    if o.kind == kind::SUM_GROUP && site != Site::TriggerTarget {
        return Err(NUMBER.into());
    }
    Ok((o, k))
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
            // Two counts of one quality in the battlefield and graveyards.
            Expr::Add(Value::Count(_), Value::Count(_)) => crate::count::packed(x, st)
                .map(|(a, e)| with_ext(read(kind::COUNT, 0, 0, a), e))
                .ok_or_else(|| NUMBER.into()),
            // CR 113.7a, 608.2h: a characteristic of the source, as it is
            // now or as it last existed.
            Expr::Of(p, ObjRef::Source) => Ok(read(kind::PROP_OF, prop_atom(*p)?, 0, 0)),
            // CR 608.2f: the greatest value over battlefield permanents.
            Expr::Most(p, set) => most(*p, set, st),
            // CR 603.2c, 608.2h: the total over the trigger's event group.
            Expr::Sum(p, ObjSet::EventGroup) => Ok(read(kind::SUM_GROUP, prop_atom(*p)?, 0, 0)),
            // CR 119.1: the controller's life total.
            Expr::Life(PlayerRef::You) => Ok(read(kind::LIFE, 0, 0, 0)),
            _ => Err(NUMBER.into()),
        },
        _ => Err(NUMBER.into()),
    }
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
