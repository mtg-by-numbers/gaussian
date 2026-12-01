//! `gx-scenario::run::engine::ext::cr2_layouts`: the `layouts` lane's expectations,
//! setup words and verbs on the engine. Seams stub: every word is unknown,
//! every setup refused and no verb answered.

use super::super::verbs::Answer;
use super::super::{Game, Layout, Observed, refused};
use gx_prog::op::Opcode;
use crate::dsl::{Action, ExtFact};
use crate::run::Refusal;

/// `layouts`'s expectation `f`, read from the game.
pub(in crate::run::engine) fn observe<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Observed {
    use crate::dsl::Arg;
    match (f.word, f.args.as_slice()) {
        ("mana-value", [Arg::Handle(h), Arg::Int(want)]) => {
            let Some(si) = g.follow(h) else {
                return Observed::Differs("the card is in no zone".into());
            };
            match mana_value(g, si) {
                Some(got) if i64::from(got) == *want => Observed::Holds,
                Some(got) => Observed::Differs(format!("{got}")),
                None => Observed::Broken("mana-value: chars failed".into()),
            }
        }
        ("stats", [Arg::Handle(h), Arg::Int(p), Arg::Int(t)]) => {
            let Some(si) = g.follow(h) else {
                return Observed::Differs("the card is in no zone".into());
            };
            match g.pt(si) {
                Some((gp, gt)) if i64::from(gp) == *p && i64::from(gt) == *t => Observed::Holds,
                Some((gp, gt)) => Observed::Differs(format!("{gp}/{gt}")),
                None => Observed::Broken("stats: chars failed".into()),
            }
        }
        _ => Observed::Unknown,
    }
}

/// `layouts`'s setup word `f`, applied to the game.
pub(in crate::run::engine) fn setup<G: Layout>(_g: &mut Game<G>, f: &ExtFact) -> Result<(), Refusal> {
    Err(refused(format!("no layouts setup word {:?} yet", f.word)))
}

/// The answers `layouts` gives the verb `a`: `None` when it is not `layouts`'s.
pub(in crate::run::engine) fn answers<G: Layout>(
    _g: &mut Game<G>,
    _a: &Action,
) -> Option<Result<Vec<Answer>, Refusal>> {
    None
}

/// An `op ... WORD` operand word the `layouts` lane accepts (`may` is the first):
/// `None` when the word is not `layouts`'s, so the engine refuses it as before.
pub(in crate::run::engine) fn op_word<G: Layout>(
    _g: &mut Game<G>,
    _code: Opcode,
    _word: &str,
) -> Option<Result<(), Refusal>> {
    None
}

/// The mana value the `chars` view gives slot `si` (CR 202.3).
fn mana_value<G: Layout>(g: &mut Game<G>, si: usize) -> Option<u8> {
    use gx_view::derive::Buffer;
    gx_view::chars::pull(&*g.g, &mut *g.d, &g.prog, &mut *g.walk).ok()?;
    gx_view::chars::get(&g.d.view(), si).map(|e| e.mana_value)
}
