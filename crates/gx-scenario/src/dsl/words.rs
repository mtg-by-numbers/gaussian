//! `gx-scenario::dsl::words`: the card-table words of a `def` line
//! (docs/hld/16-scenarios.md, "Card table"), one family per file.
//!
//! Each `words/<family>.rs` owns its words (`WORDS`: name, parser, help),
//! the `Def` fields they fill (a family struct held by `Def`, such as
//! `def.attach`) and its checks after the whole line. [`FAMILIES`] lists
//! them, one line per family: a new word is a row in its family's table;
//! a new family is a file and one line here. Parsing is tooling: it
//! allocates.

pub mod ability;
pub mod attach;
pub mod effects;
pub mod face;
pub mod faces;
pub mod mana;
pub mod spell;
pub mod statics;
pub mod tokens;

use super::{Cur, Def, Problem};

/// One card-table word: its name, its parser (after the name, filling its
/// family's part of the `Def`) and a one-line help.
pub struct Word {
    pub name: &'static str,
    pub(crate) parse: fn(&mut Cur<'_>, &mut Def) -> Result<(), Problem>,
    pub help: &'static str,
}

/// One family of words and its checks after the whole `def` line.
pub struct Family {
    pub name: &'static str,
    pub words: &'static [Word],
    pub(crate) check: fn(u32, &Def) -> Result<(), Problem>,
}

/// A family with no check of its own.
fn no_check(_: u32, _: &Def) -> Result<(), Problem> {
    Ok(())
}

/// Every family of card-table words, in lookup and check order.
pub const FAMILIES: &[Family] = &[
    Family {
        name: "spell",
        words: spell::WORDS,
        check: no_check,
    },
    Family {
        name: "ability",
        words: ability::WORDS,
        check: ability::check,
    },
    Family {
        name: "attach",
        words: attach::WORDS,
        check: no_check,
    },
    Family {
        name: "face",
        words: face::WORDS,
        check: no_check,
    },
    Family {
        name: "faces",
        words: faces::WORDS,
        check: no_check,
    },
    Family {
        name: "statics",
        words: statics::WORDS,
        check: statics::check,
    },
    Family {
        name: "effects",
        words: effects::WORDS,
        check: no_check,
    },
    Family {
        name: "tokens",
        words: tokens::WORDS,
        check: no_check,
    },
    Family {
        name: "mana",
        words: mana::WORDS,
        check: no_check,
    },
];

/// The word of that name, from any family.
pub(super) fn find(name: &str) -> Option<&'static Word> {
    FAMILIES
        .iter()
        .flat_map(|f| f.words)
        .find(|w| w.name == name)
}

/// Every family's checks after the whole line.
pub(super) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    FAMILIES.iter().try_for_each(|f| (f.check)(line, d))
}
