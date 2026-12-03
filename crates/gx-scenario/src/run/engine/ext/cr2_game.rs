//! `gx-scenario::run::engine::ext::cr2_game`: the `game` lane's expectations,
//! setup words and verbs on the engine. Seams stub: every word is unknown,
//! every setup refused and no verb answered.

use super::super::verbs::Answer;
use super::super::{Game, Layout, Observed, refused};
use gx_prog::op::Opcode;
use crate::dsl::{Action, Arg, ExtFact};
use crate::run::Refusal;

/// `game`'s expectation `f`, read from the game.
pub(in crate::run::engine) fn observe<G: Layout>(_g: &mut Game<G>, _f: &ExtFact) -> Observed {
    Observed::Unknown
}

/// `game`'s setup word `f`, applied to the game.
pub(in crate::run::engine) fn setup<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Result<(), Refusal> {
    match (f.word, f.args.as_slice()) {
        ("shield", [Arg::Seat(s), amount, rest @ ..]) => {
            let amount = match amount {
                Arg::Int(n) => Some(u32::try_from(*n).map_err(|_| refused("a shield amount is below 65535"))?),
                _ => None,
            };
            g.add_shield(s.0, amount, !rest.is_empty())
        }
        ("regen", [Arg::Handle(h)]) => {
            let obj = g.handle(h)?;
            g.add_regen_shield(obj)
        }
        _ => Err(refused(format!("no game setup word {:?} yet", f.word))),
    }
}

/// The answers `game` gives the verb `a`: `None` when it is not `game`'s.
pub(in crate::run::engine) fn answers<G: Layout>(
    _g: &mut Game<G>,
    _a: &Action,
) -> Option<Result<Vec<Answer>, Refusal>> {
    None
}

/// An `op ... WORD` operand word the `game` lane accepts (`may` is the first):
/// `None` when the word is not `game`'s, so the engine refuses it as before.
pub(in crate::run::engine) fn op_word<G: Layout>(
    _g: &mut Game<G>,
    _code: Opcode,
    _word: &str,
) -> Option<Result<(), Refusal>> {
    None
}
