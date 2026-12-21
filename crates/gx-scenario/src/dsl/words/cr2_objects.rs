//! `gx-scenario::dsl::words::cr2_objects`: the `objects` lane's card-table words.
//! Seams stub: no words yet. `Def::cr2_objects` ([`Cr2ObjectsWords`]) holds what they
//! fill; the engine reads it in `run::engine::program::cr2_objects`.

use super::{Def, Problem, Word};

/// What the `objects` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2ObjectsWords {}

/// The `objects` lane's card-table words.
pub const WORDS: &[Word] = &[];

/// Trigger event words (`triggered WORD ...`) the `objects` lane adds; the
/// engine maps each in `run::engine::program::cr2_objects::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[
    "unattached",
    "countered",
    "to-graveyard",
    "enters-from-graveyard",
    "discard",
    "opponent-discards",
    "opponent-cycles",
    "discard-from-graveyard",
    "opponent-loses-life",
    "cycle",
    "player-loses",
    "you-lose",
    "phases-out",
    "damage-prevented",
    "you-sacrifice",
    "you-sacrifice-mana",
    "leaves-your-graveyard",
    "leaves-opponents-graveyard",
    "opponent-sacrifices",
    "targeted-by-opponent",
    "targeted-by-you",
];

/// The `objects` lane's check after the whole `def` line.
pub(crate) fn check(_line: u32, _d: &Def) -> Result<(), Problem> {
    Ok(())
}
