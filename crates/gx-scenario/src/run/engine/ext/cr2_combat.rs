//! `gx-scenario::run::engine::ext::cr2_combat`: the `combat` lane's expectations,
//! setup words and verbs on the engine. Seams stub: every word is unknown,
//! every setup refused and no verb answered.

use super::super::verbs::Answer;
use super::super::{Game, Layout, Observed, refused};
use gx_core::legal::{class, code};
use gx_prog::op::Opcode;
use crate::dsl::{Action, ExtFact};
use crate::run::Refusal;

/// `combat`'s expectation `f`, read from the game.
pub(in crate::run::engine) fn observe<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Observed {
    match f.word {
        // `DONE` is in the pending declaration's legal list (CR 508.1d).
        "done-offered" | "done-not-offered" => match g.listed(code(class::DONE, 0)) {
            Ok(has) if has == (f.word == "done-offered") => Observed::Holds,
            Ok(has) => Observed::Differs(format!("done offered {has}")),
            Err(e) => Observed::Broken(format!("{}: the engine failed while observing: {e}", f.word)),
        },
        _ => Observed::Unknown,
    }
}

/// `combat`'s setup word `f`, applied to the game.
pub(in crate::run::engine) fn setup<G: Layout>(_g: &mut Game<G>, f: &ExtFact) -> Result<(), Refusal> {
    Err(refused(format!("no combat setup word {:?} yet", f.word)))
}

/// The answers `combat` gives the verb `a`: `None` when it is not `combat`'s.
pub(in crate::run::engine) fn answers<G: Layout>(
    _g: &mut Game<G>,
    _a: &Action,
) -> Option<Result<Vec<Answer>, Refusal>> {
    None
}

/// An `op ... WORD` operand word the `combat` lane accepts (`may` is the first):
/// `None` when the word is not `combat`'s, so the engine refuses it as before.
pub(in crate::run::engine) fn op_word<G: Layout>(
    _g: &mut Game<G>,
    _code: Opcode,
    _word: &str,
) -> Option<Result<(), Refusal>> {
    None
}
