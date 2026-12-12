//! Whole-game check that no listed cast or activation is a dead end (CR 601.2, 602.2b, 734.1;
//! 05 "no dead end", issue #4458). Seeded Commander games of the card-data release are played
//! by the Commander policy; at a sample of priority decisions every listed cast and activation
//! is taken on a copy of the position and its questions are answered depth first, within a
//! node budget, until the position is a priority decision over a changed store (the action is
//! on the stack or done). One way that gets there is enough. An action is a dead end when every
//! answer path ends at an unchanged priority decision (the cost stage failed and the cast was
//! rolled back), or at a question with `ABANDON` as its only answer. A path that spends the
//! budget is counted as over the limit, never as a pass or a failure. A report only: the exit
//! status is 0 whatever it finds, except with `--strict`.

mod hand;

use std::collections::BTreeSet;

use gx_bench::transition::n4::RealWorld;
use gx_core::control::game::Options;
use gx_core::control::{Decision, DecisionKind, Outcome};
use gx_core::legal::{class, class_of, operand};
use gx_state::zone;

/// What the check needs of a game: copy a position, list and answer a decision.
pub trait Arena {
    /// Makes this position a copy of `from`'s.
    fn restore(&mut self, from: &Self);
    /// The legal list of `d`.
    fn list(&mut self, d: &Decision) -> Vec<u32>;
    /// Answers `d` with entry `i`; `None` on an engine error.
    fn answer(&mut self, d: &Decision, i: u16) -> Option<Outcome>;
    /// Whether the two stores are equal.
    fn same(&self, other: &Self) -> bool;
    /// The card in slot `slot`.
    fn card(&self, slot: u16) -> u16;
    /// The battlefield, one line: card ids, `T` after a tapped one.
    fn board(&self) -> String;
}

impl Arena for RealWorld {
    fn restore(&mut self, from: &Self) {
        self.copy_from(from);
    }
    fn list(&mut self, d: &Decision) -> Vec<u32> {
        let mut buf = [0u32; 512];
        let n = self.posed(d, &mut buf).3;
        buf[..n].to_vec()
    }
    fn answer(&mut self, d: &Decision, i: u16) -> Option<Outcome> {
        self.play_at::<gx_state::journal::NoJournal>(d, i).ok()
    }
    fn same(&self, other: &Self) -> bool {
        self.position().0 == other.position().0
    }
    fn card(&self, slot: u16) -> u16 {
        self.position().0.slots[usize::from(slot)].card
    }
    fn board(&self) -> String {
        let g = self.position().0;
        let one = |&s: &u16| {
            let sl = &g.slots[usize::from(s)];
            let tapped = if sl.status & zone::status::TAPPED != 0 {
                "T"
            } else {
                ""
            };
            format!("{}{tapped}/s{}", sl.card, sl.controller())
        };
        let bf = g.zone_slots(zone::battlefield(4));
        format!(
            "battlefield {}",
            bf.iter().map(one).collect::<Vec<_>>().join(" ")
        )
    }
}

/// How one action ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// Some answers reach a changed priority decision (or the game's end).
    Completed,
    /// Every answer path fails.
    Failed,
    /// The budget ended the search with no way found.
    OverLimit,
}

/// Whether `code` is `ABANDON` (the cast's way out, never a way to finish).
fn abandon(code: u32) -> bool {
    matches!(operand::decode(code), operand::Action::Abandon)
}

/// Takes entry `path[0]` of `d0` on `work` (a copy of `live`) and answers on, depth first:
/// each node replays its path from `live`. `left` counts the nodes still allowed.
pub fn search<A: Arena>(
    live: &A,
    work: &mut A,
    d0: &Decision,
    path: &mut Vec<u16>,
    left: &mut u32,
) -> Verdict {
    if *left == 0 {
        return Verdict::OverLimit;
    }
    *left -= 1;
    work.restore(live);
    let mut d = *d0;
    for &i in path.iter() {
        match work.answer(&d, i) {
            Some(Outcome::Decision(n)) => d = n,
            Some(_) => return Verdict::Completed,
            None => return Verdict::OverLimit,
        }
    }
    if d.kind == DecisionKind::Priority {
        return if work.same(live) {
            Verdict::Failed
        } else {
            Verdict::Completed
        };
    }
    let codes = work.list(&d);
    // Paying now (`DONE`) first, then the listed order.
    let mut order: Vec<u16> = (0..codes.len() as u16)
        .filter(|&i| !abandon(codes[usize::from(i)]))
        .collect();
    order.sort_by_key(|&i| class_of(codes[usize::from(i)]) != class::DONE);
    let mut over = false;
    for i in order {
        path.push(i);
        let v = search(live, work, d0, path, left);
        path.pop();
        match v {
            Verdict::Completed => return v,
            Verdict::OverLimit => over = true,
            Verdict::Failed => {}
        }
    }
    if over {
        Verdict::OverLimit
    } else {
        Verdict::Failed
    }
}

/// An action no answer carries out.
pub struct Fault {
    pub seed: u64,
    pub decision: u64,
    pub code: u32,
    pub card: u16,
    pub board: String,
}

/// What a run tried: the coverage.
#[derive(Default)]
pub struct Report {
    pub decisions: u64,
    pub tried: u64,
    pub completed: u64,
    pub failed: u64,
    pub over_limit: u64,
    /// The different abilities tried: (class, card, ability or face, mode).
    pub abilities: BTreeSet<(u8, u16, u8, u8)>,
    pub faults: Vec<Fault>,
}

/// Tries every listed cast and activation of priority decision `d` of `live`.
pub fn check_decision<A: Arena>(
    live: &mut A,
    work: &mut A,
    d: &Decision,
    at: (u64, u64),
    budget: u32,
    r: &mut Report,
) {
    let codes = live.list(d);
    r.decisions += 1;
    for (i, &c) in codes.iter().enumerate() {
        let (slot, ab, mode) = match operand::decode(c) {
            operand::Action::Cast { slot, face, mode } => (slot, face, mode),
            operand::Action::Activate { slot, ability } => (slot, ability, 0),
            _ => continue,
        };
        let card = live.card(slot);
        r.tried += 1;
        r.abilities.insert((class_of(c), card, ab, mode));
        let mut left = budget;
        match search(live, work, d, &mut vec![i as u16], &mut left) {
            Verdict::Completed => r.completed += 1,
            Verdict::OverLimit => r.over_limit += 1,
            Verdict::Failed => {
                r.failed += 1;
                r.faults.push(Fault {
                    seed: at.0,
                    decision: at.1,
                    code: c,
                    card,
                    board: live.board(),
                });
            }
        }
    }
}

/// One seeded Commander game: every `every`th priority decision with an offer is checked, or
/// only decision number `only`. `Ok(false)` when the release is absent.
fn play_seed(
    seed: u64,
    (every, turns, budget): (u64, u32, u32),
    only: Option<u64>,
    r: &mut Report,
) -> Result<bool, String> {
    let e = dbg;
    let Some((mut w, mut d, _)) = RealWorld::commander_game(seed, Options::DEFAULT).map_err(e)?
    else {
        return Ok(false);
    };
    let Some((mut work, _, _)) = RealWorld::commander_game(seed, Options::DEFAULT).map_err(e)?
    else {
        return Ok(false);
    };
    let mut offers = 0u64;
    while w.stats.turns <= turns {
        let at = w.stats.decisions;
        if d.kind == DecisionKind::Priority && only.is_none_or(|n| n == at) {
            let codes = w.list(&d);
            let any = codes
                .iter()
                .any(|&c| matches!(class_of(c), class::CAST | class::ACTIVATE));
            offers += u64::from(any);
            if any && (only.is_some() || offers.is_multiple_of(every)) {
                check_decision(&mut w, &mut work, &d, (seed, at), budget, r);
            }
        }
        match w.play(&d).map_err(e)? {
            Outcome::Decision(n) => d = n,
            _ => break,
        }
    }
    Ok(true)
}

fn dbg<E: std::fmt::Debug>(e: E) -> String {
    format!("{e:?}")
}

fn print(r: &Report) {
    for f in &r.faults {
        let how = if f.seed == u64::MAX {
            "offers --hand".into()
        } else {
            format!("offers --seed {} --decision {}", f.seed, f.decision)
        };
        println!(
            "FAIL seed={} decision={} action={:#010x} card={} board=[{}]\n  replay: {how}",
            f.seed, f.decision, f.code, f.card, f.board
        );
    }
    println!(
        "offers: decisions={} tried={} completed={} failed={} over_limit={} abilities={}",
        r.decisions,
        r.tried,
        r.completed,
        r.failed,
        r.over_limit,
        r.abilities.len()
    );
}

/// The hand-made position, the issue's first (`seed` is `u64::MAX`, no game).
pub fn run_hand(budget: u32, r: &mut Report) {
    let (mut live, d) = hand::Hand::start();
    let (mut work, _) = hand::Hand::start();
    check_decision(&mut live, &mut work, &d, (u64::MAX, 0), budget, r);
}

/// `--seeds N` games from seed `--first`.
pub fn run_games(
    first: u64,
    seeds: u64,
    knobs: (u64, u32, u32),
    r: &mut Report,
) -> Result<bool, String> {
    for seed in first..first + seeds {
        if !play_seed(seed, knobs, None, r)? {
            return Ok(false);
        }
    }
    Ok(true)
}

pub fn cli(args: &[String]) -> std::process::ExitCode {
    let get = |k: &str, d: u64| -> u64 {
        args.iter()
            .position(|a| a == k)
            .and_then(|i| args.get(i + 1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(d)
    };
    let has = |k: &str| args.iter().any(|a| a == k);
    let knobs = (
        get("--every", 16).max(1),
        get("--turns", 6) as u32,
        get("--budget", 300) as u32,
    );
    let mut r = Report::default();
    if has("--hand") {
        run_hand(knobs.2, &mut r);
    } else if has("--decision") {
        match play_seed(get("--seed", 1), knobs, Some(get("--decision", 0)), &mut r) {
            Ok(true) => {}
            Ok(false) => return skip(),
            Err(e) => return fail(&e),
        }
    } else {
        match run_games(get("--first", 1), get("--seeds", 4), knobs, &mut r) {
            Ok(true) => {}
            Ok(false) => return skip(),
            Err(e) => return fail(&e),
        }
    }
    print(&r);
    std::process::ExitCode::from(u8::from(has("--strict") && !r.faults.is_empty()))
}

fn skip() -> std::process::ExitCode {
    eprintln!("offers: SKIP: {}", gx_front::ogram::ABSENT);
    std::process::ExitCode::SUCCESS
}

fn fail(e: &str) -> std::process::ExitCode {
    eprintln!("offers: error: {e}");
    std::process::ExitCode::from(2)
}
