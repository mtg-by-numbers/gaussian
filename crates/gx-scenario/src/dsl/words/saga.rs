//! `gx-scenario::dsl::words::saga`: the Saga card-table word (CR 715.2).
//!
//! - `chapter N "ROUTINE"`: chapter ability N of the card, a triggered ability
//!   of the card itself whose effect is the routine (`gx-prog::op` assembly).
//!   "{rN1}, {rN2}" is two abilities (CR 715.2c), so it is written as two
//!   `chapter` words. A def with a chapter has the `Saga` subtype.
//! - `read-ahead`: the Saga has read ahead (CR 702.155a): its controller
//!   chooses a chapter number as it enters and it enters with that many lore
//!   counters, not one.
//!
//! `Def::saga` ([`SagaWords`]) holds what it fills; the engine reads it in
//! `run::engine::program::saga`.

use super::{Def, Problem, Word, ability::Triggered};
use crate::dsl::{Cur, err};

/// What the Saga word fills in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SagaWords {
    /// `(index into Def::triggered, N)` of each chapter ability, in order.
    pub chapters: Vec<(usize, u8)>,
    /// `read-ahead` (CR 702.155a): the Saga chooses its lore count as it enters.
    pub read_ahead: bool,
}

/// The most a chapter number may be written (a Saga has few chapters).
const MAX_CHAPTER: u32 = 9;

fn chapter(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let n = c.uint("a chapter number")?;
    let Some(n) = u8::try_from(n)
        .ok()
        .filter(|_| (1..=MAX_CHAPTER).contains(&n))
    else {
        return err(line, format!("chapter {n}: 1 to {MAX_CHAPTER}"));
    };
    let does = c.string("op assembly")?;
    d.saga.chapters.push((d.triggered.len(), n));
    d.triggered.push(Triggered {
        on: "chapter".into(),
        this: 1,
        does,
        ..Triggered::default()
    });
    d.last = super::ability::Owner::Triggered(d.triggered.len() - 1);
    Ok(())
}

fn read_ahead(_: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    // CR 702.155c: a second instance changes nothing.
    d.saga.read_ahead = true;
    Ok(())
}

/// The Saga card-table words.
pub const WORDS: &[Word] = &[
    Word {
        name: "chapter",
        parse: chapter,
        help: "chapter N \"ASM\": chapter ability N, triggered when lore counters take the card from below N to N or more (CR 715.2b)",
    },
    Word {
        name: "read-ahead",
        parse: read_ahead,
        help: "read-ahead: as the Saga enters its controller chooses a chapter number and it enters with that many lore counters; that turn a chapter triggers only at exactly its number (CR 702.155a-b)",
    },
];

/// Trigger event words the Saga group adds: none (`chapter` is its own word;
/// the engine maps the row's `chapter` event in `program::saga::TRIGGERS`).
pub const TRIGGERS: &[&str] = &[];

/// The Saga words' check after the whole `def` line: a chapter belongs to a Saga.
pub(crate) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    let saga = d.statics.subtypes.iter().any(|s| s == "Saga");
    if !d.saga.chapters.is_empty() && !saga {
        return err(line, "chapter requires the Saga subtype (CR 715.1)");
    }
    if d.saga.read_ahead && (!saga || d.saga.chapters.is_empty()) {
        return err(
            line,
            "read-ahead requires a Saga with a chapter (CR 702.155a)",
        );
    }
    Ok(())
}
