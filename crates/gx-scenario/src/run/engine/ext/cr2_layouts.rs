//! `gx-scenario::run::engine::ext::cr2_layouts`: the `layouts` lane's expectations,
//! setup words and verbs on the engine. Seams stub: every word is unknown,
//! every setup refused and no verb answered.

use super::super::verbs::Answer;
use super::super::{Game, Layout, Observed, refused};
use crate::dsl::Verb;
use crate::dsl::{Action, Arg, ExtFact};
use crate::run::Refusal;
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr2_layouts::M;
use gx_core::legal::{class, code};
use gx_prog::op::Opcode;
use gx_state::zone::status;
use gx_view::ce::part::Program;

/// `layouts`'s expectation `f`, read from the game.
pub(in crate::run::engine) fn observe<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Observed {
    match (f.word, f.args.as_slice()) {
        ("card-stats", [Arg::Handle(h), Arg::Int(p), Arg::Int(t)]) => {
            let Some(si) = g.follow(h) else {
                return Observed::Differs("the card is in no zone".into());
            };
            match g.pt(si) {
                Some((gp, gt)) if i64::from(gp) == *p && i64::from(gt) == *t => Observed::Holds,
                Some((gp, gt)) => Observed::Differs(format!("{gp}/{gt}")),
                None => Observed::Broken("card-stats: chars failed".into()),
            }
        }
        ("back-face-up" | "front-face-up", [Arg::Handle(h)]) => match g.follow(h) {
            None => Observed::Differs("no object".into()),
            Some(si) => {
                use gx_view::ce::part::{Program, layout};
                let s = g.g.regions().slots[si];
                // CR 712.9, 712.10: a modal double-faced card played or cast
                // back face up has `face == 1` without `TRANSFORMED`.
                let modal = g.prog.layout(s.card) == layout::MODAL;
                let back = s.face != 0 && (modal || s.status & status::TRANSFORMED != 0);
                if back == (f.word == "back-face-up") {
                    Observed::Holds
                } else {
                    Observed::Differs(format!("face {} status {:#x}", s.face, s.status))
                }
            }
        },
        (
            "castable-face" | "not-castable-face",
            [Arg::Handle(h), Arg::Int(face), Arg::Int(mode)],
        ) => {
            let Some(si) = g.follow(h) else {
                return Observed::Differs("the card is in no zone".into());
            };
            let want = f.word == "castable-face";
            let action = code(
                class::CAST,
                gx_core::control::cast::operand(si as u16, *face as u8, *mode as u8),
            );
            let (fa, mo) = (*face as u8, *mode as u8);
            let wrong = crate::run::engine::mutant::aftermath::hand_lists(g, si, fa, mo)
                || crate::run::engine::mutant::fuse::lists_anywhere(g, si, fa, mo);
            match g.listed(action).map(|l| l || wrong) {
                Ok(l) if l == want => Observed::Holds,
                Ok(l) => Observed::Differs(format!("castable {l}")),
                Err(e) => Observed::Broken(format!(
                    "{}: the engine failed while observing: {e}",
                    f.word
                )),
            }
        }
        ("name-choices", [Arg::Int(want)]) => match g.name_choice_pending() {
            Ok(Some(dec)) if i64::from(dec.count) == *want => Observed::Holds,
            Ok(Some(dec)) => Observed::Differs(format!("{} name choices", dec.count)),
            Ok(None) => Observed::Differs("not a name choice".into()),
            Err(e) => Observed::Broken(format!(
                "name-choices: the engine failed while observing: {e}"
            )),
        },
        _ => Observed::Unknown,
    }
}

/// `layouts`'s setup word `f`, applied to the game.
pub(in crate::run::engine) fn setup<G: Layout>(_g: &mut Game<G>, f: &ExtFact) -> Result<(), Refusal> {
    Err(refused(format!("no layouts setup word {:?} yet", f.word)))
}

/// The answers `layouts` gives the verb `a`: `None` when it is not `layouts`'s.
pub(in crate::run::engine) fn answers<G: Layout>(
    g: &mut Game<G>,
    a: &Action,
) -> Option<Result<Vec<Answer>, Refusal>> {
    if g.mutation != Mutation::Cr2Layouts(M::FaceDownCostsPrinted) || a.verb != Verb::Cast {
        return None;
    }
    // The wrong engine prices a face-down cast at the card's own mana cost
    // (CR 702.37b): a pool short of that lists no such cast, so nothing is cast.
    let face_down = a.args.windows(2).any(|w| {
        matches!((&w[0], &w[1]), (Arg::Word(k), Arg::Word(v)) if k == "as" && v == "face-down")
    });
    let Some(Arg::Handle(h)) = a.args.first().filter(|_| face_down) else {
        return None;
    };
    let card = match g.slot_of(h) {
        Ok(si) => g.g.regions().slots.get(si as usize).map(|s| s.card),
        Err(e) => return Some(Err(e)),
    };
    let own: u32 = card
        .and_then(|c| g.prog.spell(c, 0))
        .map_or(0, |s| s.cost.iter().map(|&p| u32::from(p)).sum());
    if g.pool_units(usize::from(a.seat.0)) < own {
        return Some(Ok(Vec::new()));
    }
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

