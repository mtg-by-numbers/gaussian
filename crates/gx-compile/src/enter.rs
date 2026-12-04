//! `gx-compile::enter`: how a permanent enters the battlefield (CR 614.1c,
//! 614.1d, 614.12) as the face's entry rows (`gx_prog::enter::Entry`).
//!
//! Every `Ability::Enter` of a face folds into one [`Rows`]: tapped, and up
//! to two counter kinds, each a fixed amount or the X its spell was cast
//! with (CR 107.3m). Two entries of one kind and amount form add up; a
//! third counter kind refuses `engine:enter counters`. An entry that chooses
//! a creature type or a colour (CR 614.1c, 205.3m, 105.1) sets one of the two
//! choice flags; a face that chooses two different things refuses
//! `engine:enter choices`.
//!
//! An entry that is tapped when a condition holds ("enters tapped unless you
//! control ...", CR 614.1c) folds its condition into one
//! [`gx_prog::spell::Cond`] exactly as a trigger's intervening "if" does
//! (`routine::trigger_cond`): a count of battlefield objects passing a
//! filter compared with a number, `Not` inverting the comparison. "Unless
//! you control A or B" is two such tests (both must hold for it to enter
//! tapped). A condition that does not fold refuses `engine:enter condition
//! <kind>`.

use crate::filter::{Refusal, Subtypes, type_bit};
use crate::routine::{counter, trigger_cond};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::enter::{Choose, Entry, Grant as IrGrant};
use gx_ir::filter::{Filter, ObjSet, Relation, Zone};
use gx_ir::flow::Cond as C;
use gx_ir::value::Value;
use gx_prog::enter::Grant;
use gx_prog::spell::Cond;

/// Maximum entering-counter grants compiled on one face.
const MAX_GRANTS: usize = 2;

/// A face's entry rows: tapped, (counter id, amount, amount is X) pairs,
/// and entering-counter grants for other permanents its controller puts onto
/// the battlefield (CR 614.1c, 614.12).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rows {
    /// It enters tapped (CR 614.1d).
    pub tapped: bool,
    /// It enters tapped when both hold (CR 614.1c, 614.12).
    pub tapped_if: Option<[Cond; 2]>,
    /// Up to two counter pairs (CR 122.6); id 0 is an empty pair.
    pub counters: [(u8, u8, bool); 2],
    /// Entering-counter grants for other permanents its controller puts onto
    /// the battlefield (CR 614.1c, 614.12; at most two per face).
    pub grants: Vec<Grant>,
    /// Its controller chooses a creature type or a colour as it enters
    /// (CR 614.1c, 614.12): [`gx_prog::enter::flags::CHOOSE_TYPE`] or
    /// `CHOOSE_COLOUR`; at most one choice per face.
    pub choose: Option<Choose>,
}

impl Rows {
    /// The program record ([`gx_prog::enter::Entry`]).
    pub fn entry(&self) -> gx_prog::enter::Entry {
        use gx_prog::enter::flags;
        let [(i0, n0, x0), (i1, n1, x1)] = self.counters;
        let mut f = 0;
        let conds = match self.tapped_if {
            Some(c) if !self.tapped => {
                f |= flags::TAPPED_IF;
                c
            }
            _ => [Cond::NONE; 2],
        };
        for (on, bit) in [
            (self.tapped, flags::TAPPED),
            (x0, flags::X0),
            (x1, flags::X1),
        ] {
            if on {
                f |= bit;
            }
        }
        match self.choose {
            Some(Choose::CreatureType) => f |= flags::CHOOSE_TYPE,
            Some(Choose::Colour) => f |= flags::CHOOSE_COLOUR,
            None => {}
        }
        gx_prog::enter::Entry {
            flags: f,
            counters: [(i0, n0), (i1, n1)],
            conds,
        }
    }
}

/// Compiles the entry `e` into `rows`.
pub fn row(e: &Entry, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    rows.tapped |= e.tapped;
    if let Some(c) = e.choose {
        if rows.choose.is_some_and(|x| x != c) {
            return Err("engine:enter choices".into());
        }
        rows.choose = Some(c);
    }
    if let Some(c) = &e.tapped_if {
        let k = tests(c, st)?;
        if rows.tapped_if.is_some_and(|x| x != k) {
            return Err("engine:enter condition twice".into());
        }
        rows.tapped_if = Some(k);
    }
    for (k, n) in &e.counters {
        let id = match k {
            Counter::PlusOne => counter::PLUS_ONE,
            Counter::MinusOne => counter::MINUS_ONE,
        };
        let (n, x) = match n {
            Value::Fixed(n) => (
                u8::try_from(*n)
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or("engine:enter counter amount")?,
                false,
            ),
            Value::X => (0, true),
            _ => return Err("engine:enter counter amount".into()),
        };
        add(rows, id, n, x)?;
    }
    for g in &e.grants {
        if rows.grants.len() >= MAX_GRANTS {
            return Err("engine:entry grants".into());
        }
        rows.grants.push(compile_grant(g, st)?);
    }
    Ok(())
}

fn counter_id(k: Counter) -> u8 {
    match k {
        Counter::PlusOne => counter::PLUS_ONE,
        Counter::MinusOne => counter::MINUS_ONE,
    }
}

/// Collects atoms of an entry-grant filter (`AllOf` of at most one `Type`,
/// at most one `Subtype`, and `Controller(You)`, plus optional `Permanent`
/// when `allow_permanent`).
fn collect_grant_atoms(
    items: &[Filter],
    allow_permanent: bool,
    st: &Subtypes,
    types_any: &mut u16,
    subtype: &mut u16,
    you: &mut bool,
) -> Result<(), Refusal> {
    for atom in items {
        match atom {
            Filter::AllOf(inner) => {
                collect_grant_atoms(inner, allow_permanent, st, types_any, subtype, you)?;
            }
            Filter::Permanent if allow_permanent => {}
            Filter::Type(t) => {
                if *types_any != 0 {
                    return Err("engine:entry grant".into());
                }
                *types_any = 1u16 << type_bit(*t);
            }
            Filter::Subtype(s) => {
                if *subtype != 0 {
                    return Err("engine:entry grant".into());
                }
                *subtype = st.id(s)?;
            }
            Filter::Controller(Relation::You) => *you = true,
            // The grant's program record names a subtype id, not the
            // granter's choice: refused until it can carry one.
            Filter::ChosenType | Filter::ChosenColour => {
                return Err("engine:entry grant chosen".into());
            }
            _ => return Err("engine:entry grant".into()),
        }
    }
    Ok(())
}

/// Extracts `(types_any, subtype)` from a grant's `AllOf` filter.
fn grant_filter(f: &Filter, allow_permanent: bool, st: &Subtypes) -> Result<(u16, u16), Refusal> {
    let Filter::AllOf(items) = f else {
        return Err("engine:entry grant".into());
    };
    let (mut types_any, mut subtype, mut you) = (0u16, 0u16, false);
    collect_grant_atoms(
        items,
        allow_permanent,
        st,
        &mut types_any,
        &mut subtype,
        &mut you,
    )?;
    if !you {
        return Err("engine:entry grant".into());
    }
    Ok((types_any, subtype))
}

/// Compiles one IR [`IrGrant`] into a program [`Grant`] (CR 614.1c, 614.12).
fn compile_grant(g: &IrGrant, st: &Subtypes) -> Result<Grant, Refusal> {
    let (types_any, subtype) = grant_filter(&g.who, false, st)?;
    let counter = counter_id(g.counter);
    let (n, per_types, per_subtype) = match &g.amount {
        Value::Fixed(n) => (
            u8::try_from(*n)
                .ok()
                .filter(|&n| n > 0)
                .ok_or("engine:entry grant")?,
            0,
            0,
        ),
        Value::Count(set) => {
            let ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter,
            } = &**set
            else {
                return Err("engine:entry grant".into());
            };
            let (pt, ps) = grant_filter(filter, true, st)?;
            if pt == 0 && ps == 0 {
                return Err("engine:entry grant".into());
            }
            (1, pt, ps)
        }
        _ => return Err("engine:entry grant".into()),
    };
    Ok(Grant {
        types_any,
        subtype,
        counter,
        n,
        per_types,
        per_subtype,
    })
}

/// Adds `n` (or X) counters of `id` to the first pair of that id and form,
/// else to the first empty pair.
fn add(rows: &mut Rows, id: u8, n: u8, x: bool) -> Result<(), Refusal> {
    if let Some(p) = rows.counters.iter_mut().find(|p| !x && !p.2 && p.0 == id) {
        p.1 = p.1.checked_add(n).ok_or("engine:enter counter amount")?;
        return Ok(());
    }
    let free = rows
        .counters
        .iter_mut()
        .find(|p| p.0 == 0)
        .ok_or("engine:enter counters")?;
    *free = (id, n, x);
    Ok(())
}

/// The refusal for a condition `kind` an entry cannot test.
fn refuse<T>(kind: &str) -> Result<T, Refusal> {
    Err(format!("engine:enter condition {kind}"))
}

/// `c` as the tests an entry takes together (every one holds): the intervening
/// "if" fold for each ([`trigger_cond`]). "Unless you control A or B" is
/// `Not` of an `Any`, which holds exactly when no part does: one test per
/// part, each `Not` of the part. A filter's clauses are tried in order and
/// the first whose signature fits picks the atoms (`gx_prog::filter::test`),
/// so one filter cannot or together two subtype atoms of one signature ("an Island or
/// a Plains"): hence a test per part, two at most.
fn tests(c: &C, st: &Subtypes) -> Result<[Cond; 2], Refusal> {
    let one = |c: &C| {
        let b = Body {
            targets: Vec::new(),
            effects: vec![Effect::Intervening(c.clone())],
        };
        trigger_cond(&b, st).map_err(|r| match r.strip_prefix("engine:intervening if ") {
            Some(kind) => format!("engine:enter condition {kind}"),
            None => r,
        })
    };
    if let C::Not(x) = c
        && let C::Any(v) = &**x
        && v.len() > 1
    {
        let [a, b] = v.as_slice() else {
            return refuse("Any");
        };
        let not = |x: &C| one(&C::Not(Box::new(x.clone())));
        return Ok([not(a)?, not(b)?]);
    }
    Ok([one(c)?, Cond::NONE])
}
