//! `gx-scenario::run::engine::ext::cr2_pwbattle`: the `pwbattle` lane's
//! expectations, setup words and verbs on the engine. Seams stub: every word is
//! unknown, every setup refused and no verb answered.

use super::super::verbs::Answer;
use super::super::{Game, Layout, Observed, refused};
use crate::dsl::{Action, ExtFact};
use crate::run::Refusal;
use gx_prog::op::Opcode;

/// `pwbattle`'s expectation `f`, read from the game.
pub(in crate::run::engine) fn observe<G: Layout>(_g: &mut Game<G>, _f: &ExtFact) -> Observed {
    Observed::Unknown
}

/// `pwbattle`'s setup word `f`, applied to the game.
pub(in crate::run::engine) fn setup<G: Layout>(
    _g: &mut Game<G>,
    f: &ExtFact,
) -> Result<(), Refusal> {
    Err(refused(format!("no pwbattle setup word {:?} yet", f.word)))
}

/// The answers `pwbattle` gives the verb `a`: `None` when it is not `pwbattle`'s.
pub(in crate::run::engine) fn answers<G: Layout>(
    _g: &mut Game<G>,
    _a: &Action,
) -> Option<Result<Vec<Answer>, Refusal>> {
    None
}

/// An `op ... WORD` operand word the `pwbattle` lane accepts (`may` is the first):
/// `None` when the word is not `pwbattle`'s, so the engine refuses it as before.
pub(in crate::run::engine) fn op_word<G: Layout>(
    _g: &mut Game<G>,
    _code: Opcode,
    _word: &str,
) -> Option<Result<(), Refusal>> {
    None
}
