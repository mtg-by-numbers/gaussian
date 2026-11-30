//! `gx-compile::cycling`: abilities that work from a zone other than the battlefield (CR 702.29) as the face's ability rows.
//!
//! A scoped ability is compiled as the activated ability it wraps, by
//! compiling a face that holds it alone (so its cost, targets and routine
//! are the ones every activated ability gets, [`crate::layout::compile`]),
//! then its row is pushed into `Row.abilities` with [`AbilityRow::zone`] set:
//! [`HAND`], and [`CYCLING`] beside it for cycling (CR 702.29a). Refused:
//!
//! | Refusal | Stops |
//! |---|---|
//! | `engine:scoped mana` | a mana ability from a hand (CR 605.1a) |
//! | `engine:scoped identity` | a cost colour the card's own cost and abilities do not show (CR 903.4): `layout::identity`, a shared function, has no arm for a scoped ability |
//! | `engine:scoped tokens`, `engine:scoped effects` | a body that makes a token or a continuous effect: those tables are row-aligned by the caller and a scoped row has no slot in them yet |
//!
//! The program reads the rows back as a mask per card ([`hand_mask`]).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Refusal, Subtypes};
use crate::layout::{AbilityRow, MAX_ABILITIES, Row};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::scoped::{ScopeZone, Scoped};

/// `AbilityRow.zone` of an ability a hand works (CR 113.6b); 0 is the battlefield.
pub const HAND: u8 = 1;

/// The bit of `AbilityRow.zone` that marks a cycling ability (CR 702.29a, 702.29e): the
/// discard its cost makes is a cycling, which "when you cycle" triggers hear (702.29c).
pub const CYCLING: u8 = 1 << 7;

/// Compiles a scoped ability `x` into `row`'s ability rows.
pub fn row(x: &Scoped, st: &Subtypes, row: &mut Row) -> Result<(), Refusal> {
    let ScopeZone::Hand = x.zone;
    let Ability::Activated { .. } = &x.ability else {
        return Err("engine:scoped ability".into());
    };
    if row.abilities.len() == MAX_ABILITIES {
        return Err("engine:ability count".into());
    }
    let face = Card {
        abilities: vec![x.ability.clone()],
        ..Card::default()
    };
    let one = crate::layout::compile(&face, st)?;
    if one.tokens.abilities.iter().any(|t| !t.is_empty()) {
        return Err("engine:scoped tokens".into());
    }
    if one.effects.abilities.iter().any(|t| !t.is_empty()) {
        return Err("engine:scoped effects".into());
    }
    // CR 903.4: a coloured symbol in the ability's cost is in the card's
    // identity. `layout::identity` (the deck check's) does not read a scoped
    // ability yet, so a colour the card does not already show is refused
    // rather than compiled with a wrong identity.
    if crate::layout::identity(&face) & !row.identity != 0 {
        return Err("engine:scoped identity".into());
    }
    let [mut a] = <[AbilityRow; 1]>::try_from(one.abilities)
        .map_err(|_| Refusal::from("engine:scoped ability"))?;
    if a.mana {
        return Err("engine:scoped mana".into());
    }
    a.zone = HAND | if x.cycling { CYCLING } else { 0 };
    row.abilities.push(a);
    Ok(())
}

/// The hand abilities of a card's rows: bit `i` is set when ability `i` works from a hand
/// (`Program::hand_abilities`).
pub fn hand_mask(abilities: &[AbilityRow]) -> u8 {
    abilities
        .iter()
        .take(MAX_ABILITIES)
        .enumerate()
        .filter(|(_, a)| a.zone != 0)
        .fold(0, |m, (i, _)| m | 1 << i)
}
