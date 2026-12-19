//! `gx-front::lower::mana::different`: "`n` mana of different colours" (CR
//! 106.1). Design: [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::{Refusal, shape};
use super::FIVE;
use crate::json::Value;
use gx_ir::effect::Effect;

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
