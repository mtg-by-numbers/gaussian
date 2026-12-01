//! `gx-front::lower::statics`: oracle-grammar static abilities lowered to
//! `gx-ir::statics` (CR 604).
//!
//! Lowered: an `Ordinary` static (CR 604.1, 604.2) over objects, whose
//! subject is its source ("this object"), the object its source is attached
//! to ("enchanted" or "equipped", CR 301.5f, 303.4m) or an object set
//! ([`set`], CR 611.3a), and whose changes are power and toughness by fixed
//! numbers (layer 7c, CR 613.4c), grants of the keywords `gx-ir` has
//! (layer 6, CR 613.1f) and control by the static's controller (layer 2,
//! CR 613.1b). Everything else refuses by its kind name: another
//! static kind (`StaticKind::*`), players or rules as the subject
//! (`EffectSubjects::*`), another change (`Change::*`), a pump amount that is
//! not a constant (`Expr::*`) and any other object reference
//! (`ObjectRef::*`, `ObjectSet::*`). Whether the engine can run what lowers
//! is decided by `gx-compile::statics`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md), [06-layers.md](../../../../docs/hld/06-layers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::set;
use super::{Refusal, args, kind, shape};
use crate::census::Schema;
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::change::{Amount, Change};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope, StaticAbility};
use std::collections::BTreeSet;

/// The parser kinds this module has a case for (joined to `LOWERED`).
/// `ObjectRef::AttachedTo` is intentionally omitted here and scoped in
/// `lower::judge` via [`has_non_scope_attached`], so non-static uses of
/// `ObjectRef::AttachedTo` are never dropped from the refusing census.
pub const KINDS: [&str; 5] = [
    "Ability::Static",
    "StaticKind::Ordinary",
    "EffectSubjects::Objects",
    "Change::Pump",
    "Change::GrantKeyword",
];

/// Whether `affected` is the lowered static scope `Objects(One(AttachedTo(Source)))`.
fn is_attached_source(affected: &Value) -> bool {
    matches!(affected.obj(), Some([(k, objs)]) if k == "Objects"
        && kind(objs) == Some("One")
        && kind(args(objs)) == Some("AttachedTo")
        && kind(args(args(objs))) == Some("Source"))
}

/// Whether any ability in `abilities` uses `ObjectRef::AttachedTo` outside the
/// lowered `Ordinary` static scope `Objects(One(AttachedTo(Source)))`.
pub(crate) fn has_non_scope_attached(schema: &Schema, abilities: Option<&Value>) -> bool {
    let mut ab_kinds = BTreeSet::new();
    for mut a in abilities.and_then(Value::arr).unwrap_or(&[]) {
        ab_kinds.clear();
        while kind(a) == Some("WithPresentation") {
            a = args(a).get("ability").unwrap_or(&Value::Null);
        }
        let x = args(a);
        if kind(a) == Some("Static")
            && kind(x) == Some("Ordinary")
            && is_attached_source(x.get("affected").unwrap_or(&Value::Null))
        {
            for c in x.get("changes").and_then(Value::arr).unwrap_or(&[]) {
                schema.change(c, &mut ab_kinds);
            }
        } else {
            schema.ability(a, &mut ab_kinds);
        }
        if ab_kinds.contains("ObjectRef::AttachedTo") {
            return true;
        }
    }
    false
}

fn tag(v: &Value) -> &str {
    v.obj()
        .and_then(|o| o.first())
        .map_or_else(|| v.str().unwrap_or("?"), |(k, _)| k.as_str())
}

/// The subject: `EffectSubjects::Objects` of one reference or a set.
fn scope(affected: &Value) -> Result<Scope, Refusal> {
    let Some([(k, objs)]) = affected.obj() else {
        return Err(format!("EffectSubjects::{}", tag(affected)));
    };
    if k != "Objects" {
        return Err(format!("EffectSubjects::{k}"));
    }
    if kind(objs) != Some("One") {
        return match kind(objs) {
            Some("Zone") => Ok(Scope::Objects(set(objs)?)),
            other => Err(format!("ObjectSet::{}", other.unwrap_or("?"))),
        };
    }
    let r = args(objs);
    match kind(r) {
        Some("Source") => Ok(Scope::This),
        Some("AttachedTo") if kind(args(r)) == Some("Source") => Ok(Scope::Attached),
        Some("AttachedTo") => Err(shape("attached to another object")),
        other => Err(format!("ObjectRef::{}", other.unwrap_or("?"))),
    }
}

/// A pump amount: a constant (CR 613.4c); a count or product refuses by
/// its expression kind.
fn amount(v: &Value) -> Result<Amount, Refusal> {
    match kind(v) {
        Some("Constant") => args(v)
            .int()
            .and_then(|n| i16::try_from(n).ok())
            .map(Amount::Fixed)
            .ok_or_else(|| shape("pump amount")),
        other => Err(format!("Expr::{}", other.unwrap_or("?"))),
    }
}

/// One `Change`.
fn change(c: &Value) -> Result<Change, Refusal> {
    let a = args(c);
    match kind(c) {
        Some("Pump") => Ok(Change::Pump {
            power: amount(a.get("power").unwrap_or(&Value::Null))?,
            toughness: amount(a.get("toughness").unwrap_or(&Value::Null))?,
        }),
        Some("GrantKeyword") => {
            let n = kind(a).unwrap_or("?");
            Keyword::of(n)
                .map(Change::GrantKeyword)
                .ok_or_else(|| format!("Keyword::{n}"))
        }
        // Layer 2 (CR 613.1b): the static's controller controls the object.
        Some("SetController") => match kind(a) {
            Some("AbilityController") => Ok(Change::Control),
            other => Err(format!("PlayerRef::{}", other.unwrap_or("?"))),
        },
        other => super::cda::change(c)
            .or_else(|| super::rule::change(c))
            .unwrap_or_else(|| Err(format!("Change::{}", other.unwrap_or("?")))),
    }
}

/// The arguments of one `Ability::Static`.
pub fn ability(x: &Value) -> Result<Ability, Refusal> {
    if kind(x) != Some("Ordinary") {
        return Err(format!("StaticKind::{}", kind(x).unwrap_or("?")));
    }
    let scope = scope(x.get("affected").unwrap_or(&Value::Null))?;
    let changes = x
        .get("changes")
        .and_then(Value::arr)
        .unwrap_or(&[])
        .iter()
        .map(change)
        .collect::<Result<Vec<_>, _>>()?;
    if changes.is_empty() {
        return Err(shape("static with no change"));
    }
    Ok(Ability::Static(StaticAbility { scope, changes }))
}
