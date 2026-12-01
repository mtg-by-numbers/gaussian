//! `gx-scenario::run::engine::ext::cr2_delayed`: the `delayed` lane's expectations,
//! setup words and verbs on the engine. The `order N` verb answers a
//! `TriggerOrder` decision (CR 603.3b): the seat places its pending trigger
//! in row `N` of the pending area next. No expectation or setup word yet.

use super::super::verbs::{Answer, Kind};
use super::super::{Game, Layout, Observed, refused};
use crate::dsl::{Action, Arg, ExtFact, Verb};
use crate::run::Refusal;
use gx_core::legal::{class, code};
use gx_prog::op::Opcode;

/// `delayed`'s expectation `f`, read from the game.
pub(in crate::run::engine) fn observe<G: Layout>(_g: &mut Game<G>, _f: &ExtFact) -> Observed {
    Observed::Unknown
}

/// `delayed`'s setup word `f`, applied to the game.
pub(in crate::run::engine) fn setup<G: Layout>(_g: &mut Game<G>, f: &ExtFact) -> Result<(), Refusal> {
    Err(refused(format!("no delayed setup word {:?} yet", f.word)))
}

/// The answers `delayed` gives the verb `a`: `None` when it is not `delayed`'s.
pub(in crate::run::engine) fn answers<G: Layout>(
    _g: &mut Game<G>,
    a: &Action,
) -> Option<Result<Vec<Answer>, Refusal>> {
    if a.verb != Verb::Order {
        return None;
    }
    Some(match a.args.as_slice() {
        [Arg::Int(row)] => u32::try_from(*row)
            .map(|row| {
                vec![Answer {
                    want: code(class::ORDER, row),
                    alt: None,
                    kind: Kind::Verb,
                }]
            })
            .map_err(|_| refused(format!("order {row}: a pending row"))),
        other => Err(refused(format!("order {other:?}: order ROW"))),
    })
}

/// An `op ... WORD` operand word the `delayed` lane accepts (`may` is the first):
/// `None` when the word is not `delayed`'s, so the engine refuses it as before.
pub(in crate::run::engine) fn op_word<G: Layout>(
    _g: &mut Game<G>,
    _code: Opcode,
    _word: &str,
) -> Option<Result<(), Refusal>> {
    None
}
