//! `gx-scenario::dsl::words::cr2_turns`: the `turns` lane's card-table words.
//! `Def::cr2_turns` ([`Cr2TurnsWords`]) holds what they fill; the engine reads
//! it in `run::engine::program::cr2_turns`.

use super::{Cur, Def, Problem, Word};

/// What the `turns` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2TurnsWords {
    /// `works-in-command`: the def's triggered abilities work only while the
    /// card is in the command zone (CR 113.6b, 903.6).
    pub in_command: bool,
}

fn works_in_command(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_turns.in_command = true;
    Ok(())
}

/// The `turns` lane's card-table words.
pub const WORDS: &[Word] = &[Word {
    name: "works-in-command",
    parse: works_in_command,
    help: "works-in-command: the def's triggered abilities work only while the card is in the command zone (CR 113.6b, 903.6)",
}];

/// Trigger event words (`triggered WORD ...`) the `turns` lane adds; the
/// engine maps each in `run::engine::program::cr2_turns::TRIGGERS`.
///
/// `begin-combat`, `end-combat`, `end-step` and `main1` fire on the
/// controller's own step (CR 500.6, 507.1, 511.2, 513.1); `each-end-step` on
/// any seat's end step; `host-upkeep` on the upkeep of the controller of the
/// object the source is attached to (CR 303.4, 603.2); `first-upkeep` on the
/// controller's upkeep in the first turn that player begins (CR 503.1, 500.1).
pub const TRIGGERS: &[&str] = &[
    "host-upkeep",
    "first-upkeep",
    "begin-combat",
    "end-combat",
    "end-step",
    "each-end-step",
    "main1",
    "main2",
];

/// The `turns` lane's check after the whole `def` line.
pub(crate) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    if d.cr2_turns.in_command && d.triggered.is_empty() {
        return Err(Problem {
            line,
            msg: "works-in-command needs a triggered ability (CR 113.6b)".to_string(),
        });
    }
    Ok(())
}
