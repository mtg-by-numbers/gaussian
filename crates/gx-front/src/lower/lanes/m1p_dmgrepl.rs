//! `gx-front::lower::lanes::m1p_dmgrepl`: the M1P-8a lane's lowering of the
//! static damage replacements and preventions (CR 614.1a, 615.1a, 616.1).
//! A `Replacement` ability, active on the battlefield, over a `Damage` event
//! (grouping `SourceRecipient`, subject `Recipient`) whose body is one
//! `ModifyEvent`:
//!
//! - `SetAmount` of `Multiply(Constant n, EventAmount)` over recipients
//!   `ObjectsAndPlayers`, lowered to [`Repl::DamageMultiply`]: a source you
//!   control dealing double damage to an opponent or their permanents, or a
//!   creature you control dealing double damage. Kind `Any`; `source_kind`
//!   `Any`, or `Permanent` when the sources name `Creature` (a creature that
//!   is not a permanent deals no damage as a source here).
//! - `PreventDamage` of combat or noncombat damage to `Objects` (kind
//!   `Combat` or `Noncombat`), lowered to [`Repl::PreventDamage`]; and of
//!   all damage to the source itself (kind `Any`), from any source or by
//!   creatures only ("prevent all damage that would be dealt to this by
//!   creatures", a source clause read on the damage source, CR 609.7c).
//! - `PreventDamage` under `Either` of "combat damage to the source" and
//!   "combat damage from the source" ("to and by this"): one shared-lowering
//!   ability holds one rule, so the pair is one [`Repl::PreventDamage`] whose
//!   `sources` and `objects` are both `SameObject(Source)`, which the compile
//!   (`gx-compile::routine::m1p_dmgrepl`) reads as the two rows. Damage dealt
//!   by an object to itself needs no separate reading: both rows prevent it.
//! - `PreventDamage` `UpTo` a constant `n`, any damage to you or (rules
//!   chunk r13) to the object the source is attached to, from any source, a
//!   source of one colour, a source an opponent controls, a creature or an
//!   artifact, lowered to [`Repl::PreventDamageAmount`] (CR 615.10).
//!
//! `lower::replace::damage_any` lowers every single event; the pair "to and by" is read here.
//!
//! Every other shape (another kind, a body with more than one instruction,
//! a field the lowering does not read) answers `None` and keeps today's
//! refusal by name.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::dmgtrig::by_hit;
use crate::lower::replace::{damage_any, damage_change, prevents_all};
use crate::lower::{args, filter, kind};
use gx_ir::ability::{Ability, DamageClass, Repl};
use gx_ir::filter::{Filter, ObjRef, PlayerSet};

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether object `v` has exactly the members `keys`.
fn keys(v: &Value, keys: &[&str]) -> bool {
    v.obj().is_some_and(|m| {
        m.len() == keys.len() && keys.iter().all(|k| m.iter().any(|(n, _)| n == k))
    })
}

/// The ability under any presentation wrapper (CR 207.2c).
fn presented(mut a: &Value) -> &Value {
    while kind(a) == Some("WithPresentation") {
        a = field(args(a), "ability");
    }
    a
}

/// One `Replacement` ability of the shapes above, else `None`.
fn ability(a: &Value) -> Answer<Ability> {
    let a = presented(a);
    if kind(a) != Some("Replacement") {
        return None;
    }
    let x = args(a);
    if !keys(x, &["active", "body", "event"]) || field(x, "active").str() != Some("Battlefield") {
        return None;
    }
    let change = only_change(x)?;
    let event = field(x, "event");
    let r = if let Some(d) = event.get("Damage") {
        single(d, change)?
    } else {
        to_and_by(event.get("Either")?, change)?
    };
    Some(Ok(Ability::Replacement(r)))
}

/// The `EventChange` of a body that is exactly one `Effect` `ModifyEvent`.
fn only_change(x: &Value) -> Option<&Value> {
    let [one] = field(field(x, "body"), "instructions").arr()? else {
        return None;
    };
    if kind(one) != Some("Effect") {
        return None;
    }
    let op = field(args(one), "operation");
    (kind(op) == Some("ModifyEvent")).then(|| field(args(op), "change"))
}

/// The members every damage event of these shapes has.
const DAMAGE: &[&str] = &[
    "grouping",
    "kind",
    "recipients",
    "source_kind",
    "sources",
    "subject",
];

/// Whether damage event `d` has the fixed members of every shape here; `whole`, whether
/// the change is of all the damage, as of [`by_hit`].
fn plain(d: &Value, whole: bool) -> bool {
    keys(d, DAMAGE)
        && by_hit(d, whole)
        && field(d, "subject").str() == Some("Recipient")
}

/// One damage event with its change ([`damage_any`]), for any filter the compile can name
/// (CR 614.1a, 615.1).
fn single(d: &Value, change: &Value) -> Option<Repl> {
    if !plain(d, prevents_all(change)) {
        return None;
    }
    damage_any(d, damage_change(change)?)
}

/// "Prevent all (combat) damage that would be dealt to and by this" or "by
/// enchanted creature": the object as recipient, then the same object as the
/// source dealing to any recipient (CR 615.1a, 510.2). The object is the
/// source itself or the one it is attached to (CR 303.4); `Either` is two
/// registrations that share the one body, so the two rows of the compile.
fn to_and_by(either: &Value, change: &Value) -> Option<Repl> {
    let [to, by] = either.arr()? else { return None };
    if !prevents_all(change) {
        return None;
    }
    let (to, by) = (to.get("Damage")?, by.get("Damage")?);
    if !plain(to, true) || !plain(by, true) || field(to, "kind") != field(by, "kind") {
        return None;
    }
    let kind = match field(to, "kind").str()? {
        "Any" => DamageClass::Any,
        "Combat" => DamageClass::Combat,
        _ => return None,
    };
    let me = filter::filter(field(to, "recipients").get("Objects")?).ok()?;
    if me != Filter::SameObject(ObjRef::Source) && me != Filter::SameObject(ObjRef::AttachedToSource)
    {
        return None;
    }
    let ok = |d: &Value, src: &str, rec: bool| -> Option<()> {
        let s = filter::filter(field(d, "sources")).ok()?;
        let r = field(d, "recipients");
        let r = if rec {
            filter::filter(r.get("Objects")?).ok()?
        } else if r.str() == Some("Any") {
            Filter::Any
        } else {
            return None;
        };
        let want_s = if src == "Any" {
            Filter::Any
        } else {
            me.clone()
        };
        let want_r = if rec { me.clone() } else { Filter::Any };
        (field(d, "source_kind").str() == Some(src) && s == want_s && r == want_r).then_some(())
    };
    ok(to, "Any", true)?;
    ok(by, "Permanent", false)?;
    Some(Repl::PreventDamage {
        sources: me.clone(),
        objects: me,
        players: Some(PlayerSet::All),
        kind,
    })
}
