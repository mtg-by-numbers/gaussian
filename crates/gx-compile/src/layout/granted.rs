//! `gx-compile::layout::granted`: the triggered and activated abilities a
//! static or an effect grants (CR 113.10, 113.10a, 613.1f).
//!
//! A static "objects have '<ability>'" compiles its granted ability as an
//! ordinary trigger or ability row, kept in a list beside the card's printed
//! ones ([`compile`]); the static's layer-6
//! [`Op::GrantTrigger`](crate::statics::Op::GrantTrigger) or
//! [`Op::GrantActivated`](crate::statics::Op::GrantActivated) names it. At
//! the end of the card's compile [`finish`] appends the rows after the
//! printed ones (and their words, modes, token and effect tables with them,
//! so every per-row table lines up) and rebases each part onto its list. The
//! program serves a granted row by its routine only (`Row::own_triggers`,
//! `Row::granted_abilities`): its source is the object it was granted to,
//! and its controller that object's controller (CR 113.7, 602.2, 603.3a).

use super::{AbilityRow, Row, TriggerRow, ability_row, paid, trigger_row};
use crate::effects::Table;
use crate::filter::{Refusal, Subtypes};
use crate::statics::Op;
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::effect::Effect;
use gx_prog::spell::MAX_TRIGGERS;

/// A granted ability's row.
#[derive(Clone, Debug)]
enum Kind {
    /// A triggered ability (CR 603.1).
    Trigger(Box<TriggerRow>),
    /// An activated ability (CR 602.1), never a mana ability.
    Activated(AbilityRow),
}

/// One granted ability, compiled: its row and its per-row tables.
#[derive(Clone, Debug)]
pub struct Granted {
    /// Its row.
    row: Kind,
    /// Its continuous-effect table.
    effects: Table,
    /// The token faces its routine creates.
    tokens: Vec<crate::tokens::Face>,
}

/// Compiles the ability a static or an effect grants onto `list` and returns
/// the layer-6 op that names it: its index among the list's rows of its kind.
/// A triggered ability and a non-mana activated ability compile; a mana
/// ability (CR 605.1a, not built) and any other kind refuse by name. A
/// leaves-the-battlefield trigger compiles too: it looks back (CR 603.10a)
/// through the pre-batch index, which the engine proves for a granted row in
/// `gx-core/tests/granted_leaves_trigger.rs`.
pub(crate) fn grant(a: &Ability, st: &Subtypes, list: &mut Vec<Granted>) -> Result<Op, Refusal> {
    let body = match a {
        Ability::Triggered { body, .. } | Ability::Activated { body, .. } => body,
        _ => return Err("engine:granted ability kind".into()),
    };
    let nested = crate::walk::all(&body.effects).into_iter().any(|e| {
        matches!(e, Effect::Continuous(x) if x.changes.iter().any(|c| matches!(c, Change::GrantAbility(_))))
    });
    if nested {
        return Err("engine:granted trigger nested".into());
    }
    crate::replace::no_created(body, st)?;
    let row = match a {
        Ability::Activated { cost, limits, body } => {
            let r = ability_row(cost, limits, body, st, 0)?;
            if r.mana {
                return Err("engine:granted mana ability".into());
            }
            Kind::Activated(r)
        }
        Ability::Triggered { event, body } => {
            paid::none(body)?;
            Kind::Trigger(Box::new(trigger_row(event, body, st)?))
        }
        _ => return Err("engine:granted ability kind".into()),
    };
    let same =
        |g: &&Granted| matches!(g.row, Kind::Activated(_)) == matches!(row, Kind::Activated(_));
    let k =
        u8::try_from(list.iter().filter(same).count()).map_err(|_| "engine:granted triggers")?;
    let op = match row {
        Kind::Activated(_) => Op::GrantActivated(k),
        Kind::Trigger(_) => Op::GrantTrigger(k),
    };
    list.push(Granted {
        row,
        effects: crate::effects::table(body, st)?,
        tokens: crate::tokens::body(body, st)?,
    });
    Ok(op)
}

/// [`grant`] of a triggered ability: its index among the list's triggers.
pub(crate) fn compile(a: &Ability, st: &Subtypes, list: &mut Vec<Granted>) -> Result<u8, Refusal> {
    match a {
        Ability::Triggered { .. } => match grant(a, st, list)? {
            Op::GrantTrigger(k) => Ok(k),
            _ => Err("engine:granted ability kind".into()),
        },
        _ => Err("engine:granted ability kind".into()),
    }
}

/// Appends the granted triggers after the printed ones, and the granted
/// activated abilities after the face's own, and rebases every
/// [`Op::GrantTrigger`] and [`Op::GrantActivated`] onto its list. Rows at an
/// index of `row.own_triggers` or more are granted, and so are the last
/// `row.granted_abilities` abilities. A card with none changes nothing.
pub(super) fn finish(row: &mut Row, granted: Vec<Granted>) -> Result<(), Refusal> {
    let own = row.triggers.len();
    let own_ab = row.abilities.len();
    row.own_triggers = own as u8;
    let (acts, trigs): (Vec<_>, Vec<_>) = granted
        .into_iter()
        .partition(|g| matches!(g.row, Kind::Activated(_)));
    if !row.chapters.is_empty() {
        row.chapters.resize(own + trigs.len(), 0);
    }
    if trigs.is_empty() && acts.is_empty() {
        return Ok(());
    }
    if own + trigs.len() > usize::from(MAX_TRIGGERS)
        || row.effects.triggers.len() > own
        || row.tokens.triggers.len() > own
    {
        return Err("engine:granted triggers".into());
    }
    // CR 602.1: the card's ability window holds its own and granted rows.
    if own_ab + acts.len() > super::MAX_ABILITIES
        || row.effects.abilities.len() > own_ab
        || row.tokens.abilities.len() > own_ab
    {
        return Err("engine:granted abilities".into());
    }
    if !trigs.is_empty() {
        row.effects.triggers.resize(own, Table::new());
        row.tokens.triggers.resize(own, Vec::new());
    }
    if !acts.is_empty() {
        row.effects.abilities.resize(own_ab, Table::new());
        row.tokens.abilities.resize(own_ab, Vec::new());
        row.granted_abilities = acts.len() as u8;
    }
    for g in trigs.into_iter().chain(acts) {
        match g.row {
            Kind::Trigger(t) => {
                row.triggers.push(*t);
                row.effects.triggers.push(g.effects);
                row.tokens.triggers.push(g.tokens);
            }
            Kind::Activated(a) => {
                row.abilities.push(a);
                row.effects.abilities.push(g.effects);
                row.tokens.abilities.push(g.tokens);
            }
        }
    }
    let rebase = |op: &mut Op| match op {
        Op::GrantTrigger(k) => *k += own as u8,
        Op::GrantActivated(k) => *k += own_ab as u8,
        _ => {}
    };
    row.statics
        .iter_mut()
        .flat_map(|s| s.parts.iter_mut())
        .for_each(|p| rebase(&mut p.op));
    let x = &mut row.effects;
    let tables = x.triggers.iter_mut().chain(&mut x.abilities);
    for p in tables
        .chain(core::iter::once(&mut x.spell))
        .flatten()
        .flatten()
    {
        rebase(&mut p.op);
    }
    Ok(())
}
