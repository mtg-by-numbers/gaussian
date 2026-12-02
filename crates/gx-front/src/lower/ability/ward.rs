//! `gx-front::lower::ability::ward`: printed ward with a mana cost (CR
//! 702.21a), lowered to [`Keyword::Ward`].
//!
//! The release writes ward as `Keyword::Ward` with a `Cost`, sometimes inside
//! `Keyword::WithReminder`. A cost of exactly one mana part without `{X}`
//! lowers with [`super::mana_cost`]; any other cost (pay life, several parts)
//! refuses `shape:ward cost`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::{Refusal, args, kind, shape};
use super::{keyword_node, mana_cost};
use crate::json::Value;
use gx_ir::keyword::Keyword;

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
        if name.as_str() != "Mana" {
            return Err(shape("ward cost"));
        }
        let m = mana_cost(syms)?;
        if m.x > 0 {
            return Err(shape("ward cost"));
        }
        Ok(Keyword::Ward(m))
    })
}
