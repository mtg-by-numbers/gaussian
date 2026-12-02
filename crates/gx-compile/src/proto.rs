//! `gx-compile::proto`: compiling a card's `Ability::Prototype` into a
//! [`Proto`] inset row (CR 719.1, 719.2, 719.5).
//!
//! A Prototype card's normal characteristics remain on [`crate::layout::Row`],
//! while [`Proto`] holds the inset's alternative mana cost, mana value,
//! colours, power and toughness for the program builder to serve as face 1.
//!
//! Design: [11-copy-faces.md](../../../docs/hld/11-copy-faces.md), [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_prog::spell::{self, Pips};

use crate::filter::Refusal;
use crate::layout::pips;

/// Compiled prototype inset characteristics (CR 719.2, 719.5).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Proto {
    /// Alternative mana cost in pips (WUBRG C, snow, generic).
    pub cost: Pips,
    /// Alternative mana value (CR 202.3, 719.2).
    pub mana_value: u8,
    /// Colours from the prototype mana cost: W U B R G bits 0 to 4, multicoloured bit 6.
    pub colours: u8,
    /// Alternative printed power (CR 719.2).
    pub power: i16,
    /// Alternative printed toughness (CR 719.2).
    pub toughness: i16,
    /// Optional hybrid and Phyrexian pip side-list (CR 107.4e, 107.4f).
    pub flex: Vec<spell::FlexPip>,
}

/// Extracts and compiles the single `Ability::Prototype` of `c`, if any.
///
/// Refuses a card with two `Ability::Prototype` abilities as
/// `engine:prototype twice`.
pub fn from_card(c: &Card) -> Result<Option<Proto>, Refusal> {
    let mut out: Option<Proto> = None;
    for a in &c.abilities {
        let Ability::Prototype {
            cost,
            power,
            toughness,
        } = a
        else {
            continue;
        };
        if out.is_some() {
            return Err("engine:prototype twice".into());
        }
        if cost.x > 0 {
            return Err("engine:prototype cost".into());
        }
        let mut colours = cost.colour_mask();
        if colours.count_ones() > 1 {
            colours |= 1 << 6;
        }
        out = Some(Proto {
            cost: pips(cost),
            mana_value: cost.value(),
            colours,
            power: *power,
            toughness: *toughness,
            flex: crate::mech::flex_pips(cost),
        });
    }
    Ok(out)
}
