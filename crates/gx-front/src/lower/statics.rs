//! `gx-front::lower::statics`: oracle-grammar static abilities lowered to
//! `gx-ir::statics` (CR 604).
//!
//! Lowered: an `Ordinary` static (CR 604.1, 604.2) over objects, whose
//! subject is its source ("this object"), the object its source is attached
//! to ("enchanted" or "equipped", CR 301.5f, 303.4m) or an object set
//! ([`set`], CR 611.3a), and whose changes are power and toughness by fixed
//! numbers (layer 7c, CR 613.4c), grants of the keywords `gx-ir` has
//! (layer 6, CR 613.1f) and control by the static's controller (layer 2,
//! CR 613.1b). A `CharacteristicDefining` static whose subject is its own
//! source and whose only change is a base size lowers in `lower::cda`:
//! a counted size becomes a `CdaChange::SetBasePtCount` there (CR 604.3a,
//! 613.4a) and every other shape of that kind keeps its own refusal.
//! Everything else refuses by its kind name:
//! another static kind (`StaticKind::*`), players or rules as the subject
//! (`EffectSubjects::*`), another change (`Change::*`), a pump amount that is
//! not a constant (`Expr::*`), any other object reference
//! (`ObjectRef::*`, `ObjectSet::*`), and any unread key on the static
//! object whose value is not null, empty, `false`, or `0`
//! (`shape:static with an unread key: <key>`). Whether the engine can run what lowers
//! is decided by `gx-compile::statics`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md), [06-layers.md](../../../../docs/hld/06-layers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::set;
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::change::{Amount, Change};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope, StaticAbility};

/// The parser kinds this module has a case for (joined to `LOWERED`).
/// `ObjectRef::AttachedTo` is lowered globally in `lower::filter` (and
/// listed in `LOWERED`); `ObjectRef::AttachedToCurrentOrLastKnown` stays
/// refused by name everywhere.
pub const KINDS: [&str; 6] = [
    "Ability::Static",
    "StaticKind::Ordinary",
    "EffectSubjects::Objects",
    "Change::Pump",
    "Change::GrantKeyword",
    "Change::SetController",
];

fn tag(v: &Value) -> &str {
    v.obj()
        .and_then(|o| o.first())
        .map_or_else(|| v.str().unwrap_or("?"), |(k, _)| k.as_str())
}

/// The variant name of a tagged value (a `Change`, a `StaticKind`): its `kind`
/// field, a bare string for a unit variant and the one key of an object for a
/// variant that carries fields.
pub(super) fn variant(x: &Value) -> &str {
    tag(x.get("kind").unwrap_or(&Value::Null))
}

/// The subject: `EffectSubjects::Objects` of one reference or a set.
pub(super) fn scope(affected: &Value) -> Result<Scope, Refusal> {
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

/// A keyword a static or effect may grant. Devoid (CR 702.114a) is a
/// characteristic-defining ability (CR 604.3, 613.3) and the engine builds no
/// granted ones, so a grant of it refuses. Exalted (CR 702.83a) and flanking
/// (CR 702.25a) trigger only from printed face abilities, not granted Layer 6
/// keyword bits, so grants of them refuse too.
pub(super) fn grantable(k: Keyword) -> Result<Keyword, Refusal> {
    match k {
        Keyword::Devoid => Err("engine:granted devoid".into()),
        Keyword::Exalted => Err("engine:granted exalted".into()),
        Keyword::Flanking => Err("engine:granted flanking".into()),
        _ => Ok(k),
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
            let n = kind(super::ability::keyword_node(a)).unwrap_or("?");
            let k = Keyword::of(n).ok_or_else(|| format!("Keyword::{n}"))?;
            grantable(k).map(Change::GrantKeyword)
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

/// Whether an unread static field carries no information (`null`, `[]`, `{}`,
/// `false`, or `0`).
pub(super) fn is_inert(v: &Value) -> bool {
    match v {
        Value::Null | Value::Bool(false) | Value::Int(0) | Value::Uint(0) => true,
        Value::Arr(a) => a.is_empty(),
        Value::Obj(o) => o.is_empty(),
        _ => false,
    }
}

/// Refuses any key on `x` outside `read` (the keys the caller lowers) unless
/// its value is empty or inert (TC1-I363: no silent drops).
pub(super) fn check_keys(x: &Value, read: &[&str]) -> Result<(), Refusal> {
    let Some(entries) = x.obj() else {
        return Ok(());
    };
    for (k, v) in entries {
        if !read.contains(&k.as_str()) && !is_inert(v) {
            return Err(shape(&format!("static with an unread key: {k}")));
        }
    }
    Ok(())
}

/// The arguments of one `Ability::Static`.
pub fn ability(x: &Value) -> Result<Ability, Refusal> {
    // A characteristic-defining ability whose size is a count (CR 604.3a).
    if let Some(a) = super::cda::size_count(x) {
        return a;
    }
    if kind(x) != Some("Ordinary") {
        return Err(format!("StaticKind::{}", variant(x)));
    }
    check_keys(x, &["kind", "affected", "changes"])?;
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
    Ok(Ability::Static(StaticAbility {
        scope,
        changes,
        cond: None,
    }))
}
