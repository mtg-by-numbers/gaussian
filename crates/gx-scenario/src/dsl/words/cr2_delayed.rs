//! `gx-scenario::dsl::words::cr2_delayed`: the `delayed` lane's card-table words
//! (CR 603.7, 603.12). `Def::cr2_delayed` ([`Cr2DelayedWords`]) holds what
//! they fill; the engine reads it in `run::engine::program::cr2_delayed`.
//!
//! - `delayed EVENT "ASM"`: the spell's routine ends by creating a delayed
//!   triggered ability (`DELAY`) whose effect is `ASM`; it triggers at the
//!   next `EVENT` (`end`, `your-end`, `upkeep`, `your-upkeep`, `your-gain-life`) and only once.
//! - `reflexive "ASM"`: the spell's routine ends with `REFLEX`: a reflexive
//!   triggered ability whose effect is `ASM` goes on the stack at once.
//!
//! - `lasting ...`: an effect that lasts past the turn (CR 611.2b; [`lasting`]).
//!
//! A word applies to the routine the last `activated` or `triggered` word
//! opened (the spell's before any) and runs after that routine's own ops, in
//! the order written.

mod lasting;
mod until;

use super::Word;
use super::ability::Owner;
use crate::dsl::{Cur, Def, Problem, err};
pub use lasting::{Lasting, Until};
pub use until::{UntilAction, UntilOneShot, UntilWhen};

/// A delayed trigger's event word.
pub const EVENTS: &[&str] = &["end", "your-end", "upkeep", "your-upkeep", "your-gain-life"];

/// What the `delayed` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2DelayedWords {
    /// The triggers, in the order written: the routine whose ops make it
    /// (the spell's, or the `activated` or `triggered` word before it), the
    /// event word (`None` for a reflexive trigger) and the effect's assembly.
    pub later: Vec<(Owner, Option<String>, String)>,
    /// Its `lasting` words, in order (CR 611.2b).
    pub lasting: Vec<Lasting>,
    /// Its `until` one-shot words, in order (CR 610.3, 610.4).
    pub until: Vec<UntilOneShot>,
}

fn delayed(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let event = c.word("a delayed trigger event")?;
    if !EVENTS.contains(&event) {
        return err(line, format!("delayed {event:?}: one of {EVENTS:?}"));
    }
    let does = c.string("op assembly")?;
    d.cr2_delayed
        .later
        .push((d.last, Some(event.to_string()), does));
    Ok(())
}

fn reflexive(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let does = c.string("op assembly")?;
    d.cr2_delayed.later.push((d.last, None, does));
    Ok(())
}

/// The `delayed` lane's card-table words.
pub const WORDS: &[Word] = &[
    Word {
        name: "delayed",
        parse: delayed,
        help: "delayed end|your-end|upkeep|your-upkeep|your-gain-life \"ASM\": the spell makes a delayed trigger that runs ASM once (CR 603.7)",
    },
    Word {
        name: "reflexive",
        parse: reflexive,
        help: "reflexive \"ASM\": the spell makes a reflexive trigger that runs ASM (CR 603.12)",
    },
    lasting::WORD,
    until::WORD,
];

/// Trigger event words (`triggered WORD ...`) the `delayed` lane adds; the
/// engine maps each in `run::engine::program::cr2_delayed::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[];

/// The `delayed` lane's check after the whole `def` line.
pub(crate) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    if d.cr2_delayed.later.len() > 4 {
        return err(line, "at most 4 delayed or reflexive words per def");
    }
    Ok(())
}
