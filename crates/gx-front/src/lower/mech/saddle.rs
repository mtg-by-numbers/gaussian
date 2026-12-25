//! Saddle N (CR 702.171a): an activated ability at sorcery speed that taps any number of
//! other untapped creatures you control with total power N or more
//! ([`CostPart::TapSaddle`]); this permanent becomes saddled until the end of the turn
//! ([`KeywordAct::BecomeSaddled`], CR 702.171b). The creatures tapped are not kept, so what
//! asks which ones saddled it (CR 702.171c) keeps its own refusal.
//!
//! The wrong compile `saddle-any-time` drops the sorcery timing.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, kind, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Ability, Limits};
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect, KeywordAct};
use gx_ir::filter::{ObjRef, ObjSet};

/// The mechanic name this module lowers.
pub const NAME: &str = "Saddle";

/// The `Saddle` arm of [`super::mechanic`]: a constant 0 to 255, no cost or filter;
/// anything else refuses `engine:mechanic Saddle`.
pub(super) fn saddle(x: &Value, refused: &dyn Fn() -> Refusal) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("filter")) {
        return Err(refused());
    }
    let power = x
        .get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| u8::try_from(v).ok())
        .ok_or_else(refused)?;
    Ok(Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::TapSaddle { power }],
        },
        limits: Limits {
            sorcery: !toggle::on("saddle-any-time"),
            ..Limits::default()
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::KeywordAct(Box::new(KeywordAct::BecomeSaddled(
                ObjSet::One(ObjRef::Source),
            )))],
            ..Default::default()
        },
    })
}
