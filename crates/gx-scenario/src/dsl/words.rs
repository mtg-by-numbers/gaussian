//! `gx-scenario::dsl::words`: the card-table words of a `def` line
//! (docs/hld/16-scenarios.md, "Card table"), one group per file.
//!
//! Each `words/<group>.rs` owns its words (`WORDS`: name, parser, help),
//! the `Def` fields they fill (a group struct held by `Def`, such as
//! `def.attach`) and its checks after the whole line. [`WORD_GROUPS`] lists
//! them, one line per group: a new word is a row in its group's table;
//! a new group is a file and one line here. A new word also adds its
//! claim file, `claims/def/<name>` holding the group (`corpus/word_claims.rs`).
//! Parsing is tooling: it allocates.

pub mod ability;
pub mod again;
pub mod alt_tap;
pub mod attach;
pub mod copy_except;
pub mod count_reduce;
pub mod counter_limit;
pub mod cr2_choose;
pub mod cr2_combat;
pub mod cr2_costs;
pub mod cr2_damage;
pub mod cr2_delayed;
pub mod cr2_game;
pub mod cr2_keywords;
pub mod cr2_layers;
pub mod cr2_layouts;
pub mod cr2_objects;
pub mod cr2_pwbattle;
pub mod cr2_queries;
pub mod cr2_status;
pub mod cr2_tokens;
pub mod cr2_turns;
pub mod effects;
pub mod either_gate;
pub mod exile_gate;
pub mod face;
pub mod faces;
pub mod flow;
pub mod mana;
pub mod player_rule;
pub mod repl;
pub mod saga;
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
    /// The group's `triggered` event words (`TRIGGER_EVENTS` are the base).
    pub triggers: &'static [&'static str],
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
        triggers: &[],
        words: spell::WORDS,
        check: spell::check,
    },
    WordGroup {
        name: "ability",
        triggers: &[],
        words: ability::WORDS,
        check: ability::check,
    },
    WordGroup {
        name: "attach",
        triggers: &[],
        words: attach::WORDS,
        check: attach::check,
    },
    WordGroup {
        name: "face",
        triggers: &[],
        words: face::WORDS,
        check: no_check,
    },
    WordGroup {
        name: "faces",
        triggers: &[],
        words: faces::WORDS,
        check: no_check,
    },
    WordGroup {
        name: "statics",
        triggers: &[],
        words: statics::WORDS,
        check: statics::check,
    },
    WordGroup {
        name: "effects",
        triggers: &[],
        words: effects::WORDS,
        check: no_check,
    },
    WordGroup {
        name: "tokens",
        triggers: &[],
        words: tokens::WORDS,
        check: no_check,
    },
    WordGroup {
        name: "mana",
        triggers: &[],
        words: mana::WORDS,
        check: no_check,
    },
    WordGroup {
        name: "flow",
        triggers: &[],
        words: flow::WORDS,
        check: no_check,
    },
    WordGroup {
        name: "cr2_game",
        triggers: cr2_game::TRIGGERS,
        words: cr2_game::WORDS,
        check: cr2_game::check,
    },
    WordGroup {
        name: "cr2_turns",
        triggers: cr2_turns::TRIGGERS,
        words: cr2_turns::WORDS,
        check: cr2_turns::check,
    },
    WordGroup {
        name: "cr2_combat",
        triggers: cr2_combat::TRIGGERS,
        words: cr2_combat::WORDS,
        check: cr2_combat::check,
    },
    WordGroup {
        name: "cr2_pwbattle",
        triggers: cr2_pwbattle::TRIGGERS,
        words: cr2_pwbattle::WORDS,
        check: cr2_pwbattle::check,
    },
    WordGroup {
        name: "cr2_status",
        triggers: cr2_status::TRIGGERS,
        words: cr2_status::WORDS,
        check: cr2_status::check,
    },
    WordGroup {
        name: "cr2_choose",
        triggers: cr2_choose::TRIGGERS,
        words: cr2_choose::WORDS,
        check: cr2_choose::check,
    },
    WordGroup {
        name: "cr2_objects",
        triggers: cr2_objects::TRIGGERS,
        words: cr2_objects::WORDS,
        check: cr2_objects::check,
    },
    WordGroup {
        name: "cr2_delayed",
        triggers: cr2_delayed::TRIGGERS,
        words: cr2_delayed::WORDS,
        check: cr2_delayed::check,
    },
    WordGroup {
        name: "cr2_layers",
        triggers: cr2_layers::TRIGGERS,
        words: cr2_layers::WORDS,
        check: cr2_layers::check,
    },
    WordGroup {
        name: "cr2_costs",
        triggers: cr2_costs::TRIGGERS,
        words: cr2_costs::WORDS,
        check: cr2_costs::check,
    },
    WordGroup {
        name: "count_reduce",
        triggers: &[],
        words: count_reduce::WORDS,
        check: no_check,
    },
    WordGroup {
        name: "either_gate",
        triggers: &[],
        words: either_gate::WORDS,
        check: no_check,
    },
    WordGroup {
        name: "exile_gate",
        triggers: &[],
        words: exile_gate::WORDS,
        check: no_check,
    },
    WordGroup {
        name: "alt_tap",
        triggers: &[],
        words: alt_tap::WORDS,
        check: alt_tap::check,
    },
    WordGroup {
        name: "cr2_queries",
        triggers: cr2_queries::TRIGGERS,
        words: cr2_queries::WORDS,
        check: cr2_queries::check,
    },
    WordGroup {
        name: "cr2_tokens",
        triggers: cr2_tokens::TRIGGERS,
        words: cr2_tokens::WORDS,
        check: cr2_tokens::check,
    },
    WordGroup {
        name: "cr2_keywords",
        triggers: cr2_keywords::TRIGGERS,
        words: cr2_keywords::WORDS,
        check: cr2_keywords::check,
    },
    WordGroup {
        name: "cr2_layouts",
        triggers: cr2_layouts::TRIGGERS,
        words: cr2_layouts::WORDS,
        check: cr2_layouts::check,
    },
    WordGroup {
        name: "cr2_damage",
        triggers: cr2_damage::TRIGGERS,
        words: cr2_damage::WORDS,
        check: cr2_damage::check,
    },
    WordGroup {
        name: "saga",
        triggers: saga::TRIGGERS,
        words: saga::WORDS,
        check: saga::check,
    },
    WordGroup {
        name: "counter_limit",
        triggers: &[],
        words: counter_limit::WORDS,
        check: no_check,
    },
    WordGroup {
        name: "again",
        triggers: &[],
        words: again::WORDS,
        check: no_check,
    },
    WordGroup {
        name: "player_rule",
        triggers: &[],
        words: player_rule::WORDS,
        check: player_rule::check,
    },
    WordGroup {
        name: "repl",
        triggers: &[],
        words: repl::WORDS,
        check: repl::check,
    },
];

/// The word of that name, from any group.
pub(super) fn find(name: &str) -> Option<&'static Word> {
    WORD_GROUPS
        .iter()
        .flat_map(|f| f.words)
        .find(|w| w.name == name)
}

/// Whether a group adds `name` as a `triggered` event word.
pub(super) fn is_ext_trigger(name: &str) -> bool {
    WORD_GROUPS.iter().any(|g| g.triggers.contains(&name))
}

/// Every group's checks after the whole line.
pub(super) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    WORD_GROUPS.iter().try_for_each(|f| (f.check)(line, d))
}
