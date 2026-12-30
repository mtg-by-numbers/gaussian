//! `gx-front::lower::ability::ward`: printed ward (CR 702.21a).
//!
//! The release writes ward as `Keyword::Ward` with a `Cost`, sometimes inside
//! `Keyword::WithReminder`. The one cost reader ([`super::cost`]) reads it, and
//! the parts it gives choose the keyword: one mana part is [`Keyword::Ward`], one
//! payment of 1 to 15 life is [`Keyword::WardLife`] (CR 119.4), any other cost is
//! [`Keyword::WardCost`], whose parts `gx-compile::mech` accepts or refuses. No
//! part at all, an `{X}` (no player announces one), 0 life and two payments of life
//! refuse `shape:ward cost`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::{Refusal, args, kind, shape};
use super::keyword_node;
use crate::json::Value;
use gx_ir::cost::CostPart;
use gx_ir::keyword::Keyword;
use gx_ir::value::Value as Number;

/// The cost `c` of a printed ward, in which the permanent that has the ward is the ability's source
/// ("ward - pay life equal to this creature's power", CR 113.7, 702.21a).
fn of_the_holder(c: &Value) -> Result<gx_ir::cost::Cost, Refusal> {
    let node = |k: &str| Value::Obj(vec![("kind".to_owned(), Value::Str(k.to_owned()))]);
    let own = crate::lower::players::who::renamed(c, &node("AbilityHolder"), &node("Source"));
    if own == *c {
        return super::cost(c);
    }
    let since = crate::fields::mark();
    let cost = super::cost(&own)?;
    crate::fields::read_rewritten(since, c, &own);
    Ok(cost)
}

/// The ward keyword of a `Keyword` ability's argument `x`, or `None` when
/// it is not ward.
pub(crate) fn ward(x: &Value) -> Option<Result<Keyword, Refusal>> {
    let k = keyword_node(x);
    (kind(k) == Some("Ward")).then(|| {
        let cost = of_the_holder(args(k))?;
        let x = |p: &CostPart| matches!(p, CostPart::Mana(m) if m.x > 0);
        let zero = |p: &CostPart| matches!(p, CostPart::PayLife(Number::Fixed(0)));
        let life = |p: &&CostPart| matches!(p, CostPart::PayLife(_));
        if cost.parts.is_empty()
            || cost.parts.iter().any(|p| x(p) || zero(p))
            || cost.parts.iter().filter(life).count() > 1
        {
            return Err(shape("ward cost"));
        }
        Ok(match cost.parts.as_slice() {
            [CostPart::Mana(m)] => Keyword::Ward(*m),
            // CR 702.21a, 119.4: what the life ward's code holds.
            [CostPart::PayLife(Number::Fixed(n @ 1..=15))] => Keyword::WardLife(*n as u8),
            _ => Keyword::WardCost(Box::new(cost)),
        })
    })
}
