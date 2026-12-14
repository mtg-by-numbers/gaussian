//! `gx-scenario::run::engine::ext::cr2_queries`: the `queries` lane's expectations,
//! setup words and verbs on the engine: `known` and `not-known` read a slot's
//! `known` seat mask (CR 701.20); every setup is refused and no verb answered.

use super::super::verbs::Answer;
use super::super::{Game, Layout, Observed, refused};
use gx_prog::op::Opcode;
use crate::dsl::{Action, Arg, ExtFact};
use crate::run::Refusal;

/// `queries`'s expectation `f`, read from the game.
pub(in crate::run::engine) fn observe<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Observed {
    match (f.word, f.args.as_slice()) {
        ("known" | "not-known", [Arg::Handle(h), Arg::Seat(s)]) => {
            match g.live_slot(h).or_else(|| g.follow(h)) {
                None => Observed::Differs("no live object".into()),
                Some(si) => {
                    let mask = g.g.regions().slots[si].known;
                    let knows = mask & (1 << s.0) != 0;
                    if knows == (f.word == "known") {
                        Observed::Holds
                    } else {
                        Observed::Differs(format!("known mask {mask:#06b}"))
                    }
                }
            }
        }
        ("count-named", [Arg::Seat(s), Arg::Word(z), Arg::Name(n), Arg::Int(v)]) => {
            let Some(z) = crate::dsl::Zone::parse(z) else {
                return Observed::Unknown;
            };
            let Some(id) = g.prog.name_id(n) else {
                return Observed::Differs(format!("no def named {n:?}"));
            };
            match g.counted(s.0, z, Some(id)) {
                Ok(c) if i64::try_from(c) == Ok(*v) => Observed::Holds,
                Ok(c) => Observed::Differs(format!("count {c}")),
                Err(o) => o,
            }
        }
        _ => Observed::Unknown,
    }
}

/// `queries`'s setup word `f`, applied to the game.
pub(in crate::run::engine) fn setup<G: Layout>(_g: &mut Game<G>, f: &ExtFact) -> Result<(), Refusal> {
    Err(refused(format!("no queries setup word {:?} yet", f.word)))
}

/// The answers `queries` gives the verb `a`: `None` when it is not `queries`'s.
pub(in crate::run::engine) fn answers<G: Layout>(
    _g: &mut Game<G>,
    _a: &Action,
) -> Option<Result<Vec<Answer>, Refusal>> {
    None
}

/// An `op ... WORD` operand word the `queries` lane accepts (`may` is the first):
/// `None` when the word is not `queries`'s, so the engine refuses it as before.
pub(in crate::run::engine) fn op_word<G: Layout>(
    _g: &mut Game<G>,
    _code: Opcode,
    _word: &str,
) -> Option<Result<(), Refusal>> {
    None
}
