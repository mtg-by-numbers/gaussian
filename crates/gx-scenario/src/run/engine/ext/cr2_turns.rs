//! `gx-scenario::run::engine::ext::cr2_turns`: the `turns` lane's expectations,
//! setup words and verbs on the engine: `turn-choices` writes and reads the
//! `Turn` frame's real-choice count (CR 733.3); no verb is answered.

use super::super::verbs::Answer;
use super::super::{Game, Layout, Observed, refused};
use gx_prog::op::Opcode;
use crate::dsl::{Action, Arg, ExtFact};
use gx_state::store::d04_control_stack::{FrameGame, FrameTurn};
use crate::run::Refusal;

/// `turns`'s expectation `f`, read from the game.
pub(in crate::run::engine) fn observe<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Observed {
    let ("turn-choices", [Arg::Int(want)]) = (f.word, f.args.as_slice()) else {
        return Observed::Unknown;
    };
    let at = FrameGame::SIZE + core::mem::offset_of!(FrameTurn, choices);
    let r = g.g.regions();
    let Some(b) = r.frames.get(at..at + 2) else {
        return Observed::Differs("no Turn frame yet".into());
    };
    let n = i64::from(u16::from_le_bytes([b[0], b[1]]));
    if n == *want {
        Observed::Holds
    } else {
        Observed::Differs(format!("{n} real choices"))
    }
}

/// `turns`'s setup word `f`, applied to the game.
pub(in crate::run::engine) fn setup<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Result<(), Refusal> {
    match (f.word, f.args.as_slice()) {
        ("turn-choices", [Arg::Int(n)]) => {
            g.initial.1 = u16::try_from(*n).map_err(|_| refused("a count is below 65536"))?;
            Ok(())
        }
        _ => Err(refused(format!("no turns setup word {:?} yet", f.word))),
    }
}

/// The answers `turns` gives the verb `a`: `None` when it is not `turns`'s.
pub(in crate::run::engine) fn answers<G: Layout>(
    _g: &mut Game<G>,
    _a: &Action,
) -> Option<Result<Vec<Answer>, Refusal>> {
    None
}

/// An `op ... WORD` operand word the `turns` lane accepts (`may` is the first):
/// `None` when the word is not `turns`'s, so the engine refuses it as before.
pub(in crate::run::engine) fn op_word<G: Layout>(
    _g: &mut Game<G>,
    _code: Opcode,
    _word: &str,
) -> Option<Result<(), Refusal>> {
    None
}
