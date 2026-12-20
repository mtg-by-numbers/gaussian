//! `gx-front::lower::mana::different`: "`n` mana of different colours" (CR
//! 106.1). Design: [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::{Refusal, shape};
use super::FIVE;
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::mana::ManaMore;

/// CR 106.1: "`n` mana of different colours", one of each of `n` colours, no
/// two the same. Two or three is `Effect::AddManaDifferent` (ten sets of the
/// five colours, more than a face's abilities, so one pick among the sets as it
/// resolves, `gx-compile` `routine::mana::different`); four or five is one
/// `AddMana` per set as the arms of `Effect::ChooseAmong` (one ability per set,
/// CR 605.1a). `None` for any other production; a count other than 2 to 5 is
/// refused `shape:mana different colours`.
pub(super) fn colours(m: &Value) -> Option<Result<Effect, Refusal>> {
    let n = m.get("DifferentColors")?;
    let n = match n.int().and_then(|n| u8::try_from(n).ok()) {
        Some(n @ 2..=3) => return Some(Ok(Effect::AddManaDifferent(n))),
        Some(n @ 4..=5) => n,
        _ => return Some(Err(shape("mana different colours"))),
    };
    let mut arms = (0u32..32)
        .filter(|bits| bits.count_ones() == u32::from(n))
        .map(|bits| {
            let list = (0..5)
                .filter(|i| bits & (1 << i) != 0)
                .map(|i| (FIVE[i], 1))
                .collect();
            vec![Effect::AddMana(list)]
        })
        .collect::<Vec<_>>();
    Some(Ok(match arms.len() {
        1 => arms.pop()?.pop()?,
        _ => Effect::ChooseAmong(arms),
    }))
}

/// The count of "`n` mana of different colours" `m` under a spending
/// restriction (CR 106.1, 106.6): `Some(Ok(n))` for 2 or 3, the units of
/// `Effect::AddManaDifferentMore`; any other count is refused
/// `shape:mana different colours`. `None` for any other production.
pub(super) fn count(m: &Value) -> Option<Result<u8, Refusal>> {
    let n = m.get("DifferentColors")?;
    Some(match n.int().and_then(|n| u8::try_from(n).ok()) {
        Some(n @ 2..=3) => Ok(n),
        _ => Err(shape("mana different colours")),
    })
}

/// The restricted production `x` of the `AddMana` arguments `a`: units of
/// different colours keep their one pick (`Effect::AddManaDifferentMore`, CR
/// 106.1, 106.6); any other production is `Effect::AddManaMore`.
pub(super) fn wrap(a: &Value, x: ManaMore) -> Effect {
    if count(super::field(a, "mana")).is_some() {
        Effect::AddManaDifferentMore(Box::new(x))
    } else {
        Effect::AddManaMore(Box::new(x))
    }
}
