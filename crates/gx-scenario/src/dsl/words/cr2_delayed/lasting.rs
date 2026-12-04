//! `lasting WHEN pump +P/+T|x`: a continuous effect an ability or spell makes on
//! its first target with a duration that outlasts the turn (CR 611.2b).
//! WHEN is `next-turn` (until its controller's next turn begins) or
//! `while-here` (for as long as the ability's source stays on the battlefield)
//! or `indefinite` (no stated end, CR 611.2a).
//! The word belongs to the last `activated` word, or to the spell when none
//! came. The engine writes the `ADD_EFFECT` routine and its layer part
//! (`run::engine::program::cr2_delayed::lasting`).

use super::super::statics::{SubOp, pump};
use super::{Def, Problem, Word};
use crate::dsl::{Cur, Owner, err};

/// How long a `lasting` effect lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Until {
    /// Until its controller's next turn begins (CR 611.2b).
    NextTurn,
    /// For as long as the source stays on the battlefield (CR 611.2b).
    WhileHere,
    /// No stated end: it lasts as long as the game does (CR 611.2a).
    Indefinite,
}

/// One `lasting` word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lasting {
    /// The routine that makes the effect.
    pub owner: Owner,
    /// Its duration.
    pub until: Until,
    /// The power and toughness it adds.
    pub pump: (i16, i16),
    /// `pump x`: it adds the power of the second target, read once as the
    /// effect is made (CR 611.2d).
    pub x: bool,
}

fn lasting(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let until = match c.word("next-turn, while-here or indefinite")? {
        "next-turn" => Until::NextTurn,
        "while-here" => Until::WhileHere,
        "indefinite" => Until::Indefinite,
        w => return err(line, format!("lasting {w:?}")),
    };
    if c.word("pump")? != "pump" {
        return err(line, "lasting WHEN pump +P/+T");
    }
    let w = c.word("+P/+T or x")?;
    let (x, (p, t)) = if w == "x" {
        (true, (0, 0))
    } else {
        let SubOp::Pump(p, t) = pump(line, w)? else {
            return err(line, "lasting pump +P/+T");
        };
        (false, (p, t))
    };
    let owner = d.last;
    d.cr2_delayed.lasting.push(Lasting {
        owner,
        until,
        pump: (p, t),
        x,
    });
    Ok(())
}

/// The `lasting` word.
pub(super) const WORD: Word = Word {
    name: "lasting",
    parse: lasting,
    help: "lasting next-turn|while-here|indefinite pump +P/+T|x: an effect on the first target that lasts past the turn (CR 611.2b)",
};
