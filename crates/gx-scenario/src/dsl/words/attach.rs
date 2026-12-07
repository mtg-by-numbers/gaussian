//! `gx-scenario::dsl::words::attach`: `aura`, `equipment`, `equip MANA [legendary]`,
//! `fortification`, `fortify MANA` and `control-enchanted` (CR 303.4, 301.5,
//! 301.6, 702.6a, 702.6c, 702.6d, 702.67a, 613.1b).

use super::Word;
use crate::dsl::{Cur, Def, Problem, err, is_mana};

/// An optional target quality on an `equip` word (CR 702.6c).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EquipQuality {
    /// `equip MANA legendary`: targets only a legendary creature you control.
    Legendary,
}

/// A def's attachment words.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AttachWords {
    /// `aura` (1), `equipment` (2) or `fortification` (3): the face's
    /// attachment kind (gx-view `ce::part::attach`, CR 303.4, 301.5, 301.6);
    /// 0 for none.
    pub kind: u8,
    /// `equip MANA [legendary]`, once per equip ability, in order (CR 702.6a, 702.6c, 702.6d).
    pub equip: Vec<(String, Option<EquipQuality>)>,
    /// `fortify MANA`, once per fortify ability, in order (CR 702.67a, 702.67c).
    pub fortify: Vec<String>,
    /// `control-enchanted`: an Aura's static, "you control enchanted
    /// permanent" (layer 2, CR 613.1b, 303.4m).
    pub control: bool,
}

impl AttachWords {
    /// Number of keyword-expanded attachment abilities on this def.
    pub fn ability_count(&self) -> usize {
        self.equip.len() + self.fortify.len()
    }
}

fn aura(_: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.attach.kind = 1;
    Ok(())
}

fn equipment(_: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.attach.kind = 2;
    Ok(())
}

fn fortification(_: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.attach.kind = 3;
    Ok(())
}

fn control(_: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.attach.control = true;
    Ok(())
}

fn equip(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let m = c.word("an equip cost")?;
    if !is_mana(m) {
        return err(line, format!("bad equip cost {m:?}"));
    }
    let quality = if c.peek_word() == Some("legendary") {
        let _ = c.word("equip quality")?;
        Some(EquipQuality::Legendary)
    } else {
        None
    };
    d.attach.equip.push((m.to_string(), quality));
    Ok(())
}

fn fortify(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let m = c.word("a fortify cost")?;
    if !is_mana(m) {
        return err(line, format!("bad fortify cost {m:?}"));
    }
    d.attach.fortify.push(m.to_string());
    Ok(())
}

/// The attachment words belong to the card types that carry them (CR 303.4,
/// 301.5, 301.6, 702.6a, 702.67a).
pub(super) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    const ARTIFACT: u16 = 1;
    const ENCHANTMENT: u16 = 1 << 5;
    let a = &d.attach;
    if a.kind == 1 && d.types & ENCHANTMENT == 0 {
        return err(line, "an aura is an enchantment");
    }
    if (a.kind == 2 || !a.equip.is_empty()) && d.types & ARTIFACT == 0 {
        return err(line, "equipment and equip belong to an artifact");
    }
    if !a.equip.is_empty() && a.kind != 2 {
        return err(line, "equip belongs to equipment");
    }
    if (a.kind == 3 || !a.fortify.is_empty()) && d.types & ARTIFACT == 0 {
        return err(line, "fortification and fortify belong to an artifact");
    }
    if !a.fortify.is_empty() && a.kind != 3 {
        return err(line, "fortify belongs to a fortification");
    }
    if a.control && a.kind != 1 {
        return err(line, "control-enchanted belongs to an aura");
    }
    Ok(())
}

/// The attachment words.
pub const WORDS: &[Word] = &[
    Word {
        name: "aura",
        parse: aura,
        help: "aura: an Aura (CR 303.4)",
    },
    Word {
        name: "control-enchanted",
        parse: control,
        help: "control-enchanted: you control enchanted permanent (CR 613.1b)",
    },
    Word {
        name: "equipment",
        parse: equipment,
        help: "equipment: an Equipment (CR 301.5)",
    },
    Word {
        name: "equip",
        parse: equip,
        help: "equip MANA [legendary]: an equip ability, repeatable (CR 702.6a, 702.6c, 702.6d)",
    },
    Word {
        name: "fortification",
        parse: fortification,
        help: "fortification: a Fortification (CR 301.6)",
    },
    Word {
        name: "fortify",
        parse: fortify,
        help: "fortify MANA: a fortify ability, repeatable (CR 702.67a, 702.67c)",
    },
];
