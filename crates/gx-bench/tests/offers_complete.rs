//! The check that no listed cast or activation is a dead end (`examples/offers/mod.rs`,
//! issue #4458; CR 601.2, 602.2b, 734.1): its search on a toy game with a known answer, the
//! hand-made first position, and a few seeded Commander games of the card-data release (skipped,
//! saying so, when it is absent). The games assert the counts add up, never that no fault is
//! found: the check is a report.

gx_alloc::install!();

#[allow(dead_code)]
#[path = "../examples/offers/mod.rs"]
mod offers;

use gx_core::control::{Decision, DecisionKind, Outcome, Topic};
use gx_core::legal::{class, code};
use offers::{Arena, Report, Verdict};

/// A game of questions: a position is the answers so far. After `DEPTH` answers it is a priority
/// decision, over an unchanged store when `dead` says so of the answers' path.
struct Toy {
    trail: Vec<u16>,
    dead: fn(&[u16]) -> bool,
    /// Whether the answer path `[1, 1]` is an engine error.
    boom: bool,
}

const DEPTH: usize = 3;
const FAN: u16 = 3;

fn dec(n: usize) -> Decision {
    let kind = if n == 0 { DecisionKind::Priority } else { DecisionKind::Choose };
    Decision { seat: 0, answerer: 0, kind, topic: Topic::Plain, frame: 0, count: FAN, tag: n as u32 }
}

impl Arena for Toy {
    fn restore(&mut self, from: &Self) {
        self.trail.clone_from(&from.trail);
    }
    fn list(&mut self, _: &Decision) -> Vec<u32> {
        // Entry 0 is the abandon, the way out that finishes nothing.
        let mut v = vec![code(class::DONE, gx_core::control::cast::ABANDON)];
        v.extend((1..FAN).map(|i| code(class::CHOOSE, u32::from(i))));
        v
    }
    fn answer(&mut self, _: &Decision, i: u16) -> Result<Outcome, String> {
        self.trail.push(i);
        if self.boom && self.trail == [1, 1] {
            return Err("toy fault".into());
        }
        Ok(Outcome::Decision(dec(DEPTH.saturating_sub(self.trail.len()))))
    }
    fn same(&self, other: &Self) -> bool {
        (self.dead)(&self.trail) && other.trail.is_empty()
    }
    fn card(&self, _: u16) -> u16 {
        0
    }
    fn board(&self) -> String {
        format!("{:?}", self.trail)
    }
}

fn verdict(dead: fn(&[u16]) -> bool, budget: u32) -> Verdict {
    verdict_with(dead, false, budget)
}

fn verdict_with(dead: fn(&[u16]) -> bool, boom: bool, budget: u32) -> Verdict {
    let (live, mut work) = (Toy { trail: vec![], dead, boom }, Toy { trail: vec![], dead, boom });
    let mut left = budget;
    offers::search(&live, &mut work, &dec(0), &mut vec![1], &mut left)
}

#[test]
fn the_search_tells_a_way_from_a_dead_end_from_the_limit() {
    // Every path ends unchanged: a dead end. One path changes the store: completed.
    assert_eq!(verdict(|_| true, 1000), Verdict::Failed);
    assert_eq!(verdict(|t| t != [1, 2, 2], 1000), Verdict::Completed);
    // The same board with a budget of three nodes: neither a pass nor a failure.
    assert_eq!(verdict(|t| t != [1, 2, 2], 3), Verdict::OverLimit);
    // An engine error on one path, no way on the others: its own verdict, with the text; a way
    // that completes still wins.
    assert_eq!(verdict_with(|_| true, true, 1000), Verdict::Error("toy fault".into()));
    assert_eq!(verdict_with(|t| t != [1, 2, 2], true, 1000), Verdict::Completed);
}

/// On the first position of the issue, an invented creature whose activation needs `{1}`, its own
/// `{T}` and a second creature to tap, beside one whose only mana comes from sacrificing itself:
/// no activation is listed (#4456), so nothing is a dead end. With that fix taken out the
/// activation is listed and `offers --hand` prints `FAIL` for it, one tried, none completed.
#[test]
fn the_hand_made_first_position_lists_no_dead_end() {
    let mut r = Report::default();
    offers::run_hand(300, &mut r);
    assert_eq!((r.decisions, r.failed, r.over_limit + r.errored), (1, 0, 0), "{:?}", r.faults.iter().map(|f| f.code).collect::<Vec<_>>());
    assert_eq!(r.tried, r.completed);
}

#[test]
fn a_few_seeded_games_are_checked() {
    let mut r = Report::default();
    match offers::run_games(1, 2, (3, 4, 300), &mut r) {
        Ok(true) => {}
        Ok(false) => return eprintln!("offers_complete: SKIP: {}", gx_front::ogram::ABSENT),
        Err(e) => panic!("{e}"),
    }
    assert!(r.tried > 0 && r.abilities.len() > 1, "{} tried", r.tried);
    assert_eq!(r.tried, r.completed + r.failed + r.over_limit + r.errored);
    assert_eq!(r.faults.len() as u64, r.failed);
    assert_eq!(r.errors.len() as u64, r.errored);
    eprintln!(
        "offers_complete: decisions={} tried={} completed={} failed={} over_limit={} abilities={}",
        r.decisions, r.tried, r.completed, r.failed, r.over_limit, r.abilities.len()
    );
}
