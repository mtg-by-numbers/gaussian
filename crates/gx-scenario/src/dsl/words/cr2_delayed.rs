//! `gx-scenario::dsl::words::cr2_delayed`: the `delayed` lane's card-table words
//! (CR 603.7, 603.12). `Def::cr2_delayed` ([`Cr2DelayedWords`]) holds what
//! they fill; the engine reads it in `run::engine::program::cr2_delayed`.
//!
//! - `delayed EVENT [hold sN] "ASM" [filter "WORDS"]...`: the spell's routine
//!   ends by creating a delayed triggered ability (`DELAY`) whose effect is
//!   `ASM`; it triggers at the next `EVENT` (`end`, `your-end`, `upkeep`,
//!   `your-upkeep`, `your-gain-life`) and only once. With `hold sN` (`s0` to
//!   `s5`), the record holds set register `sN`'s live objects (CR 603.7c).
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
use super::ability::{FilterWords, Owner, filter_words};
use crate::dsl::{Cur, Def, Problem, err};
pub use lasting::{Lasting, Until};
pub use until::{UntilAction, UntilOneShot, UntilWhen};

/// A delayed trigger's event word.
pub const EVENTS: &[&str] = &["end", "your-end", "upkeep", "your-upkeep", "your-gain-life"];

/// One `delayed` or `reflexive` word parsed on a `def`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Later {
    /// The routine whose ops make it (the spell's, or the `activated` or
    /// `triggered` word before it).
    pub owner: Owner,
    /// The event word (`None` for a reflexive trigger).
    pub event: Option<String>,
    /// Optional held set register (`s0..s5`, CR 603.7c).
    pub hold: Option<u8>,
    /// The trigger's effect assembly.
    pub does: String,
    /// Optional `filter "..."` pool entries for the trigger's own routine.
    pub filters: Vec<FilterWords>,
}

/// What the `delayed` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2DelayedWords {
    /// The triggers, in the order written.
    pub later: Vec<Later>,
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
    let hold = if c.peek_word() == Some("hold") {
        c.i += 1;
        let w = c.word("a set register (s0 to s5)")?;
        let s = w
            .strip_prefix('s')
            .and_then(|n| n.parse::<u8>().ok())
            .filter(|&n| n <= 5)
            .ok_or_else(|| Problem {
                line,
                msg: format!("delayed hold {w:?}: expected s0 to s5"),
            })?;
        Some(s)
    } else {
        None
    };
    let does = c.string("op assembly")?;
    let mut filters = Vec::new();
    while c.peek_word() == Some("filter") {
        c.i += 1;
        filters.push(filter_words(line, &c.string("filter words")?)?);
    }
    d.cr2_delayed.later.push(Later {
        owner: d.last,
        event: Some(event.to_string()),
        hold,
        does,
        filters,
    });
    Ok(())
}

fn reflexive(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let does = c.string("op assembly")?;
    d.cr2_delayed.later.push(Later {
        owner: d.last,
        event: None,
        hold: None,
        does,
        filters: Vec::new(),
    });
    Ok(())
}

/// The `delayed` lane's card-table words.
pub const WORDS: &[Word] = &[
    Word {
        name: "delayed",
        parse: delayed,
        help: "delayed end|your-end|upkeep|your-upkeep|your-gain-life [hold sN] \"ASM\" [filter \"WORDS\"]...: the spell makes a delayed trigger that runs ASM once (CR 603.7)",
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
