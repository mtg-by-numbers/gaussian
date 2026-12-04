//! `gx-scenario::run::engine::mutant::pb8`: the wrong engines of the partial
//! burndown lane 8 (CR 101.4b, 101.4d). Each breaks one half of an APNAP
//! round's information: what a later seat knows about the earlier picks, and
//! where a choice a seat's pick raises is posed.
//!
//! - `EarlierPicksHidden` keeps no record of the picks a round has made: the
//!   pick set of the open APNAP `Choose` frame is cleared after every action,
//!   so no later seat sees the choices the earlier seats made (101.4b
//!   broken). The real engine keeps them in the frame's pick set, the record
//!   `choose::deliver_all` reads, and `gx_view::seat_view::round_picks` shows
//!   them to the deciding seat, a hidden pick as a card (101.4a).
//! - `NoApnapRestart` reads a routine's `LOAD rX, #255` (`ALL_SEATS`, every
//!   live seat from the active one) as the seat the walk is at, `r0`: the
//!   choice a seat's pick raises is posed after that seat instead of
//!   restarting APNAP from the active seat (101.4d broken).

use core::mem::offset_of;

use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::event::emit::{CHOOSE_KIND, frame};
use gx_state::store::d04_control_stack::FrameChoose;

group! {
    Pb8;
    /// An APNAP round keeps no record of its picks: a later seat is shown
    /// none of the choices the earlier seats made (CR 101.4b broken).
    EarlierPicksHidden,
    /// A choice a seat's pick raises is posed after that seat, not from the
    /// active seat as a restarted round (CR 101.4d broken).
    NoApnapRestart,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it. None: each one breaks a word this lane added or a frame byte
/// the round writes, so the rows are in `SCOPED`.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill. Scoped because `EarlierPicksHidden` clears the pick set of
/// every APNAP round, and `NoApnapRestart` rewrites every routine that names
/// `ALL_SEATS`: a sibling scenario of the same id would fail on it for a
/// reason of its own.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EarlierPicksHidden,
        &["101.4b"],
        &[
            "each-seat-sees-the-earlier-seats-picks",
            "the-picks-of-a-hidden-choice-stay-face-down",
        ],
    ),
    (
        M::NoApnapRestart,
        &["101.4d"],
        &["a-choice-that-asks-an-earlier-seat-restarts-the-round"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EarlierPicksHidden, "gx-view::seat_view"),
    (M::NoApnapRestart, "gx-core::control::choose"),
];

/// The snapshot and hook plan of one of this group's wrong engines: the
/// `after` hook and the `text` hook, no slot or life snapshot.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

/// The bit `ALL_SEATS` (every live seat, the active seat first, CR 101.4) is
/// loaded from.
const ALL_SEATS: &str = ", #255";

impl Hooks for M {
    /// `EarlierPicksHidden`: the open APNAP round's pick set is emptied
    /// after every decision, so a later seat is shown no earlier pick
    /// (CR 101.4b broken).
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        _saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        if self != M::EarlierPicksHidden || !b.decided {
            return Ok(());
        }
        let r = g.g.regions();
        let at = usize::from(r.control.top);
        let used = usize::from(r.control.used).min(r.frames.len());
        let Some(&[kind, _, s0, s1, _, _, _, _]) = r.frames.get(at..at + frame::HEADER) else {
            return Ok(());
        };
        let size = usize::from(u16::from_le_bytes([s0, s1]));
        if kind != CHOOSE_KIND || size <= FrameChoose::SIZE || at + size > used {
            return Ok(());
        }
        let Some(&ck) = r.frames.get(at + offset_of!(FrameChoose, ckind)) else {
            return Ok(());
        };
        if ck & gx_view::seat_view::APNAP == 0 {
            return Ok(());
        }
        // The pick set only: a framed kind's candidate set follows it, and a
        // round with no candidates would answer nothing.
        let picks = r.slots.len().div_ceil(8).next_multiple_of(8);
        let end = (at + FrameChoose::SIZE + picks).min(at + size);
        for x in &mut r.frames[at + FrameChoose::SIZE..end] {
            *x = 0;
        }
        Ok(())
    }

    /// `NoApnapRestart`: a routine that asks every live seat from the active
    /// seat asks the seat the walk is at instead (CR 101.4d broken).
    fn text(self, t: &str) -> Option<String> {
        if self != M::NoApnapRestart {
            return None;
        }
        Some(
            t.split(';')
                .map(|segment| {
                    let (pad, s) = segment.split_at(segment.len() - segment.trim_start().len());
                    let Some(dst) = s.strip_prefix("LOAD ").and_then(|r| r.strip_suffix(ALL_SEATS))
                    else {
                        return segment.to_string();
                    };
                    format!("{pad}ADD {}, r0, #0", dst.trim())
                })
                .collect::<Vec<_>>()
                .join(";"),
        )
    }
}

#[cfg(test)]
mod tests {
    use crate::run::engine::Mutation;
    use crate::{ledger, run};

    /// A scenario of this lane as the corpus runs it: it passes on the real
    /// engine, and the wrong engine `m` fails it at its `[expect]` fact.
    fn kills(file: &str, m: Mutation) -> (u32, String) {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let path = root.join("scenarios").join(file);
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{file}: {good:?}");
        let (bad, why) = run::run_file_traced(&root, &path, &pin, &mut run::CoreEngine::mutant(m));
        assert_eq!(why, Some(run::Failure::Expectation), "{file} on {m}: {bad:?}");
        let run::Outcome::Fail(ps) = &bad.outcome else {
            panic!("{file} on {m}: expected Fail, got {:?}", bad.outcome);
        };
        (ps[0].line, ps[0].msg.clone())
    }

    /// CR 101.4b: a later seat knows the earlier picks of the round; a round
    /// that keeps none shows nothing.
    #[test]
    fn the_earlier_picks_are_shown() {
        let m = Mutation::by_name("EarlierPicksHidden").expect("mutant registered");
        let (line, msg) = kills("101/each-seat-sees-the-earlier-seats-picks.scn", m);
        assert_eq!(
            msg, "expected Picked([Card(\"a1\")]), engine has picked 0: ",
            "line {line}"
        );
        assert_eq!(line, 59, "the `picked @a1` fact at p2's decision");
    }

    /// CR 101.4a, 101.4b: a pick from a hidden zone is shown as a card, and
    /// the round with no record shows none at all.
    #[test]
    fn the_face_down_picks_are_shown_as_cards() {
        let m = Mutation::by_name("EarlierPicksHidden").expect("mutant registered");
        let (line, msg) = kills("101/the-picks-of-a-hidden-choice-stay-face-down.scn", m);
        assert_eq!(
            msg, "expected Picked([Hidden]), engine has picked 0: ",
            "line {line}"
        );
    }

    /// CR 101.4d: the choice p3's pick raises restarts APNAP from the active
    /// seat, so p1 is asked again before p4; the wrong engine starts it at
    /// p3 and the scenario sees the wrong seat asked.
    #[test]
    fn a_raised_choice_restarts_from_the_active_seat() {
        let m = Mutation::by_name("NoApnapRestart").expect("mutant registered");
        let (line, msg) =
            kills("101/a-choice-that-asks-an-earlier-seat-restarts-the-round.scn", m);
        assert_eq!(
            msg, "expected Decision(Seat(0), \"choose\", None), engine has p3 choose in main1",
            "line {line}"
        );
        assert_eq!(line, 69, "the `decision p1 choose` fact after p3's pick");
    }
}

