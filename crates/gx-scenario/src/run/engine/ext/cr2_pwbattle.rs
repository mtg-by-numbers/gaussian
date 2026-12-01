//! `gx-scenario::run::engine::ext::cr2_pwbattle`: the `pwbattle` lane's expectations,
//! setup words and verbs on the engine. `defense @b N` counts or sets
//! defense counters (CR 310.4c); no verb is answered.

use super::super::verbs::Answer;
use super::super::{Game, Layout, Observed, refused};
use gx_prog::op::Opcode;
use crate::dsl::{Action, Arg, Expect, ExtFact};
use gx_state::event::{Event, EventKind};
use crate::run::Refusal;

/// `pwbattle`'s expectation `f`, read from the game.
pub(in crate::run::engine) fn observe<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Observed {
    match (f.word, f.args.as_slice()) {
        ("defense", [Arg::Handle(h), Arg::Int(n)]) => {
            let Ok(n) = u32::try_from(*n) else {
                return Observed::Unknown;
            };
            kind(g);
            g.observe(&Expect::Counter(h.clone(), KIND.to_string(), n))
        }
        _ => Observed::Unknown,
    }
}

/// The counter kind a battle's defense is (CR 310.4c).
const KIND: &str = "defense";

/// Names the defense kind the checks read (`sba_cand::counter::DEFENSE`).
fn kind<G: Layout>(g: &mut Game<G>) {
    g.counters
        .insert(KIND.to_string(), gx_view::sba_cand::counter::DEFENSE);
}

/// `pwbattle`'s setup word `f`, applied to the game.
pub(in crate::run::engine) fn setup<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Result<(), Refusal> {
    match (f.word, f.args.as_slice()) {
        ("defense", [Arg::Handle(h), Arg::Int(n)]) => {
            kind(g);
            let obj = g.handle(h)?;
            let n = u32::try_from(*n).map_err(|_| refused("defense below 0"))?;
            if n > 0xFFFF {
                return Err(refused(format!("defense {n}: at most 65535")));
            }
            let c = u32::from(gx_view::sba_cand::counter::DEFENSE) | n << 8;
            let ev = Event::new(EventKind::AddCounters, 0)
                .with_a(obj.to_u32())
                .with_c(c);
            g.emit(ev).map(|_| ())
        }
        _ => Err(refused(format!("no pwbattle setup word {:?} yet", f.word))),
    }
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
