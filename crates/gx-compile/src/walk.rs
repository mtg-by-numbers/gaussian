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

/// The effect immediately following the first effect matching `pred` inside the
/// same instruction slice of `effects` (or any nested slice).
pub fn next_after<'a>(effects: &'a [Effect], pred: &dyn Fn(&Effect) -> bool) -> Option<&'a Effect> {
    for (i, e) in effects.iter().enumerate() {
        if pred(e) {
            return effects.get(i + 1);
        }
        let mut found = None;
        children(e, &mut |sub| {
            if found.is_none() {
                found = next_after(sub, pred);
            }
        });
        if found.is_some() {
            return found;
        }
    }
    None
}

fn push<'a>(effects: &'a [Effect], out: &mut Vec<&'a Effect>) {
    for e in effects {
        out.push(e);
        children(e, &mut |sub| push(sub, out));
    }
}

fn children<'a>(e: &'a Effect, f: &mut impl FnMut(&'a [Effect])) {
    match e {
        Effect::If {
            then, otherwise, ..
        } => {
            if crate::toggle::on("if-token-faces-then-first") {
                f(then);
                f(otherwise);
            } else {
                f(otherwise);
                f(then);
            }
        }
        Effect::May(steps)
        | Effect::MayBy(_, steps)
        | Effect::MayOnceEachTurn(steps)
        | Effect::GainControlThen(_, _, steps) => f(steps),
        Effect::ChooseOne(arms)
        | Effect::MayElse(arms)
        | Effect::MayCast(arms)
        | Effect::MayByElse(_, arms) => arms.iter().for_each(|a| f(a)),
        Effect::ChooseAmong(lists)
        | Effect::ChooseSubset(lists)
        | Effect::ChooseAmongBy(_, lists) => lists.iter().for_each(|a| f(a)),
        // The production a wrapper keeps (colour identity reads its symbols, CR 903.4).
        Effect::AddManaPersists(inner, _)
        | Effect::AddManaOnly(inner, _)
        | Effect::AddManaMarked(inner, _)
        | Effect::AddManaFor(_, inner) => f(std::slice::from_ref(&**inner)),
        // A for-each-player instruction's body, run once per seat.
        Effect::ForEachPlayer(x) => f(&x.body),
        Effect::ForEachObject(x) => f(&x.body),
        Effect::Repeat(_, v) => f(v),
        Effect::TokensEnter(x) => f(std::slice::from_ref(&x.make)),
        // What winning a clash does, or not winning it (CR 701.30d).
        Effect::KeywordAct(k) => {
            if let KeywordAct::Clash { won, lost, .. } = &**k {
                f(won);
                f(lost);
            }
        }
        // A modal spell's modes (CR 700.2a), in printed order.
        Effect::Modal(m) => {
            for (_, effects) in &m.modes {
                f(effects);
            }
        }
        Effect::ModalPick(p) => {
            for (_, effects) in &p.modal.modes {
                f(effects);
            }
        }
        Effect::ModalWeighted(p) => {
            for (_, effects) in &p.pick.modal.modes {
                f(effects);
            }
        }
        _ => {}
    }
}
