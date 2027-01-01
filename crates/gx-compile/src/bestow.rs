//! `gx-compile::bestow`: a creature card with bestow (CR 702.103) or mutate
//! (CR 702.140) and the face it has when it is cast for that cost.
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
//! [`mutate`] and [`mutating`] do the same for `Layout::Mutate`: the mutating creature
//! spell is the card as it is, for its mutate cost, with one target, a non-Human creature
//! with the same owner as the spell (CR 702.140a; `gx-core` reads whose "own" that is).
//!
//! Design: [702-b-faces.md](../../../docs/rules/702-b-faces.md).

use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::filter::{CardType, Filter, Relation, Zone};
use gx_prog::spell::{FlexPip, Pips, Target};

use crate::filter::{Refusal, Site, Subtypes, zone_code};
use crate::layout::{Row, pips, types};
use crate::mech::attach;

/// A card's bestow or mutate cost (CR 702.103a, 702.140a).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bestow {
    /// The cost in pips (WUBRG C, snow, generic).
    pub cost: Pips,
    /// Its hybrid and Phyrexian pips (CR 107.4e, 107.4f).
    pub flex: Vec<FlexPip>,
    /// The number of `{X}` symbols in the cost (CR 107.3a).
    pub x: u8,
}

/// CR 702.103a: records `m` as the bestow cost of creature card `c`. A
/// noncreature card or a second bestow refuses `engine:bestow variant`.
pub fn keyword(m: &ManaCost, c: &Card, row: &mut Row) -> Result<(), Refusal> {
    if !c.is(CardType::Creature) || row.bestow.is_some() {
        return Err("engine:bestow variant".into());
    }
    row.bestow = Some(of(m));
    // Wrong compile (toggle `bestow-card-is-an-aura`, CR 702.103b): the card is an Aura wherever it is.
    if crate::toggle::on("bestow-card-is-an-aura") {
        (row.mech.attach, row.mech.enchant) = (attach::AURA, types::CREATURE);
    }
    Ok(())
}

/// CR 702.140a: records `m` as the mutate cost of creature card `c`. A
/// noncreature card or a second mutate refuses `engine:mutate variant`.
pub fn mutate(m: &ManaCost, c: &Card, row: &mut Row) -> Result<(), Refusal> {
    if !c.is(CardType::Creature) || row.mutate.is_some() {
        return Err("engine:mutate variant".into());
    }
    row.mutate = Some(of(m));
    Ok(())
}

fn of(m: &ManaCost) -> Bestow {
    Bestow {
        cost: pips(m),
        flex: crate::mech::flex_pips(m),
        x: m.x,
    }
}

/// The face of `row`'s card cast for the alternative cost `b`: everything else is the card's
/// (CR 118.9c, 202.3b), and no other alternative cost is paid with it (118.9a).
fn at_cost(row: &Row, b: &Bestow) -> Row {
    let mut face = row.clone();
    (face.bestow, face.mutate) = (None, None);
    (face.cost, face.flex, face.x) = (b.cost, b.flex.clone(), b.x);
    face.no_cost = false;
    face.casting
        .records
        .retain(|r| r.flags & gx_prog::casting::flag::ALTERNATIVE == 0);
    face
}

/// The mutating creature spell of the card whose face 0 is `row` (module doc); `None` when it has no
/// mutate.
pub fn mutating(row: &Row, st: &Subtypes) -> Result<Option<Row>, Refusal> {
    let Some(b) = row.mutate.as_ref() else {
        // CR 118.6: a permission to cast it for a mutate cost it does not have.
        let asked = |r: &gx_prog::casting::Casting| r.yard_mutate();
        if row.casting.records.iter().any(asked) {
            return Err("engine:mutate variant".into());
        }
        return Ok(None);
    };
    let mut face = at_cost(row, b);
    let own = Filter::Owner(Relation::You);
    // Wrong compile (toggle `mutate-takes-a-human`, CR 702.140a): any creature is taken.
    let asked = if crate::toggle::on("mutate-takes-a-human") {
        own
    } else {
        let human = Filter::Subtype("Human".into());
        Filter::AllOf(vec![Filter::Not(Box::new(human)), own])
    };
    let mut target = Target::plain(1u8 << zone_code(Zone::Battlefield), types::CREATURE, false);
    target.filter = crate::filter::compile(&asked, Site::SpellTarget, st)?;
    face.targets = vec![target];
    Ok(Some(face))
}

/// The bestowed face of the card whose face 0 is `row` (module doc); `None`
/// when it has no bestow. `st` numbers the subtype Aura.
pub fn face(row: &Row, st: &Subtypes) -> Result<Option<Row>, Refusal> {
    let Some(b) = row.bestow.as_ref() else {
        return Ok(None);
    };
    let mut face = at_cost(row, b);
    // CR 702.103a: the bestow cost is paid rather than the mana cost; the wrong
    // compile (toggle `bestow-face-printed-cost`) keeps the printed one.
    if crate::toggle::on("bestow-face-printed-cost") {
        (face.cost, face.flex, face.x) = (row.cost, row.flex.clone(), row.x);
    }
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
    Ok(Some(face))
}
