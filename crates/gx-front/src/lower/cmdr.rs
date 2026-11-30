//! `gx-front::lower::cmdr`: the cmdr lowering family: mana of a commander's colour identity and the commander as an object state (CR 903.4, 903.4f).
//!
//! [`mana`] lowers "one mana of any colour in your commander's colour
//! identity" (CR 903.4, 903.4f) to an `AddManaChoice` over all five colours
//! limited by identity; the compile makes one ability per colour, each
//! carrying its bit, and the engine lists it only while its controller's
//! identity has the bit. [`state`] stays a stub (`None`: today's refusal).
//! Not lowered, refused by name: `ManaProduction::CouldProduce` (CR 106.7),
//! and `PlayerNumber::CommanderColorIdentity`, which the corpus has only as
//! a life cost, never as a mana amount, so no hook of this family sees it.
//! Bumps [`VERSION`] (only its own: the cache key hashes every family's,
//! `super::families::key`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Refusal;
use crate::json::Value;
use gx_ir::effect::{Effect, Mana};
use gx_ir::filter::Filter;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &["ManaProduction::CommanderIdentity"];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "cmdr/1";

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
/// today's `ObjectFilter::State` refusal (`super::filter::filter`).
pub fn state(v: &Value) -> Option<Result<Filter, Refusal>> {
    let _ = v;
    None
}
