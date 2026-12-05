//! `gx-compile::layout::granted`: the triggered abilities a static grants
//! (CR 113.10, 613.1f).
//!
//! A static "objects have '<triggered ability>'" compiles its granted
//! ability as an ordinary trigger row, kept in a list beside the card's
//! printed ones ([`compile`]); the static's layer-6
//! [`Op::GrantTrigger`](crate::statics::Op::GrantTrigger) names it. At the
//! end of the card's compile [`finish`] appends the rows after the printed
//! triggers (and their words, modes, token and effect tables with them, so
//! every per-trigger table lines up) and rebases each part onto the trigger
//! list. The program serves a granted row by its routine only
//! (`Row::own_triggers`): its source is the object it was granted to, and
//! its controller that object's controller (CR 113.7, 603.3a).

use super::{Row, TriggerRow, paid, trigger_row};
use crate::effects::Table;
use crate::filter::{Refusal, Subtypes};
use crate::statics::Op;
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::effect::Effect;
use gx_prog::spell::{MAX_TRIGGERS, On};

/// One granted trigger, compiled: its row and its per-trigger tables.
#[derive(Clone, Debug)]
pub struct Granted {
    /// Its row.
    row: TriggerRow,
    /// Its continuous-effect table.
    effects: Table,
    /// The token faces its routine creates.
    tokens: Vec<crate::tokens::Face>,
}

/// Compiles the ability a static grants onto `list` and returns its index
/// in it. Only a triggered ability that does not leave the battlefield
/// compiles: a granted ability of any other kind, and a leaves trigger
/// (CR 603.10a: it looks back, so the grant would need the pre-batch index),
/// refuse by name.
pub(crate) fn compile(a: &Ability, st: &Subtypes, list: &mut Vec<Granted>) -> Result<u8, Refusal> {
    let Ability::Triggered { event, body } = a else {
        return Err("engine:granted ability kind".into());
    };
    let nested = crate::walk::all(&body.effects).into_iter().any(|e| {
        matches!(e, Effect::Continuous(x) if x.changes.iter().any(|c| matches!(c, Change::GrantAbility(_))))
    });
    if nested {
        return Err("engine:granted trigger nested".into());
    }
    crate::replace::no_created(body, st)?;
    paid::none(body)?;
    let row = trigger_row(event, body, st)?;
    if matches!(
        row.on,
        On::Die | On::Leave | On::LeaveToExile | On::LeaveToHand | On::ToGraveyard
    ) {
        return Err("engine:granted leaves trigger".into());
    }
    list.push(Granted {
        row,
        effects: crate::effects::table(body, st)?,
        tokens: crate::tokens::body(body, st)?,
    });
    u8::try_from(list.len() - 1).map_err(|_| "engine:granted triggers".into())
}

/// Appends the granted triggers after the printed ones and rebases every
/// [`Op::GrantTrigger`] onto the trigger list. Rows at an index of
/// `row.own_triggers` or more are granted. A card with none changes nothing.
pub(super) fn finish(row: &mut Row, granted: Vec<Granted>) -> Result<(), Refusal> {
    let own = row.triggers.len();
    row.own_triggers = own as u8;
    if !row.chapters.is_empty() {
        row.chapters.resize(row.triggers.len() + granted.len(), 0);
    }
    if granted.is_empty() {
        return Ok(());
    }
    if own + granted.len() > usize::from(MAX_TRIGGERS)
        || row.effects.triggers.len() > own
        || row.tokens.triggers.len() > own
    {
        return Err("engine:granted triggers".into());
    }
    row.effects.triggers.resize(own, Table::new());
    row.tokens.triggers.resize(own, Vec::new());
    for g in granted {
        row.triggers.push(g.row);
        row.effects.triggers.push(g.effects);
        row.tokens.triggers.push(g.tokens);
    }
    let rebase = |op: &mut Op| {
        if let Op::GrantTrigger(k) = op {
            *k += own as u8;
        }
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
