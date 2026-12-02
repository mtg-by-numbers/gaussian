//! `gx-scenario::dsl::words::cr2_pwbattle`: the `pwbattle` lane's card-table
//! words (CR 209.1, 210.1, 306.5b, 310.4b).
//!
//! - `loyalty N`: printed loyalty, entering with N loyalty counters (CR 209.1, 306.5b).
//! - `defense N`: printed defense, entering with N defense counters (CR 210.1, 310.4b).
//! - `enters-with KIND N|x`: it enters with N counters of KIND, or X of them
//!   (CR 614.1c, 122.6, 107.3m).
//!
//! `Def::cr2_pwbattle` ([`Cr2PwbattleWords`]) holds what they fill; the engine
//! reads it in `run::engine::program::cr2_pwbattle`. Parsing is tooling: it
//! allocates.

use super::{Def, Problem, Word};
use crate::dsl::Cur;

/// What the `pwbattle` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2PwbattleWords {
    /// `loyalty N`: printed loyalty, entering with N loyalty counters (CR 209.1, 306.5b).
    pub loyalty: Option<u8>,
    /// `defense N`: printed defense, entering with N defense counters (CR 210.1, 310.4b).
    pub defense: Option<u8>,
    /// `enters-with KIND N|x`: (kind name, count; `None` for the spell's X),
    /// at most two per def (CR 614.1c, 122.6, 107.3m).
    pub enters_with: Vec<(String, Option<u8>)>,
    /// `enters-tapped`: it enters tapped, no `Tap` event (CR 614.1d).
    pub enters_tapped: bool,
}

/// A non-negative counter count fitting in `u8` (`Entry::counters`).
fn count(c: &mut Cur<'_>, what: &str) -> Result<u8, Problem> {
    let line = c.line;
    let n = c.uint(what)?;
    u8::try_from(n).map_err(|_| Problem {
        line,
        msg: format!("{what} {n}: at most 255"),
    })
}

fn loyalty(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_pwbattle.loyalty = Some(count(c, "a loyalty number")?);
    Ok(())
}

fn defense(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_pwbattle.defense = Some(count(c, "a defense number")?);
    Ok(())
}

fn enters_with(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let kind = c.word("a counter kind")?.to_string();
    let n = if c.peek_word() == Some("x") {
        c.i += 1;
        None
    } else {
        Some(count(c, "an enters-with count")?)
    };
    d.cr2_pwbattle.enters_with.push((kind, n));
    Ok(())
}

fn enters_tapped(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_pwbattle.enters_tapped = true;
    Ok(())
}

/// The `pwbattle` lane's card-table words.
pub const WORDS: &[Word] = &[
    Word {
        name: "loyalty",
        parse: loyalty,
        help: "loyalty N: enters with N loyalty counters (CR 209.1, 306.5b)",
    },
    Word {
        name: "defense",
        parse: defense,
        help: "defense N: enters with N defense counters (CR 210.1, 310.4b)",
    },
    Word {
        name: "enters-with",
        parse: enters_with,
        help: "enters-with KIND N|x: enters with N (or X) counters of KIND (CR 614.1c, 122.6, 107.3m)",
    },
    Word {
        name: "enters-tapped",
        parse: enters_tapped,
        help: "enters-tapped: it enters tapped, with no Tap event (CR 614.1d)",
    },
];

/// Trigger event words (`triggered WORD ...`) the `pwbattle` lane adds; the
/// engine maps each in `run::engine::program::cr2_pwbattle::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[];

/// The `pwbattle` lane's check after the whole `def` line.
pub(crate) fn check(_line: u32, _d: &Def) -> Result<(), Problem> {
    Ok(())
}
