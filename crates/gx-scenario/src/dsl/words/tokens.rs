//! `gx-scenario::dsl::words::tokens`: the card-table word for token making
//! (docs/hld/16-scenarios.md, "Card table"; CR 111.1, 701.7a).
//!
//! `token N "NAME"` gives the spell the effect "create N tokens": each a
//! new object with the characteristics of the def named NAME, created by
//! the spell's controller, who owns and controls it (CR 111.2, 111.3).
//! `token x "NAME"` creates X of them (CR 107.3). `token own "NAME"` only
//! binds the def as a token face and writes no routine: the spell's `does`
//! text creates the token itself, such as with `CREATE_TOKEN_SIZED` (CR 111.3).
//! Parsing is tooling: it allocates.

use super::Word;
use crate::dsl::{Cur, Def, Problem, err};

/// A `token` word: how many (None: X), the def each token is, and whether it
/// enters attached to the spell's target creature (CR 303.4f, 111.10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenWords {
    /// How many; None for X.
    pub count: Option<u16>,
    /// The def whose characteristics each token has.
    pub name: String,
    /// `attached`: target one creature and attach each created token to it.
    pub attached: bool,
    /// `own`: the face is bound and the spell's own text makes the token.
    pub own: bool,
}

/// `token (N | x) "NAME" [attached]`, after the word `token`.
fn token_words(c: &mut Cur<'_>) -> Result<TokenWords, Problem> {
    let line = c.line;
    let own = c.peek_word() == Some("own");
    let count = if own {
        c.i += 1;
        Some(0)
    } else if c.peek_word() == Some("x") {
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
    let attached = if c.peek_word() == Some("attached") {
        c.i += 1;
        true
    } else {
        false
    };
    Ok(TokenWords {
        count,
        name,
        attached,
        own,
    })
}

fn token(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let tw = token_words(c)?;
    if tw.attached {
        if !d.targets.is_empty() {
            return err(line, "token ... attached: the spell has no other target");
        }
        d.targets.push(crate::dsl::TargetKind::Creature);
    }
    d.token = Some(tw);
    Ok(())
}

/// The token word.
pub const WORDS: &[Word] = &[Word {
    name: "token",
    parse: token,
    help: "token N|x|own \"NAME\" [attached]: create tokens of that def (CR 701.7a); own only binds the face",
}];
