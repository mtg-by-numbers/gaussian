//! `gx-compile::bestow`: a creature card with bestow (CR 702.103) and its
//! bestowed face.
//!
//! [`keyword`] records the bestow cost on the card's row ([`Row::bestow`]).
//! [`face`] builds the row the program serves as the card's face 1
//! (`Layout::Bestow`): the card as a bestowed Aura (CR 702.103b), an
//! enchantment with the subtype Aura and no other subtype (205.3d: its
//! creature types go with the creature type), enchant creature (the face's
//! attach byte and its one target "creature", 303.4a, 702.5a), and the bestow
//! cost as the cost a cast of it pays (702.103a, 601.2b, 601.2f). Its mana
//! value and colours stay the card's (202.3, 105.2: an alternative cost does
//! not change the mana cost). It has the card's abilities, which the engine
//! reads through face 0 (`gx_view::chars::printed_face`). A face 1 record of
//! another alternative cost is dropped: a spell is cast with at most one
//! alternative cost (118.9a).
//!
//! Design: [702-b-faces.md](../../../docs/rules/702-b-faces.md).

use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::filter::{CardType, Zone};
use gx_prog::spell::{FlexPip, Pips, Target};

use crate::filter::{Refusal, Subtypes, zone_code};
use crate::layout::{Row, pips, types};
use crate::mech::attach;

/// A card's bestow cost (CR 702.103a).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bestow {
    /// The cost in pips (WUBRG C, snow, generic).
    pub cost: Pips,
    /// Its hybrid and Phyrexian pips (CR 107.4e, 107.4f).
    pub flex: Vec<FlexPip>,
    /// The number of `{X}` symbols in the bestow cost (CR 107.3a).
    pub x: u8,
}

/// CR 702.103a: records `m` as the bestow cost of creature card `c`. A
/// noncreature card or a second bestow refuses `engine:bestow variant`.
pub fn keyword(m: &ManaCost, c: &Card, row: &mut Row) -> Result<(), Refusal> {
    if !c.is(CardType::Creature) || row.bestow.is_some() {
        return Err("engine:bestow variant".into());
    }
    row.bestow = Some(Bestow {
        cost: pips(m),
        flex: crate::mech::flex_pips(m),
        x: m.x,
    });
    Ok(())
}

/// The bestowed face of the card whose face 0 is `row` (module doc); `None`
/// when it has no bestow. `st` numbers the subtype Aura.
pub fn face(row: &Row, st: &Subtypes) -> Result<Option<Row>, Refusal> {
    let Some(b) = row.bestow.as_ref() else {
        return Ok(None);
    };
    let mut face = row.clone();
    face.bestow = None;
    // CR 702.103a: the bestow cost is paid rather than the mana cost; the wrong
    // compile (toggle `bestow-face-printed-cost`) keeps the printed one.
    if !crate::toggle::on("bestow-face-printed-cost") {
        face.cost = b.cost;
        face.flex = b.flex.clone();
        face.x = b.x;
    }
    face.no_cost = false;
    // CR 702.103b, 205.1b: an Aura enchantment, not a creature. The wrong
    // compile (toggle `bestowed-face-stays-creature`) keeps the card's types.
    if !crate::toggle::on("bestowed-face-stays-creature") {
        face.types = (row.types & !types::CREATURE) | types::ENCHANTMENT;
    }
    face.subtypes = [0; gx_prog::filter::SUBTYPE_CELLS];
    if let Some(s) = face.subtypes.first_mut() {
        *s = st.id("Aura")?;
    }
    // CR 702.103b, 303.4a: enchant creature, and the spell targets one.
    face.mech.attach = attach::AURA;
    face.mech.enchant = types::CREATURE;
    face.mech.enchant_controller = 0;
    let battlefield = 1u8 << zone_code(Zone::Battlefield);
    face.targets = vec![Target::plain(battlefield, types::CREATURE, false)];
    // CR 118.9a: one alternative cost.
    face.casting
        .records
        .retain(|r| r.flags & gx_prog::casting::flag::ALTERNATIVE == 0);
    Ok(Some(face))
}
