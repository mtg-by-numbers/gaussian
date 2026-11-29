//! `gx-scenario::dsl::words::attach`: `aura`, `equipment`, `equip MANA` and
//! `control-enchanted` (CR 303.4, 301.5, 702.6a, 613.1b).

use super::Word;
use crate::dsl::{Cur, Def, Problem, err, is_mana};

/// A def's attachment words.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AttachWords {
    /// `aura` (1) or `equipment` (2): the face's attachment kind (gx-view
    /// `ce::part::attach`, CR 303.4, 301.5); 0 for none.
    pub kind: u8,
    /// `equip MANA`: an equip ability for that cost (CR 702.6a).
    pub equip: Option<String>,
    /// `control-enchanted`: an Aura's static, "you control enchanted
    /// permanent" (layer 2, CR 613.1b, 303.4e).
    pub control: bool,
}

fn aura(_: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.attach.kind = 1;
    Ok(())
}

fn equipment(_: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.attach.kind = 2;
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
    d.attach.equip = Some(m.to_string());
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
        help: "equip MANA: an equip ability (CR 702.6a)",
    },
];
