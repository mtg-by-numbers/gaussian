//! `gx-scenario::dsl::words::mana`: `mana-choice C...`, `mana chosen` and
//! `spend-only-subtype "S"` (w7-mana, m1r-8, m1l-4b; CR 106.1, 106.6, 605.1a,
//! 607.2).

use super::Word;
use super::face::colour_words;
use crate::dsl::{Cur, Def, Problem, err};

/// A def's mana words.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ManaWords {
    /// `mana-choice C...`: `{T}`: add one mana of any one of those colours,
    /// one mana ability per colour in W U B R G order (CR 106.1, 605.1a).
    pub choice: u8,
    /// `spend-only-subtype "S"`: `{T}`: add `{W}`, spend it only to cast a
    /// spell of subtype `S` (CR 106.6, 205.3). One per def.
    pub subtype: Option<String>,
    /// `spend-only-subtype-any "S"`: as `spend-only-subtype`, but one mana of
    /// any one colour, one ability per colour (CR 106.1, 106.6).
    pub subtype_any: bool,
    /// `spend-only-subtype-ability "S"`: as `spend-only-subtype`, and it also
    /// pays an ability whose source has subtype `S` (CR 106.6, 205.3).
    pub subtype_ability: bool,
    /// `mana chosen`: `{T}`: add one mana of the colour the permanent chose as
    /// it entered (CR 607.2, 106.1). One per def.
    pub chosen: bool,
    /// `mana chosen-type` (1) or `mana chosen-type-ability` (2): `{T}`: add
    /// `{C}`, spent only on a creature spell of the creature type the permanent
    /// chose as it entered, and for 2 on an ability of a creature of it too
    /// (CR 106.6, 607.2d, 205.3m). One per def.
    pub chosen_type: u8,
}

fn choice(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.mana.choice |= colour_words(c, "mana-choice")?;
    Ok(())
}

fn chosen(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let kind = c.word("chosen")?;
    if kind.starts_with("chosen-type") {
        if d.mana.chosen_type != 0 {
            return err(line, "mana chosen-type: one per def");
        }
        d.mana.chosen_type = 1 + u8::from(kind == "chosen-type-ability");
        return Ok(());
    }
    if kind != "chosen" {
        return err(line, "mana chosen");
    }
    if d.mana.chosen {
        return err(line, "mana chosen: one per def");
    }
    d.mana.chosen = true;
    Ok(())
}

fn spend_only_subtype(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let name = c.string("a subtype name")?;
    if name.is_empty() {
        return err(line, "spend-only-subtype: a subtype name");
    }
    if d.mana.subtype.is_some() {
        return err(line, "spend-only-subtype: one per def");
    }
    d.mana.subtype = Some(name);
    Ok(())
}

/// `ban-spells-except "T"`: `{T}`: add `{C}`, which can't be spent to cast a spell that is not
/// of card type `T` (CR 106.6, 118.12): the subtype slot holds `!T`, which the program's
/// restricted-mana list reads as a prohibition (`run::engine::program::mana`).
fn ban_spells_except(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let name = c.string("a card type name")?;
    if !["Artifact", "Creature", "Planeswalker", "Land"].contains(&name.as_str()) {
        return err(
            line,
            "ban-spells-except: Artifact, Creature, Planeswalker or Land",
        );
    }
    if d.mana.subtype.is_some() {
        return err(line, "ban-spells-except: one per def");
    }
    d.mana.subtype = Some(format!("!{name}"));
    Ok(())
}

fn spend_only_subtype_any(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    spend_only_subtype(c, d)?;
    d.mana.subtype_any = true;
    Ok(())
}

fn spend_only_subtype_ability(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    spend_only_subtype(c, d)?;
    d.mana.subtype_ability = true;
    Ok(())
}

/// The mana words.
pub const WORDS: &[Word] = &[
    Word {
        name: "mana-choice",
        parse: choice,
        help: "mana-choice C...: tap for one mana of one colour (CR 106.1)",
    },
    Word {
        name: "mana",
        parse: chosen,
        help: "mana chosen | chosen-type | chosen-type-ability: tap for one mana of the chosen colour (CR 607.2), or {C} for creature spells of the chosen type (CR 106.6)",
    },
    Word {
        name: "spend-only-subtype",
        parse: spend_only_subtype,
        help: "spend-only-subtype \"S\": tap for {W}, spend only on a spell of subtype S (CR 106.6)",
    },
    Word {
        name: "spend-only-subtype-ability",
        parse: spend_only_subtype_ability,
        help: "spend-only-subtype-ability \"S\": tap for {W}, spend only on a spell of subtype S or an ability of a source of subtype S (CR 106.6)",
    },
    Word {
        name: "ban-spells-except",
        parse: ban_spells_except,
        help: "ban-spells-except \"T\": tap for {C}, which can't be spent to cast a spell that is not of card type T (CR 106.6, 118.12)",
    },
    Word {
        name: "spend-only-subtype-any",
        parse: spend_only_subtype_any,
        help: "spend-only-subtype-any \"S\": tap for one mana of any colour, spend only on a spell of subtype S (CR 106.1, 106.6)",
    },
];
