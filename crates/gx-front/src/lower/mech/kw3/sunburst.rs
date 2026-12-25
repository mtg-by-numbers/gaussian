//! Sunburst (CR 702.44a): as the permanent enters, a +1/+1 counter for each
//! colour of mana spent to cast it if it enters as a creature, a charge counter
//! for each otherwise. Which of the two is read from the face's printed types:
//! no effect that would change its type counts (702.44a). A permanent that was
//! not cast spent no mana (702.44b, `Expr::ManaSpentColours` is 0). Each
//! instance adds its own counters (702.44d). The keyword as a number of another
//! ability (702.44c) refuses `engine:mechanic Sunburst`.

use crate::json::Value;
use crate::lower::{Refusal, args, kind, null};
use crate::toggle;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::effect::Counter;
use gx_ir::enter::Entry;
use gx_ir::filter::{CardType, ObjRef};
use gx_ir::value::Value as Num;

/// The entry a printed sunburst ability `a` of a face with `types` lowers to, or
/// `None` when `a` is not one.
pub fn abilities(a: &Value, types: &[CardType]) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    if kind(a) != Some("Mechanic") || x.get("mechanic").and_then(Value::str) != Some("Sunburst") {
        return None;
    }
    if !["cost", "filter", "amount"].iter().all(|k| null(x.get(k))) {
        return Some(Err("engine:mechanic Sunburst".to_owned()));
    }
    // Wrong lowerings: always a +1/+1 counter; one for each mana spent, not each colour.
    let kind = if types.contains(&CardType::Creature) || toggle::on("sunburst-always-plus-one") {
        Counter::PlusOne
    } else {
        Counter::Charge
    };
    let n = if toggle::on("sunburst-counts-mana") {
        Expr::ManaSpent(ObjRef::Source, 0x3F)
    } else {
        Expr::ManaSpentColours(ObjRef::Source)
    };
    Some(Ok(vec![Ability::Enter(Box::new(Entry {
        counters: vec![(kind, Num::Expr(Box::new(n)))],
        ..Entry::default()
    }))]))
}
