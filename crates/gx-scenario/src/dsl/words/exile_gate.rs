//! `gx-scenario::dsl::words::exile_gate`: an activation restriction that
//! counts the cards in exile its activator owns (CR 602.5b, 406.1, 108.3).
//!
//! - `activate-only-if-exiled N`: the last activated ability only while its
//!   controller owns N or more cards in exile; never paid. It is the leg
//!   `gx-compile` lowers that condition to (`leg::CARDS_IN` with
//!   `spell_legs::IN_EXILE`, any filter). Parsing is tooling: it allocates.

use super::ability::{FilterWords, LegWord, Owner};
use super::{Def, Problem, Word};
use crate::dsl::{Cur, err};

/// `N` after `activate-only-if-exiled`.
fn exiled(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    use gx_prog::spell::leg;
    use gx_prog::spell_legs;
    let line = c.line;
    // The count shares the leg's `n` with its bits: the low byte.
    let n = u16::try_from(c.uint("a card count")?)
        .ok()
        .filter(|n| (1..=0xFF).contains(n))
        .ok_or_else(|| Problem {
            line,
            msg: "activate-only-if-exiled: a count of 1 to 255".into(),
        })?;
    let Owner::Activated(i) = d.last else {
        return err(line, "activate-only-if-exiled follows an activated ability");
    };
    if let Some(a) = d.activated.get_mut(i) {
        a.costs.push(LegWord::RequiresControl(
            leg::CARDS_IN | spell_legs::IN_EXILE | n,
            FilterWords::default(),
        ));
    }
    Ok(())
}

/// The group's words.
pub const WORDS: &[Word] = &[Word {
    name: "activate-only-if-exiled",
    parse: exiled,
    help: "activate-only-if-exiled N: the last activated ability only while you own N or more cards in exile (CR 602.5b, 406.1)",
}];
