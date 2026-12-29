//! `gx-compile::walk`: every effect of a body, the nested ones included.
//!
//! An `If`'s branches and a `May`'s steps hold effects of their own (CR
//! 608.2c, 608.2d), and a modal spell's modes will (CR 700.2a). A table
//! built from a body's effects (its token faces, its continuous effects,
//! its choice of mana types) reads them through [`all`], so a family that
//! adds a variant with nested effects adds one arm here and no recursion
//! at the scans.

use gx_ir::effect::{Effect, KeywordAct};

/// Every effect of `effects` and every effect nested in one, depth first
/// in routine order: an effect, then its nested effects (an `If`'s
/// `otherwise`, then its `then`: the fall-through arm is emitted first, CR
/// 608.2b), then the next. The order `routine::line` compiles them in, so
/// tables numbered by this walk match the routine's placeholders.
pub fn all(effects: &[Effect]) -> Vec<&Effect> {
    let mut out = Vec::with_capacity(effects.len());
    push(effects, &mut out);
    out
}

fn push<'a>(effects: &'a [Effect], out: &mut Vec<&'a Effect>) {
    for e in effects {
        out.push(e);
        match e {
            Effect::If {
                then, otherwise, ..
            } => {
                if crate::toggle::on("if-token-faces-then-first") {
                    push(then, out);
                    push(otherwise, out);
                } else {
                    push(otherwise, out);
                    push(then, out);
                }
            }
            Effect::May(steps)
            | Effect::MayBy(_, steps)
            | Effect::MayOnceEachTurn(steps)
            | Effect::GainControlThen(_, _, steps) => push(steps, out),
            Effect::ChooseOne(arms)
            | Effect::MayElse(arms)
            | Effect::MayCast(arms)
            | Effect::MayByElse(_, arms) => arms.iter().for_each(|a| push(a, out)),
            Effect::ChooseAmong(lists)
            | Effect::ChooseSubset(lists)
            | Effect::ChooseAmongBy(_, lists) => lists.iter().for_each(|a| push(a, out)),
            // The production a wrapper keeps (colour identity reads its symbols, CR 903.4).
            Effect::AddManaPersists(inner, _)
            | Effect::AddManaOnly(inner, _)
            | Effect::AddManaMarked(inner, _)
            | Effect::AddManaFor(_, inner) => push(std::slice::from_ref(&**inner), out),
            // A for-each-player instruction's body, run once per seat.
            Effect::ForEachPlayer(x) => push(&x.body, out),
            Effect::ForEachObject(x) => push(&x.body, out),
            Effect::Repeat(_, v) => push(v, out),
            Effect::TokensEnter(x) => push(std::slice::from_ref(&x.make), out),
            // What winning a clash does, or not winning it (CR 701.30d).
            Effect::KeywordAct(k) => {
                if let KeywordAct::Clash { won, lost, .. } = &**k {
                    push(won, out);
                    push(lost, out);
                }
            }
            // A modal spell's modes (CR 700.2a), in printed order.
            Effect::Modal(m) => {
                for (_, effects) in &m.modes {
                    push(effects, out);
                }
            }
            Effect::ModalPick(p) => {
                for (_, effects) in &p.modal.modes {
                    push(effects, out);
                }
            }
            Effect::ModalWeighted(p) => {
                for (_, effects) in &p.pick.modal.modes {
                    push(effects, out);
                }
            }
            _ => {}
        }
    }
}
