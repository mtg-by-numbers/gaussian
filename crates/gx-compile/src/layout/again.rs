//! `gx-compile::layout::again`: an ability that makes another ability
//! trigger an additional time (CR 603.2d) as the face's
//! `gx_prog::again::Again` row.
//!
//! The sources filter and the cause object filter compile as a trigger row's
//! subject does and are read with the extra-trigger permanent's controller as
//! "you" (`gx-core::trigger::again`); the sources filter may name the
//! permanent ("another creature", the chosen type) and is read with it as the
//! source. A cause filter naming the permanent cannot be tested and refuses.
//! The cause is one of the zone changes the engine tests (an object enters,
//! dies or leaves the battlefield), an attack, a draw, a gain or loss of life,
//! damage, a permanent turned face up, a spell cast (not one that names a
//! target) or copied, or a step beginning. Any other cause refuses by name.
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md) ("Observe").

use gx_ir::ability::TriggerEvent;
use gx_ir::again::TriggersAgain;
use gx_ir::filter::Zone;
use gx_ir::statics::StaticCond;
use gx_prog::again::{Again, Cause};
use gx_prog::filter::atom;
use gx_prog::spell::{On, this};

use super::parts::this_of;
use super::trigger::event_parts;
use crate::dmgtrig::bits;
use crate::filter::{self, Refusal, Site, Subtypes};

/// The most extra-trigger abilities one face lists
/// (`gx-core::trigger::again`).
const MAX_ROWS: usize = 8;

/// Compiles `x` into `rows`.
pub(crate) fn row(x: &TriggersAgain, st: &Subtypes, rows: &mut Vec<Again>) -> Result<(), Refusal> {
    let sources = match &x.sources {
        // CR 603.2: "abilities" are those of objects in every zone, delayed ones too.
        gx_ir::filter::Filter::Any if x.never => gx_prog::filter::Filter::ANY,
        f => compile(f, st)?,
    };
    let causes = (x.causes.iter())
        .map(|ev| cause(ev, st))
        .collect::<Result<Vec<_>, _>>()?;
    // CR 101.2: only entering and dying are read as what stops an ability.
    if x.never && !matches!(causes.as_slice(), [c] if matches!(c.on, On::Enter | On::Die)) {
        return Err("engine:event that causes no trigger".into());
    }
    let (when, seat) = match x.condition.as_ref() {
        // CR 702.195b, 611.3a: the controller's designation, no test of the permanent.
        Some(StaticCond::EnduringStory) => (None, Some(crate::statics::STORY as u8)),
        c => (c.map(|c| condition(c, st)).transpose()?, None),
    };
    let one = |cause| Again {
        sources,
        cause,
        when,
        seat,
        word: None,
        never: x.never,
        granted: x.granted,
    };
    if causes.is_empty() {
        rows.push(one(None));
    }
    // One row for each event: an occurrence is one of them alone, so it counts once (CR 603.2d).
    rows.extend(causes.into_iter().map(|c| one(Some(c))));
    if rows.len() > MAX_ROWS {
        return Err("engine:extra trigger count".into());
    }
    Ok(())
}

/// The gate on an extra trigger (CR 603.2d, 611.3a): a test of the
/// extra-trigger permanent itself, read as a source filter. Any other
/// condition refuses by name.
fn condition(c: &StaticCond, st: &Subtypes) -> Result<gx_prog::filter::Filter, Refusal> {
    let StaticCond::SourceMatches(f) = c else {
        return Err("engine:extra trigger condition".into());
    };
    let g = compile(f, st)?;
    if g.reads_mark() || g.reads_chosen() || g.reads_defending() {
        return Err("engine:extra trigger condition reads".into());
    }
    Ok(g)
}

/// A filter read from the extra-trigger permanent: the sources filter may
/// name it ("another"), the cause's objects may not.
fn compile(f: &gx_ir::filter::Filter, st: &Subtypes) -> Result<gx_prog::filter::Filter, Refusal> {
    let g = filter::compile_with(f, Site::TriggerSubject, st, filter::fills::TRIGGER)?;
    // CR 702.33d: the row's event may be about a permanent.
    if g.reads_paid_option() {
        return Err(filter::KICKED_SITE.into());
    }
    // CR 603.2d: nor what a spell targets.
    if g.reads_targets_of_stack() {
        return Err(filter::TARGETS_SITE.into());
    }
    // CR 109.3, 205.3m: nor what it has in common with another object.
    if g.reads_source_ref() || g.shared_sets().next().is_some() {
        return Err("engine:filter shares with".into());
    }
    // CR 508.1b, 701.15b: the row's test fills no combat fact.
    if g.reads_combat_defender() {
        return Err(filter::DEFENDER_SITE.into());
    }
    Ok(g)
}

/// A cause's filter: the event is read for the triggering ability's source,
/// so a test against "this permanent" has no object to read.
fn compile_cause(
    f: &gx_ir::filter::Filter,
    st: &Subtypes,
) -> Result<gx_prog::filter::Filter, Refusal> {
    let c = compile(f, st)?;
    if c.atoms
        .iter()
        .take(usize::from(c.atoms_n))
        .any(|a| matches!(a.kind, atom::SOURCE | atom::ATTACHED))
    {
        return Err("engine:extra trigger of the permanent itself".into());
    }
    Ok(c)
}

/// The event `ev` names as a cause row: a zone change, an attack, a draw, a
/// life gain or loss, damage, a turn face up, a cast, a copy or a step.
fn cause(ev: &TriggerEvent, st: &Subtypes) -> Result<Cause, Refusal> {
    let plain = matches!(
        ev,
        TriggerEvent::ZoneChange {
            from: None | Some(Zone::Battlefield),
            ..
        } | TriggerEvent::Leaves(_)
            | TriggerEvent::Attacks(_)
            | TriggerEvent::Draws(_)
            | TriggerEvent::GainsLife(_)
            | TriggerEvent::LosesLife(_)
            | TriggerEvent::Damage(_)
            | TriggerEvent::TurnedFaceUp(_)
            | TriggerEvent::Cast { .. }
            | TriggerEvent::Copies { .. }
            | TriggerEvent::Step { .. }
    );
    if !plain {
        return Err("engine:extra trigger cause".into());
    }
    let (on, seat, objects) = event_parts(ev, false, st)?;
    let known = matches!(
        on,
        On::Enter
            | On::Die
            | On::Leave
            | On::Attacks
            | On::Draw
            | On::GainLife
            | On::LoseLife
            | On::Damage
            | On::TurnedFaceUp
            | On::Cast
            | On::CopiesSpell
            | On::Step(_)
    );
    if !known {
        return Err("engine:extra trigger cause".into());
    }
    let (rel, rest) = this_of(objects);
    if rel != this::ANY {
        return Err("engine:extra trigger of the permanent itself".into());
    }
    // A damage row tests its source or recipient against the permanent too.
    if on == On::Damage && seat & (bits::SRC_SELF | bits::SRC_ATTACHED) != 0 {
        return Err("engine:extra trigger of the permanent itself".into());
    }
    Ok(Cause {
        on,
        seat,
        this: rel,
        filter: compile_cause(&rest, st)?,
    })
}
