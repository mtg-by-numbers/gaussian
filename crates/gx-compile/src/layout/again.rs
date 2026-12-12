//! `gx-compile::layout::again`: an ability that makes another ability
//! trigger an additional time (CR 603.2d) as the face's
//! `gx_prog::again::Again` row.
//!
//! The sources filter and the cause object filter compile as a trigger row's
//! subject does and are read with the extra-trigger permanent's controller as
//! "you" (`gx-core::trigger::again`). A filter naming the permanent itself
//! (or what it is attached to) cannot be tested there and refuses; the cause
//! is one of the zone changes the engine tests: an object enters, dies or
//! leaves the battlefield. Any other cause refuses by name.
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md) ("Observe").

use gx_ir::ability::TriggerEvent;
use gx_ir::again::TriggersAgain;
use gx_ir::filter::Zone;
use gx_prog::again::{Again, Cause};
use gx_prog::filter::atom;
use gx_prog::spell::{On, this};

use super::parts::this_of;
use super::trigger::event_parts;
use crate::filter::{self, Refusal, Site, Subtypes};

/// The most extra-trigger abilities one face lists
/// (`gx-core::trigger::again`).
const MAX_ROWS: usize = 8;

/// Compiles `x` into `rows`.
pub(super) fn row(x: &TriggersAgain, st: &Subtypes, rows: &mut Vec<Again>) -> Result<(), Refusal> {
    if rows.len() >= MAX_ROWS {
        return Err("engine:extra trigger count".into());
    }
    let sources = compile(&x.sources, st)?;
    let cause = x.cause.as_ref().map(|ev| cause(ev, st)).transpose()?;
    rows.push(Again { sources, cause });
    Ok(())
}

/// A filter read from the extra-trigger permanent: no "this permanent".
fn compile(f: &gx_ir::filter::Filter, st: &Subtypes) -> Result<gx_prog::filter::Filter, Refusal> {
    let c = filter::compile_with(f, Site::TriggerSubject, st, filter::fills::TRIGGER)?;
    if c.atoms
        .iter()
        .take(usize::from(c.atoms_n))
        .any(|a| matches!(a.kind, atom::SOURCE | atom::ATTACHED))
    {
        return Err("engine:extra trigger of the permanent itself".into());
    }
    Ok(c)
}

/// The zone change `ev` names as a cause row.
fn cause(ev: &TriggerEvent, st: &Subtypes) -> Result<Cause, Refusal> {
    let plain = matches!(
        ev,
        TriggerEvent::ZoneChange {
            from: None | Some(Zone::Battlefield),
            ..
        } | TriggerEvent::Leaves(_)
    );
    if !plain {
        return Err("engine:extra trigger cause".into());
    }
    let (on, seat, objects) = event_parts(ev)?;
    if !matches!(on, On::Enter | On::Die | On::Leave) {
        return Err("engine:extra trigger cause".into());
    }
    let (rel, rest) = this_of(objects);
    if rel != this::ANY {
        return Err("engine:extra trigger of the permanent itself".into());
    }
    Ok(Cause {
        on,
        seat,
        this: rel,
        filter: compile(&rest, st)?,
    })
}
