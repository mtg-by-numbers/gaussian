//! `gx-front::lower::lanes::m1p_implied`: implied either-zone colour-setting
//! spells ("target spell or permanent becomes [colour]", CR 105.3, 115.1,
//! 601.2c, 613.1e, 707.10c).
//!
//! Lowers a `ModeMechanism::Implied` spell whose two options target one spell
//! on the stack (`ChangeSpell` with `SpellSubject::One`) and one permanent on
//! the battlefield (`CreateContinuousEffect`, `Duration::Indefinite`), both
//! applying the same colour-set change, to one `TargetKind::Either(Stack,
//! Battlefield)` filtered by `AnyOf(spell, permanent)` and one indefinite
//! `Effect::Continuous`. Other implied shapes refuse `shape:implied modes`.
//! `ModeMechanism::Implied`, `Operation::ChangeSpell` and `SpellSubject::One`
//! are exempted only inside an ability this lane lowers (`exempt`).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::ability::announcement;
use super::super::{Refusal, args, cda, effects, empty, filter, kind, null, shape};
use super::Hooks;
use crate::json::Value;
use gx_ir::cda::{CdaChange, Mode};
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{Filter, Zone};

/// Kinds lowered globally: none; accepted per-ability through [`exempt`].
pub const KINDS: &[&str] = &[];

/// Census exemption hook (`lower::modal` calls [`lower`] before `Announced`).
pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn is(v: &Value, k: &str, want: &str) -> bool {
    v.get(k).and_then(Value::str) == Some(want)
}

fn keys(v: &Value, want: &[&str]) -> bool {
    v.obj()
        .is_some_and(|m| m.len() == want.len() && want.iter().all(|k| m.iter().any(|(n, _)| n == k)))
}

fn presented(mut a: &Value) -> &Value {
    while kind(a) == Some("WithPresentation") {
        a = field(args(a), "ability");
    }
    a
}

fn exempt(a: &Value, k: &str) -> bool {
    if !matches!(
        k,
        "ModeMechanism::Implied" | "Operation::ChangeSpell" | "SpellSubject::One"
    ) {
        return false;
    }
    let a = presented(a);
    let x = args(a);
    let Some(modes) = (kind(a) == Some("Spell"))
        .then(|| x.get("announcement").and_then(|n| n.get("modes")))
        .flatten()
    else {
        return false;
    };
    let one = |k| {
        modes
            .get("count")
            .and_then(|c| c.get(k))
            .filter(|v| kind(v) == Some("Constant"))
            .and_then(|v| args(v).int())
            == Some(1)
    };
    one("minimum") && one("maximum") && matches!(lower(x, modes, 1, 1, true), Some(Ok(_)))
}

/// Lowers a `ModeMechanism::Implied` colour-setting spell; returns `None` for
/// non-implied modes and `Some(Err(shape("implied modes")))` for other implied shapes.
pub fn lower(
    x: &Value,
    modes: &Value,
    min: u8,
    max: u8,
    allow_pick: bool,
) -> Option<Result<Body, Refusal>> {
    if modes.get("mechanism").and_then(Value::str) != Some("Implied") {
        return None;
    }
    Some(lower_implied(x, modes, min, max, allow_pick).ok_or_else(|| shape("implied modes")))
}

fn lower_implied(x: &Value, modes: &Value, min: u8, max: u8, allow_pick: bool) -> Option<Body> {
    if !allow_pick || min != 1 || max != 1 {
        return None;
    }
    let rules = modes.get("rules")?;
    if !is(rules, "acceptance", "Required")
        || !is(rules, "availability", "Any")
        || !is(rules, "repetition", "OnceEach")
        || !is(rules, "targets", "MayShare")
        || !null(rules.get("surcharge"))
        || !null(modes.get("budget"))
        || !empty(x.get("body").and_then(|b| b.get("instructions")))
        || !empty(x.get("announcement").and_then(|a| a.get("targets")))
    {
        return None;
    }
    let [o0, o1] = modes.get("options").and_then(Value::arr)? else {
        return None;
    };
    let ((z0, f0, c0), (z1, f1, c1)) = (option(o0)?, option(o1)?);
    if z0 == z1 || c0 != c1 {
        return None;
    }
    let (spell_f, perm_f) = match (z0, z1) {
        (Zone::Stack, Zone::Battlefield) => (f0, f1),
        (Zone::Battlefield, Zone::Stack) => (f1, f0),
        _ => return None,
    };
    Some(Body {
        targets: vec![Target {
            kind: TargetKind::Either(Zone::Stack, Zone::Battlefield),
            filter: Filter::AnyOf(vec![spell_f, perm_f]),
            players: Players::All,
        }],
        effects: vec![Effect::Continuous(Continuous {
            on: Recipient::Target(0),
            changes: vec![c0],
            duration: Duration::Indefinite,
        })],
        ..Default::default()
    })
}

fn option(o: &Value) -> Option<(Zone, Filter, Change)> {
    if !null(o.get("requires")) || o.get("weight").and_then(Value::int) != Some(1) {
        return None;
    }
    let targets = announcement(o.get("announcement")).ok()?;
    let [t] = targets.as_slice() else {
        return None;
    };
    let TargetKind::Object(zone) = t.kind else {
        return None;
    };
    if t.players != Players::All {
        return None;
    }
    let [inst] = o.get("body").and_then(|b| b.get("instructions")).and_then(Value::arr)? else {
        return None;
    };
    if kind(inst) != Some("Effect") {
        return None;
    }
    let op = field(args(inst), "operation");
    let (flt, ch) = match (zone, kind(op)) {
        (Zone::Stack, Some("ChangeSpell")) => (t.filter.clone(), change_spell(args(op))?),
        (Zone::Battlefield, Some("CreateContinuousEffect")) => {
            let perm = match &t.filter {
                Filter::Any => Filter::Permanent,
                f => Filter::AllOf(vec![Filter::Permanent, f.clone()]),
            };
            (perm, continuous_colour_set(args(op))?)
        }
        _ => return None,
    };
    Some((zone, flt, ch))
}

fn change_spell(a: &Value) -> Option<Change> {
    if !keys(a, &["changes", "subject"]) {
        return None;
    }
    let one = field(a, "subject").get("One")?;
    if kind(one) != Some("Target") || filter::target_index(args(one)).ok() != Some(0) {
        return None;
    }
    let [c] = field(a, "changes").arr()? else {
        return None;
    };
    let ch = cda::change(c)?.ok()?;
    is_colour_set(&ch).then_some(ch)
}

fn continuous_colour_set(a: &Value) -> Option<Change> {
    let Effect::Continuous(c) = effects::effect(a).ok()? else {
        return None;
    };
    if c.duration != Duration::Indefinite || c.on != Recipient::Target(0) {
        return None;
    }
    let [ch] = c.changes.as_slice() else {
        return None;
    };
    is_colour_set(ch).then(|| ch.clone())
}

fn is_colour_set(ch: &Change) -> bool {
    matches!(
        ch,
        Change::Cda(c) if !c.cda && matches!(c.change, CdaChange::Colors { mode: Mode::Set, .. })
    )
}
