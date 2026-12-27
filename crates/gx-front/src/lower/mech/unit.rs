//! `gx-front::lower::mech::unit`: the parameterless `Ability::Mechanic` arms
//! (a bare keyword or a casting variant).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::super::{Refusal, null};
use crate::json::Value;
use gx_ir::ability::{Ability, Repl, TriggerEvent};
use gx_ir::casting::Casting;
use gx_ir::effect::{Body, Effect, KeywordAct};
use gx_ir::filter::{Filter, ObjRef, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};

/// A parameterless `Ability::Mechanic` that lowers to a bare [`Keyword`]
/// when cost, filter and amount are all null.
pub(super) fn unit_keyword(
    x: &Value,
    k: Keyword,
    refused: &dyn Fn() -> Refusal,
) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("filter")) || !null(x.get("amount")) {
        return Err(refused());
    }
    Ok(Ability::Keyword(k))
}

/// A parameterless `Ability::Mechanic` that lowers to a [`Casting`] variant
/// when cost, filter and amount are all null.
pub(super) fn unit_casting(
    x: &Value,
    c: Casting,
    refused: &dyn Fn() -> Refusal,
) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("filter")) || !null(x.get("amount")) {
        return Err(refused());
    }
    Ok(Ability::Casting(Box::new(c)))
}

/// A parameterless `Ability::Mechanic` that lowers to a [`Repl`] variant when
/// cost, filter and amount are all null.
pub(super) fn unit_repl(
    x: &Value,
    r: Repl,
    refused: &dyn Fn() -> Refusal,
) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("filter")) || !null(x.get("amount")) {
        return Err(refused());
    }
    Ok(Ability::Replacement(r))
}

/// `Ascend` (CR 702.131b) or `Storied` (CR 702.195a) on a permanent: a static ability that
/// changes nothing itself; while its controller controls what `on` asks for the engine
/// (`gx-core::control::ascend`) gives them the city's blessing or an enduring story.
pub(super) fn watch(
    x: &Value,
    on: StaticCond,
    refused: &dyn Fn() -> Refusal,
) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("filter")) || !null(x.get("amount")) {
        return Err(refused());
    }
    Ok(Ability::Static(StaticAbility {
        scope: Scope::This,
        changes: Vec::new(),
        cond: Some(on),
    }))
}

/// `Exploit` (CR 702.110a): an enters trigger with an optional sacrifice of a
/// creature. Whether one was sacrificed is what an exploit trigger hears
/// (`TriggerEvent::Exploits`, CR 702.110b).
pub(super) fn exploit(x: &Value, refused: &dyn Fn() -> Refusal) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("filter")) || !null(x.get("amount")) {
        return Err(refused());
    }
    Ok(Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            effects: vec![Effect::KeywordAct(Box::new(KeywordAct::Exploit))],
            ..Default::default()
        },
    })
}
