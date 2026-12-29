//! `gx-scenario::dsl::ext`: the wave-2 lanes' expectation and setup words
//! (cr2-seams). Each lane owns `ext/cr2_<k>.rs` with its `EXPECTS` and
//! `SETUPS` ([`ExtWord`] rows: name, parser of the arguments after the
//! name, help); [`EXT_GROUPS`] lists the 14 groups once. `stmt` looks a
//! word up here only after its own words, so a base word is never
//! shadowed, and `tests/dsl.rs` fails a word two groups (or a group and
//! a base word, [`BASE_EXPECTS`], [`BASE_SETUPS`]) both claim. Every word
//! also has a claim file, `claims/expect/<name>` or `claims/setup/<name>`,
//! holding its group, so two lanes adding one word conflict in git
//! (`corpus/word_claims.rs`). A parsed
//! word is an [`ExtFact`]; the engine dispatches it by group
//! (`run::engine::ext`). Parsing is tooling: it allocates.

mod cr2_choose;
mod cr2_combat;
mod cr2_costs;
mod cr2_delayed;
mod cr2_game;
mod cr2_keywords;
mod cr2_layers;
mod cr2_layouts;
mod cr2_objects;
mod cr2_pwbattle;
mod cr2_queries;
mod cr2_status;
mod cr2_tokens;
mod cr2_turns;

use super::{Arg, Cur, ExtFact, Problem};

/// One wave-2 word: its name, the parser of its arguments (after the
/// name) and a one-line help.
pub struct ExtWord {
    pub name: &'static str,
    pub(crate) parse: fn(&mut Cur<'_>) -> Result<Vec<Arg>, Problem>,
    pub help: &'static str,
}

/// One lane's words; `name` is its `run::engine::ext` file (`cr2_<k>`).
pub struct ExtGroup {
    pub name: &'static str,
    pub expects: &'static [ExtWord],
    pub setups: &'static [ExtWord],
}

/// Every lane's words, in lookup order.
pub const EXT_GROUPS: &[ExtGroup] = &[
    ExtGroup {
        name: "cr2_game",
        expects: cr2_game::EXPECTS,
        setups: cr2_game::SETUPS,
    },
    ExtGroup {
        name: "cr2_turns",
        expects: cr2_turns::EXPECTS,
        setups: cr2_turns::SETUPS,
    },
    ExtGroup {
        name: "cr2_combat",
        expects: cr2_combat::EXPECTS,
        setups: cr2_combat::SETUPS,
    },
    ExtGroup {
        name: "cr2_pwbattle",
        expects: cr2_pwbattle::EXPECTS,
        setups: cr2_pwbattle::SETUPS,
    },
    ExtGroup {
        name: "cr2_status",
        expects: cr2_status::EXPECTS,
        setups: cr2_status::SETUPS,
    },
    ExtGroup {
        name: "cr2_choose",
        expects: cr2_choose::EXPECTS,
        setups: cr2_choose::SETUPS,
    },
    ExtGroup {
        name: "cr2_objects",
        expects: cr2_objects::EXPECTS,
        setups: cr2_objects::SETUPS,
    },
    ExtGroup {
        name: "cr2_delayed",
        expects: cr2_delayed::EXPECTS,
        setups: cr2_delayed::SETUPS,
    },
    ExtGroup {
        name: "cr2_layers",
        expects: cr2_layers::EXPECTS,
        setups: cr2_layers::SETUPS,
    },
    ExtGroup {
        name: "cr2_costs",
        expects: cr2_costs::EXPECTS,
        setups: cr2_costs::SETUPS,
    },
    ExtGroup {
        name: "cr2_queries",
        expects: cr2_queries::EXPECTS,
        setups: cr2_queries::SETUPS,
    },
    ExtGroup {
        name: "cr2_tokens",
        expects: cr2_tokens::EXPECTS,
        setups: cr2_tokens::SETUPS,
    },
    ExtGroup {
        name: "cr2_keywords",
        expects: cr2_keywords::EXPECTS,
        setups: cr2_keywords::SETUPS,
    },
    ExtGroup {
        name: "cr2_layouts",
        expects: cr2_layouts::EXPECTS,
        setups: cr2_layouts::SETUPS,
    },
];

/// The expectation words `stmt::expect` parses itself.
pub const BASE_EXPECTS: &[&str] = &[
    "life",
    "count",
    "zone",
    "stale",
    "live",
    "events",
    "decision",
    "pool",
    "lost",
    "alive",
    "tapped",
    "untapped",
    "attacking",
    "blocking",
    "blocked",
    "out-of-combat",
    "offered",
    "not-offered",
    "poison",
    "rad",
    "energy",
    "experience",
    "tickets",
    "cmd-damage",
    "winner",
    "castable",
    "not-castable",
    "counter",
    "damage",
    "power",
    "toughness",
    "loyalty",
    "defense",
    "tape-empty",
    "attached",
    "unattached",
    "subtype",
    "not-subtype",
    "chosen-type",
    "chosen-colour",
    "chosen-word",
    "chosen-player",
    "deck",
    "controller",
    "mode",
    "library",
    "share",
    "picked",
];

/// The setup words `stmt::setup_stmt` parses itself (and `tape`).
pub const BASE_SETUPS: &[&str] = &[
    "life",
    "rad",
    "poison",
    "energy",
    "experience",
    "tickets",
    "spells-cast",
    "lands-played",
    "card",
    "commander",
    "turn",
    "priority",
    "mana",
    "tape",
];

/// Which of a group's two tables a word is looked up in.
#[derive(Clone, Copy)]
pub(super) enum Kind {
    Expect,
    Setup,
}

/// The group and word of that name, when a lane claims it.
pub(super) fn find(name: &str, kind: Kind) -> Option<(&'static str, &'static ExtWord)> {
    EXT_GROUPS.iter().find_map(|g| {
        let words = match kind {
            Kind::Expect => g.expects,
            Kind::Setup => g.setups,
        };
        words.iter().find(|w| w.name == name).map(|w| (g.name, w))
    })
}

/// The rest of the statement parsed as `group`'s word `w`.
pub(super) fn fact(
    c: &mut Cur<'_>,
    group: &'static str,
    w: &'static ExtWord,
) -> Result<ExtFact, Problem> {
    Ok(ExtFact {
        group,
        word: w.name,
        args: (w.parse)(c)?,
    })
}
