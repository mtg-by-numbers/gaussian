//! `gx-front::lower::lanes::m1p_kw`: the M1P-12a lane's lowering: changeling
//! and devoid (CR 702.73a, 702.114a, 604.3, 205.3m).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | a `Static` of the source alone, `CharacteristicDefining` with the keyword `Changeling` and exactly the one change `AllCreatureTypes` | `Keyword::Changeling` | 702.73a, 604.3, 205.3m |
//! | a `Static` of the source alone, `CharacteristicDefining` with the keyword `Devoid` and exactly the one change `Colors` `Set` of no colour | `Keyword::Devoid` | 702.114a, 604.3, 105.2c |
//!
//! Refused by shape (never dropped): a changeling static of any other change
//! list or mode (`shape:changeling`) and a devoid static of any other change list
//! (`shape:devoid`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::super::{cda, statics};
use super::super::ability::keyword_node;
use super::super::{args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::keyword::Keyword;
use gx_ir::statics::Scope;

/// This lane's hooks: a changeling and a devoid static.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    ..Hooks::NONE
};

pub(super) fn ability(a: &Value) -> Answer<Ability> {
    match kind(a)? {
        "Static" => changeling(args(a)).or_else(|| devoid(args(a))),
        _ => None,
    }
}

/// CR 702.73a, 604.3: the characteristic-defining static that names the
/// changeling keyword is the keyword; its one change must be "every creature
/// type" (205.3m), so no other effect is dropped with it.
fn changeling(x: &Value) -> Answer<Ability> {
    let cda = x.get("kind")?.get("CharacteristicDefining")?;
    let word = keyword_node(cda.get("keyword")?);
    if kind(word) != Some("Changeling") {
        return None;
    }
    let ok = statics::scope(x.get("affected")?) == Ok(Scope::This)
        && matches!(x.get("changes").and_then(Value::arr), Some([c])
            if kind(c) == Some("AllCreatureTypes"));
    Some(if ok {
        statics::check_keys(x, &["kind", "affected", "changes"])
            .and_then(|()| cda::identity(x))
            .map(|()| Ability::Keyword(Keyword::Changeling))
    } else {
        Err(shape("changeling"))
    })
}

/// CR 702.114a, 604.3, 105.2c: the characteristic-defining static that names
/// the devoid keyword is the keyword; its one change must be "no colour", so no
/// other effect is dropped with it.
fn devoid(x: &Value) -> Answer<Ability> {
    let cda = x.get("kind")?.get("CharacteristicDefining")?;
    let word = keyword_node(cda.get("keyword")?);
    if kind(word) != Some("Devoid") {
        return None;
    }
    let ok = statics::scope(x.get("affected")?) == Ok(Scope::This)
        && matches!(x.get("changes").and_then(Value::arr), Some([c])
            if kind(c) == Some("Colors")
                && args(c).get("mode").and_then(Value::str) == Some("Set")
                && args(c).get("colors").and_then(Value::arr).is_some_and(<[Value]>::is_empty));
    Some(if ok {
        statics::check_keys(x, &["kind", "affected", "changes"])
            .and_then(|()| cda::identity(x))
            .map(|()| Ability::Keyword(Keyword::Devoid))
    } else {
        Err(shape("devoid"))
    })
}
