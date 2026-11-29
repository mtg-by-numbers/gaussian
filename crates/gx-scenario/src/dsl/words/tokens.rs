//! `gx-scenario::dsl::words::tokens`: the card-table word for token making
//! (docs/hld/16-scenarios.md, "Card table"; CR 111.1, 701.7a).
//!
//! `token N "NAME"` gives the spell the effect "create N tokens": each a
//! new object with the characteristics of the def named NAME, created by
//! the spell's controller, who owns and controls it (CR 111.2, 111.3).
//! `token x "NAME"` creates X of them (CR 107.3). Parsing is tooling: it
//! allocates.

use super::Word;
use crate::dsl::{Cur, Def, Problem, err};

/// A `token` word: how many (None: X) and the def each token is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenWords {
    /// How many; None for X.
    pub count: Option<u16>,
    /// The def whose characteristics each token has.
    pub name: String,
}

/// `token (N | x) "NAME"`, after the word `token`.
fn token_words(c: &mut Cur<'_>) -> Result<TokenWords, Problem> {
    let line = c.line;
    let count = if c.peek_word() == Some("x") {
        c.i += 1;
        None
    } else {
        let n = c.uint("a token count")?;
        match u16::try_from(n) {
            Ok(n @ 1..=16) => Some(n),
            _ => return err(line, "token count: 1 to 16, or x"),
        }
    };
    let name = c.string("the token's def name")?;
    Ok(TokenWords { count, name })
}

fn token(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.token = Some(token_words(c)?);
    Ok(())
}

/// The token word.
pub const WORDS: &[Word] = &[Word {
    name: "token",
    parse: token,
    help: "token N|x \"NAME\": create tokens of that def (CR 701.7a)",
}];
