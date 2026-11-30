//! `gx-scenario::dsl::words`: the card-table words of a `def` line
//! (docs/hld/16-scenarios.md, "Card table"), one group per file.
//!
//! Each `words/<group>.rs` owns its words (`WORDS`: name, parser, help),
//! the `Def` fields they fill (a group struct held by `Def`, such as
//! `def.attach`) and its checks after the whole line. [`WORD_GROUPS`] lists
//! them, one line per group: a new word is a row in its group's table;
//! a new group is a file and one line here. Parsing is tooling: it
//! allocates.

pub mod ability;
pub mod attach;
pub mod effects;
pub mod face;
pub mod faces;
pub mod flow;
pub mod mana;
pub mod spell;
pub mod statics;
pub mod tokens;

use super::{Cur, Def, Problem};

/// One card-table word: its name, its parser (after the name, filling its
/// group's part of the `Def`) and a one-line help.
pub struct Word {
    pub name: &'static str,
    pub(crate) parse: fn(&mut Cur<'_>, &mut Def) -> Result<(), Problem>,
    pub help: &'static str,
}

/// One group of words and its checks after the whole `def` line.
pub struct WordGroup {
    pub name: &'static str,
    pub words: &'static [Word],
    pub(crate) check: fn(u32, &Def) -> Result<(), Problem>,
}

/// A group with no check of its own.
fn no_check(_: u32, _: &Def) -> Result<(), Problem> {
    Ok(())
}

/// Every group of card-table words, in lookup and check order.
pub const WORD_GROUPS: &[WordGroup] = &[
    WordGroup {
        name: "spell",
        words: spell::WORDS,
        check: spell::check,
    },
    WordGroup {
        name: "ability",
        words: ability::WORDS,
        check: ability::check,
    },
    WordGroup {
        name: "attach",
        words: attach::WORDS,
        check: attach::check,
    },
    WordGroup {
        name: "face",
        words: face::WORDS,
        check: no_check,
    },
    WordGroup {
        name: "faces",
        words: faces::WORDS,
        check: no_check,
    },
    WordGroup {
        name: "statics",
        words: statics::WORDS,
        check: statics::check,
    },
    WordGroup {
        name: "effects",
        words: effects::WORDS,
        check: no_check,
    },
    WordGroup {
        name: "tokens",
        words: tokens::WORDS,
        check: no_check,
    },
    WordGroup {
        name: "mana",
        words: mana::WORDS,
        check: no_check,
    },
    WordGroup {
        name: "flow",
        words: flow::WORDS,
        check: no_check,
    },
];

/// The word of that name, from any group.
pub(super) fn find(name: &str) -> Option<&'static Word> {
    WORD_GROUPS
        .iter()
        .flat_map(|f| f.words)
        .find(|w| w.name == name)
}

/// Every group's checks after the whole line.
pub(super) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    WORD_GROUPS.iter().try_for_each(|f| (f.check)(line, d))
}
