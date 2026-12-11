//! `gx-compile::routine::m1p_created`: the M1P-7 lane's compile path (CR 614.1a,
//! 614.6, 615.1a). A replacement a resolving spell creates over objects, for
//! the turn, is a body shield row (07 "Body shield rows", D-M1S-3): the spell's
//! routine stages one `SHIELD obj, #SHIELD_ALL` per object (the row's recipient
//! is that object, so its affected filter is `filter::SELF`), and the face
//! serves the row's definition ([`def`]) through `Program::repl_routine`.
//!
//! - [`Effect::PreventToObject`] is a `DamageDealt` prevention of the recipient
//!   (combat only when `combat_only`);
//! - [`Effect::DieExileThisTurn`] is a battlefield-to-graveyard `ZoneMove` of
//!   the recipient redirected to exile (CR 614.6: the modified event's
//!   destination changes).
//!
//! The row ends at cleanup (CR 514.2, `shield_dur::END_OF_TURN`, the default of
//! a `SHIELD` row) and is keyed to the object's incarnation (CR 400.7).

use crate::filter::Refusal;
use crate::replace::{self, ReplDef, class, filter, flags, kind, qual, routine};
use crate::routine::{Compiled, Text, each_obj};
use gx_ir::effect::Effect;

/// `remaining` of a shield that applies without bound (07-shield.toml).
const SHIELD_ALL: u16 = crate::routine::shield::SHIELD_ALL;

/// `SHIELD obj, #SHIELD_ALL` for each object of the effect's set: the row the
/// definition [`def`] serves. The redirect needs a nonzero `remaining` or the
/// index skips the row.
pub(crate) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let set = match e {
        Effect::DieExileThisTurn(set) => set,
        Effect::PreventToObject(x) => &x.set,
        _ => return Err("compile:not a created replacement line".into()),
    };
    let alone = t.batched;
    each_obj(set, alone, false, t, c, |o| {
        format!("SHIELD {o}, #{SHIELD_ALL}, #0")
    })
}

/// The definition of the replacement effect `e` creates, appended to `out` (a
/// spell's one definition: `Program::repl_routine` serves one per card, so a
/// body that already created another refuses). `Ok(false)` for any other
/// effect.
pub(crate) fn def(e: &Effect, out: &mut Vec<ReplDef>) -> Result<bool, Refusal> {
    let one = match e {
        Effect::PreventToObject(x) => ReplDef {
            kind: kind::DAMAGE_DEALT,
            zq: 0,
            qualifier: if x.combat_only {
                qual::COMBAT
            } else {
                qual::ANY
            },
            class: class::OTHER,
            flags: flags::PREVENTION,
            routine: routine::code(routine::SHIELD, 0),
            affected: filter::SELF,
            source: filter::ANY,
        },
        Effect::DieExileThisTurn(_) => ReplDef {
            kind: kind::ZONE_MOVE,
            zq: replace::DIE,
            qualifier: qual::ANY,
            class: class::OTHER,
            flags: 0,
            routine: routine::code(routine::REDIRECT, routine::ZONE_EXILE),
            affected: filter::SELF,
            source: filter::ANY,
        },
        _ => return Ok(false),
    };
    if !out.is_empty() {
        return Err("engine:created replacements in one spell".into());
    }
    out.push(one);
    Ok(true)
}
