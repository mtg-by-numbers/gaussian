//! `gx-front::lower::cmdr`: the cmdr lowering family: mana of a commander's colour identity and the commander as an object state (CR 903.4, 903.4f).
//!
//! [`mana`] lowers "one mana of any colour in your commander's colour
//! identity" (CR 903.4, 903.4f) to an `AddManaChoice` over all five colours
//! limited by identity; the compile makes one ability per colour, each
//! carrying its bit, and the engine lists it only while its controller's
//! identity has the bit. [`state`] lowers the commander's object state
//! ("a commander", CR 903.3) to `Filter::Commander`, the leaf the compile
//! makes one residual atom on the commander marker; a "commander you own"
//! arrives as the conjunction of this leaf and `OwnedBy`, so it needs no
//! lowering of its own (903.3d). Not lowered, refused by name:
//! `ManaProduction::CouldProduce` (CR 106.7).
//! `PlayerNumber::CommanderColorIdentity` is the arith family's, which lowers
//! it as the number of colours an identity life cost pays (`Expr::IdentityColours`,
//! CR 903.4, 903.4f, `super::arith`).
//! Bumps [`VERSION`] (only its own: the cache key hashes every family's,
//! `super::families::key`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Refusal;
use crate::json::Value;
use gx_ir::effect::{Effect, Mana};
use gx_ir::filter::Filter;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "ManaProduction::CommanderIdentity",
    "ObjectState::Commander",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "cmdr/2";

/// The effect a `ManaProduction` `m` that no other arm takes lowers to, or
/// `None` for today's `ManaProduction::` refusal (`super::ability`,
/// `add_mana`).
pub fn mana(m: &Value) -> Option<Result<Effect, Refusal>> {
    (m.str() == Some("CommanderIdentity")).then(|| {
        Ok(Effect::AddManaChoice {
            colours: vec![Mana::W, Mana::U, Mana::B, Mana::R, Mana::G],
            amount: 1,
            identity: true,
        })
    })
}

/// The filter an `ObjectFilter::State` atom `v` lowers to, or `None` for
/// today's `ObjectFilter::State` refusal (`super::filter::filter`): the
/// commander (CR 903.3), and nothing else, so every other state (`Tapped`,
/// `Kicked`, which the flow family owns, CR 702.33f) keeps its refusal.
pub fn state(v: &Value) -> Option<Result<Filter, Refusal>> {
    (v.get("args").and_then(Value::str) == Some("Commander")).then_some(Ok(Filter::Commander))
}
