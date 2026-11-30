//! `gx-front::lower::dmgtrig`: the dmgtrig lowering family: damage as a trigger event (CR 603.2, 120.1, 510.2).
//!
//! "Whenever this deals combat damage to a player" and its relatives lower to
//! [`DamageEvent`]. Lowered: damage from permanents (or from any source with no
//! test on it), combat damage or damage of any kind, to players, to objects or to
//! either, one occurrence for each source and recipient. Refused by name: damage
//! grouped by recipient (`shape:damage grouped by recipient`), other groupings,
//! kinds and source kinds, and a recipient that names a target or another event
//! object (`shape:damage refers to event`).
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md#algorithms); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{filter, player_set};
use super::{Refusal, shape};
use crate::json::Value;
use gx_ir::ability::TriggerEvent;
use gx_ir::dmgtrig::{DamageEvent, Per, Recipients, Subject};
use gx_ir::filter::{Filter, PlayerSet};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "EventSpec::Damage",
    "DamageGrouping::SourceRecipient",
    "DamageGrouping::Recipient",
    "DamageRecipients::Players",
    "DamageRecipients::Objects",
    "DamageRecipients::ObjectsAndPlayers",
    "DamageRecipients::Any",
    "DamageKind::Combat",
    "DamageKind::Any",
    "DamageSubject::Source",
    "DamageSubject::Recipient",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "dmgtrig/2";

/// The event an `EventSpec` `ev` of damage lowers to, or `None` for today's `<kind>Event::<event>` refusal (`super::ability::trigger_event`).
pub fn event(ev: &Value) -> Option<Result<TriggerEvent, Refusal>> {
    let a = ev.get("Damage")?;
    Some(damage(a).map(|d| TriggerEvent::Damage(Box::new(d))))
}

fn damage(a: &Value) -> Result<DamageEvent, Refusal> {
    let combat_only = match field(a, "kind").str() {
        Some("Combat") => true,
        Some("Any") => false,
        _ => return Err(shape("damage kind")),
    };
    let per = match field(a, "grouping").str() {
        Some("SourceRecipient") => Per::SourceRecipient,
        Some("Recipient") => return Err(shape("damage grouped by recipient")),
        _ => return Err(shape("damage grouping")),
    };
    let subject = match field(a, "subject").str() {
        Some("Source") => Subject::Source,
        Some("Recipient") => Subject::Recipient,
        _ => return Err(shape("damage subject")),
    };
    let sources = filter(field(a, "sources"))?;
    match field(a, "source_kind").str() {
        Some("Permanent") => {}
        // A spell or a card also deals damage: only an untested source is right for it.
        Some("Any") if sources == Filter::Any => {}
        _ => return Err(shape("damage source kind")),
    }
    Ok(DamageEvent {
        sources,
        recipients: recipients(field(a, "recipients"))?,
        combat_only,
        subject,
        per,
    })
}

fn recipients(r: &Value) -> Result<Recipients, Refusal> {
    if r.str() == Some("Any") {
        return Ok(Recipients::Either);
    }
    if let Some(p) = r.get("Players") {
        return player_set(p).map(Recipients::Players);
    }
    if let Some(o) = r.get("Objects") {
        return Ok(Recipients::Objects(filter(o)?));
    }
    if let Some(b) = r.get("ObjectsAndPlayers") {
        let o = filter(field(b, "objects"))?;
        let p = player_set(field(b, "players"))?;
        return if o == Filter::Any && p == PlayerSet::All {
            Ok(Recipients::Either)
        } else {
            Err(shape("damage recipients"))
        };
    }
    // A chosen target or the like names an object of the effect, not of the event.
    Err(shape("damage refers to event"))
}

/// The member `k` of `v`, or null.
fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}
