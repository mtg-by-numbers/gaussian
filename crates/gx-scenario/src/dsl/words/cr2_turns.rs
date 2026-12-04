//! `gx-scenario::dsl::words::cr2_turns`: the `turns` lane's card-table words.
//! Seams stub: no words yet. `Def::cr2_turns` ([`Cr2TurnsWords`]) holds what they
//! fill; the engine reads it in `run::engine::program::cr2_turns`.

use super::{Def, Problem, Word};

/// What the `turns` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2TurnsWords {}

/// The `turns` lane's card-table words.
pub const WORDS: &[Word] = &[];

/// Trigger event words (`triggered WORD ...`) the `turns` lane adds; the
/// engine maps each in `run::engine::program::cr2_turns::TRIGGERS`.
///
/// `begin-combat`, `end-combat`, `end-step` and `main1` fire on the
/// controller's own step (CR 500.6, 507.1, 511.2, 513.1); `each-end-step` on
/// any seat's end step; `host-upkeep` on the upkeep of the controller of the
/// object the source is attached to (CR 303.4, 603.2).
pub const TRIGGERS: &[&str] = &[
    "host-upkeep",
    "begin-combat",
    "end-combat",
    "end-step",
    "each-end-step",
    "main1",
    "main2",
];

/// The `turns` lane's check after the whole `def` line.
pub(crate) fn check(_line: u32, _d: &Def) -> Result<(), Problem> {
    Ok(())
}
