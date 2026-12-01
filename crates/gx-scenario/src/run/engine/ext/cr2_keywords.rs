//! `gx-scenario::run::engine::ext::cr2_keywords`: the `keywords` lane's expectations,
//! setup words and verbs on the engine. Seams stub: every word is unknown,
//! every setup refused and no verb answered.

use super::super::verbs::Answer;
use super::super::{Game, Layout, Observed, refused};
use gx_prog::op::Opcode;
use crate::dsl::{Action, ExtFact};
use crate::run::Refusal;

/// `keywords`'s expectation `f`, read from the game.
pub(in crate::run::engine) fn observe<G: Layout>(_g: &mut Game<G>, _f: &ExtFact) -> Observed {
    Observed::Unknown
}

/// `keywords`'s setup word `f`, applied to the game.
pub(in crate::run::engine) fn setup<G: Layout>(_g: &mut Game<G>, f: &ExtFact) -> Result<(), Refusal> {
    Err(refused(format!("no keywords setup word {:?} yet", f.word)))
}

/// The answers `keywords` gives the verb `a`: `None` when it is not `keywords`'s.
pub(in crate::run::engine) fn answers<G: Layout>(
    _g: &mut Game<G>,
    _a: &Action,
) -> Option<Result<Vec<Answer>, Refusal>> {
    None
}

/// An `op ... WORD` operand word the `keywords` lane accepts (`may` is the first):
/// `None` when the word is not `keywords`'s, so the engine refuses it as before.
pub(in crate::run::engine) fn op_word<G: Layout>(
    _g: &mut Game<G>,
    _code: Opcode,
    _word: &str,
) -> Option<Result<(), Refusal>> {
    None
}
