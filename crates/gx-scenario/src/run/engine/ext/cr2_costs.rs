//! `gx-scenario::run::engine::ext::cr2_costs`: the `costs` lane's expectations,
//! setup words and verbs on the engine. Seams stub: every word is unknown,
//! every setup refused and no verb answered.

use super::super::verbs::Answer;
use super::super::{Game, Layout, Observed, refused};
use gx_prog::op::Opcode;
use crate::dsl::{Action, Arg, ExtFact};
use crate::run::Refusal;

/// `costs`'s expectation `f`, read from the game.
pub(in crate::run::engine) fn observe<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Observed {
    match (f.word, f.args.as_slice()) {
        ("mana-value", [Arg::Handle(h), Arg::Int(want)]) => mana_value(g, h, *want),
        _ => Observed::Unknown,
    }
}

/// The mana value `chars` gives the card wherever it is now (CR 202.3).
fn mana_value<G: Layout>(g: &mut Game<G>, h: &str, want: i64) -> Observed {
    use gx_view::derive::Buffer;
    let Some(si) = g.follow(h) else {
        return Observed::Differs("the card is in no zone".into());
    };
    if gx_view::chars::pull(&*g.g, &mut *g.d, &g.prog, &mut *g.walk).is_err() {
        return Observed::Broken("mana value: chars failed".into());
    }
    let v = g.d.view();
    match gx_view::chars::get(&v, si) {
        Some(e) if i64::from(e.mana_value) == want => Observed::Holds,
        Some(e) => Observed::Differs(format!("mana value {}", e.mana_value)),
        None => Observed::Broken("mana value: no chars entry".into()),
    }
}

/// `costs`'s setup word `f`, applied to the game.
pub(in crate::run::engine) fn setup<G: Layout>(_g: &mut Game<G>, f: &ExtFact) -> Result<(), Refusal> {
    Err(refused(format!("no costs setup word {:?} yet", f.word)))
}

/// The answers `costs` gives the verb `a`: `None` when it is not `costs`'s.
pub(in crate::run::engine) fn answers<G: Layout>(
    _g: &mut Game<G>,
    _a: &Action,
) -> Option<Result<Vec<Answer>, Refusal>> {
    None
}

/// An `op ... WORD` operand word the `costs` lane accepts (`may` is the first):
/// `None` when the word is not `costs`'s, so the engine refuses it as before.
pub(in crate::run::engine) fn op_word<G: Layout>(
    _g: &mut Game<G>,
    _code: Opcode,
    _word: &str,
) -> Option<Result<(), Refusal>> {
    None
}
