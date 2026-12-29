//! `gx-scenario::dsl::ext::cr2_layers`: the `layers` lane's expectation words:
//! `colour @h C...` (exactly these colours), `colourless @h`, `has-type @h TYPE`,
//! `not-type @h TYPE`, `has-keyword @h KEYWORD`, `not-keyword @h KEYWORD` and
//! `same-name @a @b`, `not-same-name @a @b`, `stickers @h N` and `name-words @h N`, read from the object after the layer walk (CR 105.2,
//! 205.1, 613.1, 707.2).

use super::ExtWord;
use crate::dsl::{Arg, Cur, Problem, TYPES, err};

fn colour(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let mut out = vec![Arg::Handle(c.handle()?)];
    while let Some(w) = c.peek_word() {
        if !["W", "U", "B", "R", "G"].contains(&w) {
            break;
        }
        c.i += 1;
        out.push(Arg::Word(w.to_string()));
    }
    if out.len() < 2 {
        return err(c.line, "colour: at least one of W U B R G");
    }
    Ok(out)
}

fn handle(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![Arg::Handle(c.handle()?)])
}

fn type_(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let h = c.handle()?;
    let w = c.word("a card type")?;
    if !TYPES.contains(&w) {
        return err(c.line, format!("not a card type: {w:?}"));
    }
    Ok(vec![Arg::Handle(h), Arg::Word(w.to_string())])
}

fn counted(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let h = Arg::Handle(c.handle()?);
    Ok(vec![h, Arg::Int(c.uint("a number")?.into())])
}

fn two_handles(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![Arg::Handle(c.handle()?), Arg::Handle(c.handle()?)])
}

fn keyword(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let h = c.handle()?;
    let w = c.word("a keyword name (first-strike)")?;
    if crate::dsl::words::face::keyword(w).is_none() {
        return err(c.line, format!("not a keyword: {w:?}"));
    }
    Ok(vec![Arg::Handle(h), Arg::Word(w.to_string())])
}

/// Expectation words of the `layers` lane.
pub(super) const EXPECTS: &[ExtWord] = &[
    ExtWord {
        name: "colour",
        parse: colour,
        help: "colour @h C...: exactly these colours (CR 105.2)",
    },
    ExtWord {
        name: "colourless",
        parse: handle,
        help: "colourless @h: no colour (CR 105.2c)",
    },
    ExtWord {
        name: "has-type",
        parse: type_,
        help: "has-type @h TYPE: the card type (CR 205.1)",
    },
    ExtWord {
        name: "not-type",
        parse: type_,
        help: "not-type @h TYPE: not the card type (CR 205.1)",
    },
    ExtWord {
        name: "has-keyword",
        parse: keyword,
        help: "has-keyword @h KEYWORD: after layer 6 (CR 613.1f)",
    },
    ExtWord {
        name: "not-keyword",
        parse: keyword,
        help: "not-keyword @h KEYWORD: after layer 6 (CR 613.1f)",
    },
    ExtWord {
        name: "same-name",
        parse: two_handles,
        help: "same-name @a @b: the same name id after layer 1 (CR 707.2)",
    },
    ExtWord {
        name: "not-same-name",
        parse: two_handles,
        help: "not-same-name @a @b: other names after layer 3 (CR 123.6b, 613.1c)",
    },
    ExtWord {
        name: "stickers",
        parse: counted,
        help: "stickers @h N: N stickers are on it (CR 123.4)",
    },
    ExtWord {
        name: "name-words",
        parse: counted,
        help: "name-words @h N: its name has N words, in a game with sticker sheets (CR 123.6a)",
    },
];

/// Setup words of the `layers` lane.
pub(super) const SETUPS: &[ExtWord] = &[];
