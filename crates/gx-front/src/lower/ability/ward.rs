//! `gx-front::lower::ability::ward`: printed ward (CR 702.21a), lowered to
//! [`Keyword::Ward`] for a mana cost or [`Keyword::WardLife`] for a life cost.
//!
//! The release writes ward as `Keyword::Ward` with a `Cost`, sometimes inside
//! `Keyword::WithReminder`. A cost of exactly one mana part without `{X}`
//! lowers with [`super::mana_cost`]; a cost of exactly one `Life` part with a
//! constant N lowers to the life form (CR 119.4). Any other cost (several
//! parts, a non-constant amount) refuses `shape:ward cost`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::{Refusal, args, kind, shape};
use super::{keyword_node, mana_cost};
use crate::json::Value;
use gx_ir::keyword::Keyword;

/// An `Expr` that is a constant number, when it is one.
fn constant(v: &Value) -> Option<i64> {
    (kind(v) == Some("Constant"))
        .then(|| args(v).int())
        .flatten()
}

/// The ward keyword of a `Keyword` ability's argument `x`, or `None` when
/// it is not ward.
pub(crate) fn ward(x: &Value) -> Option<Result<Keyword, Refusal>> {
    let k = keyword_node(x);
    (kind(k) == Some("Ward")).then(|| {
        let parts = args(k).get("parts").and_then(Value::arr).unwrap_or(&[]);
        let [part] = parts else {
            return Err(shape("ward cost"));
        };
        let Some([(name, syms)]) = part.obj() else {
            return Err(shape("ward cost"));
        };
        match name.as_str() {
            // CR 702.21a, 119.4: ward - pay N life (1..=15; 0 collides with the
            // "no life ward" sentinel and > 15 exceeds the compact ward code).
            "Life" => constant(syms)
                .and_then(|n| u8::try_from(n).ok())
                .filter(|n| (1..=15).contains(n))
                .map(Keyword::WardLife)
                .ok_or_else(|| shape("ward cost")),
            "Mana" => {
                let m = mana_cost(syms)?;
                if m.x > 0 {
                    return Err(shape("ward cost"));
                }
                Ok(Keyword::Ward(m))
            }
            _ => Err(shape("ward cost")),
        }
    })
}
