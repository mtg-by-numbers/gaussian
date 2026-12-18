//! `gx-front::lower::mana::different`: "`n` mana of different colours" (CR
//! 106.1). Design: [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::{Refusal, shape};
use super::FIVE;
use crate::json::Value;
use gx_ir::effect::{Effect, Mana};
use gx_ir::mana::{ManaMore, Use};

/// CR 106.1: "`n` mana of different colours", one of each of `n` colours, no
/// two the same: one `AddMana` per set of `n` of the five colours (WUBRG bits,
/// ascending), as the arms of `Effect::ChooseAmong` (the compile splits it into
/// one ability per set, CR 605.1a). `None` for any other production; a count
/// other than 2 to 5 is refused `shape:mana different colours`.
///
/// Two or three of five is ten sets, more abilities than a face holds
/// (`gx-core` `MAX_ABILITIES`, 8): until it holds them, those lower as `n`
/// free picks of any colour, as the data read the text to g0.22.0, which lets
/// a colour repeat (wrong, CR 106.1).
pub(super) fn colours(m: &Value) -> Option<Result<Effect, Refusal>> {
    let n = m.get("DifferentColors")?;
    let n = match n.int().and_then(|n| u8::try_from(n).ok()) {
        Some(n @ 2..=5) => n,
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
        2..=8 => Effect::ChooseAmong(arms),
        _ => Effect::AddManaMore(Box::new(ManaMore {
            mana: vec![(Mana::Any, 1); usize::from(n)],
            spell: Use::Any,
            ability: Use::Any,
            spell_subtype: None,
            ability_subtype: None,
            ability_any_zone: false,
            prohibition: false,
            of_chosen: None,
            spell_prop: None,
        })),
    }))
}
