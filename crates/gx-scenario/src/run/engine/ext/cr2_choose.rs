//! `gx-scenario::run::engine::ext::cr2_choose`: the `choose` lane's expectations,
//! setup words and verbs on the engine. Seams stub: every word is unknown,
//! every setup refused and no verb answered.

use super::super::verbs::Answer;
use super::super::{Game, Layout, Observed, refused};
use gx_prog::op::Opcode;
use crate::dsl::{Action, ExtFact};
use crate::run::Refusal;

/// `choose`'s expectation `f`, read from the game.
pub(in crate::run::engine) fn observe<G: Layout>(_g: &mut Game<G>, _f: &ExtFact) -> Observed {
    Observed::Unknown
}

/// `choose`'s setup word `f`, applied to the game.
pub(in crate::run::engine) fn setup<G: Layout>(_g: &mut Game<G>, f: &ExtFact) -> Result<(), Refusal> {
    Err(refused(format!("no choose setup word {:?} yet", f.word)))
}

/// The answers `choose` gives the verb `a`: `None` when it is not `choose`'s.
pub(in crate::run::engine) fn answers<G: Layout>(
    _g: &mut Game<G>,
    _a: &Action,
) -> Option<Result<Vec<Answer>, Refusal>> {
    None
}

/// An `op ... WORD` operand word the `choose` lane accepts (`may` is the first):
/// `None` when the word is not `choose`'s, so the engine refuses it as before.
pub(in crate::run::engine) fn op_word<G: Layout>(
    _g: &mut Game<G>,
    code: Opcode,
    word: &str,
) -> Option<Result<(), Refusal>> {
    // `op DRAW p1 1 may` (CR 121.3, 608.2d): the op waits at `CHOOSE_MAY`.
    (word == "may" && code == Opcode::Draw).then_some(Ok(()))
}
