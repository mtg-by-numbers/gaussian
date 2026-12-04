//! `gx-scenario::run::engine::mutant::pb4b`: the wrong engine of the PB-4b
//! lane (CR 800.4g): a choice a departed chooser would have made is made by a
//! player the resolving object's controller picks, and the wrong engine
//! answers that pick with the highest candidate seat instead of the one the
//! controller named, so the wrong player makes the choice. Only this group's
//! hooks run while its mutation is active, and its `SCOPED` row names the one
//! scenario it must kill.

use std::mem::offset_of;

use super::hooks::Hooks;
use crate::dsl::{Action, Seat, Verb};
use crate::run::engine::verbs::{Answer, Kind};
use crate::run::engine::{Game, Layout};
use gx_core::control::choose;
use gx_core::control::{DecisionKind, FrameKind};
use gx_core::legal::{class, code};
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::d13_multiplayer::SeatHeader;

group! {
    Pb4b;
    /// The controller's pick of a proxy player is ignored: the highest
    /// candidate seat makes the departed chooser's choice (CR 800.4g).
    PassOnToController,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it. None: the one wrong engine is claim-scoped.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill. Scoped because it answers every proxy pick, so a scenario citing
/// 800.4g that picks one of two opponents a different way would fail on it for
/// the wrong reason.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::PassOnToController,
    &["800.4g"],
    &["an-opponents-choice-passes-to-another-opponent-when-they-leave"],
)];

/// The module each wrong engine breaks (the rule-map `Home` cell).
pub const HOMES: &[(M, &str)] = &[(M::PassOnToController, "gx-core::control::choose::player")];

/// The hook plan: `decide` only, no snapshot.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::NONE
}

impl Hooks for M {
    fn decide<G: Layout>(self, g: &mut Game<G>, a: &Action) -> Option<u32> {
        if self != M::PassOnToController || a.verb != Verb::Choose {
            return None;
        }
        let (answerer, seat) = proxy_choice(g)?;
        let ans = Answer {
            want: code(class::CHOOSE, u32::from(seat)),
            alt: None,
            kind: Kind::Verb,
        };
        let play = Action {
            seat: Seat(answerer),
            verb: Verb::Choose,
            args: Vec::new(),
        };
        g.answer(&play, ans).ok()?;
        Some(1)
    }
}

/// The pending proxy (`kind::PLAYER`) decision's answerer and the highest
/// candidate seat, when the decision is pending.
fn proxy_choice<G: Layout>(g: &mut Game<G>) -> Option<(u8, u8)> {
    let d = g.pending().ok()??;
    if d.kind != DecisionKind::Choose {
        return None;
    }
    let (seat, cands) = {
        let r = g.g.regions();
        let f = gx_core::control::frame_at(r.frames, r.control.used, d.frame)?;
        let at = usize::from(f.at);
        let ck = *r.frames.get(at + offset_of!(FrameChoose, ckind))?;
        if f.kind != FrameKind::Choose || ck & 0x0f != choose::kind::PLAYER {
            return None;
        }
        let ctl = *r.frames.get(at + offset_of!(FrameChoose, seat))?;
        let h = r.header.seat_fields;
        let n = h[offset_of!(SeatHeader, n_seats)];
        let left = h[offset_of!(SeatHeader, left)];
        let live = ((1u16 << n) - 1) as u8 & !left;
        let cands = live & !(1u8 << (ctl & 7));
        (d.answerer, cands)
    };
    let hi = (0..8u8).rev().find(|&s| cands >> s & 1 != 0)?;
    Some((seat, hi))
}

#[cfg(test)]
mod tests {
    use crate::run::engine::Mutation;
    use crate::{ledger, run};

    /// CR 800.4g: a departed chooser's choice is made by the player its
    /// object's controller picks, and the wrong engine makes it the highest
    /// candidate seat instead, so the scenario sees the other opponent choose.
    #[test]
    fn the_controller_picks_the_proxy() {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let file = "800/an-opponents-choice-passes-to-another-opponent-when-they-leave.scn";
        let path = root.join("scenarios").join(file);
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{good:?}");
        let m = Mutation::by_name("PassOnToController").expect("mutant registered");
        let (bad, why) = run::run_file_traced(&root, &path, &pin, &mut run::CoreEngine::mutant(m));
        assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
        let run::Outcome::Fail(ps) = &bad.outcome else {
            panic!("expected Fail, got {:?}", bad.outcome);
        };
        assert_eq!(
            ps[0].msg,
            "expected Decision(Seat(2), \"choose\", None), engine has p4 choose in main1"
        );
        assert_eq!(ps[0].line, 61, "the `decision p3 choose` fact");
    }
}
