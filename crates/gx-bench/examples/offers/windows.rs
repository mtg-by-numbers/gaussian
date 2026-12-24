//! `offers --boards --windows`: what every mana window of a listed play lists, and which of its
//! answers some continuation completes (CR 601.2g, 601.2h, 605.3a, 118.3; #6734). A window that
//! drops an answer the play can be finished with takes a legal payment from the seat; one that
//! lists an answer nothing finishes is a dead end (05, "A tap gives up the source's other
//! abilities").
//!
//! The windows of a play are walked breadth first over the answers that complete it, up to
//! [`WINDOWS`] of them, and each answer is searched with the budget. Each window is one line,
//! named by the codes that lead to it, so the output of two engines is compared line by line: a
//! `done` code of the one that the other does not list is a payment lost.
//!
//! `--judged` adds what the payment judge says of the payment in each `WINDOW` and of each option
//! of each `QUESTION` (05, "The judge"), each once, however often the search meets it. An answer
//! the search contradicts is a line `WRONG` before its window: a no that some answer completes, a
//! yes that none does. A line `TRAP` is a window that no answer finishes and that does not offer
//! to give the payment up. The run ends with one line `JUDGED WHERE/WHAT COUNT` for each answer, where
//! `WHERE` is `window` or `option`: `yes`, `no`, `unknown/WHY/LEFT` with the bits of
//! `question::left`, `skip/WHY` for a question not asked; and `JUDGED most N`, the most payments
//! one search asked about. Runs over different seeds add up (`most` does not):
//! `awk '/^JUDGED/{n[$2]+=$3}END{for(k in n)print n[k],k}'`.

use std::collections::BTreeMap;

use gx_bench::real_cmdr::link::Pool;
use gx_core::control::activate::Said;
use gx_core::control::{Decision, DecisionKind, Outcome, Topic};
use gx_core::judge::Answer;
use gx_core::legal::{class, class_of, operand};

use super::boards::{Corpus, board, start};
use super::hand::Hand;
use super::{Arena, Verdict, search};

/// Mana windows looked at for one listed play, and decisions walked to find them.
const WINDOWS: usize = 24;
const WALKED: usize = 80;

/// One mana window: the answers' codes that lead to it, and what it lists by what came of it.
pub struct Window {
    pub path: Vec<u32>,
    /// A question an activated mana ability asks, not a window (CR 605.3b).
    pub question: bool,
    /// Some continuation completes the play.
    pub done: Vec<u32>,
    /// None does, or the engine undoes the answer and asks the same window again.
    pub dead: Vec<u32>,
    /// The budget ended the search, or only a forbidden order completes it.
    pub open: Vec<u32>,
    /// It offers to give the payment up.
    pub leaves: bool,
    /// What the judge says of the payment, or of each option of a question about one unit.
    pub said: Vec<Said>,
}

/// Whether the engine undoes answer `k` of the window `d`, which `at` stands in and which lists
/// `list`: it asks the same window over the same store. Nothing was paid (CR 118.3).
fn undone(at: &Hand, work: &mut Hand, (d, list): (&Decision, &[u32]), k: u16) -> bool {
    work.restore(at);
    let Ok(Outcome::Decision(n)) = work.answer(d, k) else {
        return false;
    };
    n.topic == Topic::Mana && work.same(at) && work.list(&n) == list
}

/// The mana windows of the listed play `i` of `live`'s decision `d0`; `work` and `here` are
/// copies of `live` to play on. `judged` asks the payment judge too.
pub fn of_play(
    live: &Hand,
    (work, here): (&mut Hand, &mut Hand),
    d0: &Decision,
    i: u16,
    (budget, judged): (u32, bool),
) -> Vec<Window> {
    let (mut out, mut queue, mut at) = (vec![], vec![(vec![i], vec![])], 0);
    let mut windows = 0;
    while at < queue.len() && at < WALKED && windows < WINDOWS {
        let (path, codes): (Vec<u16>, Vec<u32>) = queue[at].clone();
        at += 1;
        work.restore(live);
        let mut d = *d0;
        let mut ended = false;
        for &a in &path {
            match work.answer(&d, a) {
                Ok(Outcome::Decision(n)) => d = n,
                _ => ended = true,
            }
            if ended {
                break;
            }
        }
        if ended || d.kind == DecisionKind::Priority {
            continue;
        }
        let list = work.list(&d);
        let mana = d.topic == Topic::Mana;
        let question = !mana && codes.iter().any(|&c| class_of(c) == class::MANA);
        here.restore(work);
        let mut w = Window {
            path: codes.clone(),
            question,
            done: vec![],
            dead: vec![],
            open: vec![],
            leaves: false,
            said: if judged && (mana || question) {
                here.told()
            } else {
                vec![]
            },
        };
        for (k, &c) in list.iter().enumerate() {
            if matches!(operand::decode(c), operand::Action::Abandon) {
                w.leaves = true;
                continue;
            }
            if mana && undone(here, work, (&d, &list), k as u16) {
                w.dead.push(c);
                continue;
            }
            let mut next = path.clone();
            next.push(k as u16);
            let mut left = budget;
            let into = match search(live, work, d0, &mut next, &mut left) {
                Verdict::Completed => &mut w.done,
                Verdict::Failed | Verdict::Error(_) => &mut w.dead,
                Verdict::OverLimit | Verdict::Illegal(_) => &mut w.open,
            };
            into.push(c);
            let dead = w.dead.last() == Some(&c);
            if !dead && class_of(c) != class::DONE && queue.len() < WALKED {
                let mut codes = codes.clone();
                codes.push(c);
                queue.push((next, codes));
            }
        }
        windows += usize::from(mana);
        if mana || question {
            out.push(w);
        }
    }
    out
}

/// The mana windows of a board, each with the code of its play.
pub type Windows = Vec<(u32, Window)>;

/// The mana abilities the sources of `seed`'s board print (`Hand::mana_shapes`), and the mana
/// windows of each cast and activation it lists; `None` when the board does not link.
pub fn of_board(
    pool: &Pool,
    c: &Corpus,
    seed: u64,
    budget: (u32, bool),
) -> Option<(Vec<String>, Windows)> {
    let (zones, life) = board(seed, c);
    let mut copies = start(pool, &zones, life, (false, false), 3)?.into_iter();
    let ((mut live, d), (mut work, _), (mut here, _)) =
        (copies.next()?, copies.next()?, copies.next()?);
    let mut out = vec![];
    for (i, &play) in live.list(&d).iter().enumerate() {
        if matches!(class_of(play), class::CAST | class::ACTIVATE) {
            let of = of_play(&live, (&mut work, &mut here), &d, i as u16, budget);
            out.extend(of.into_iter().map(|w| (play, w)));
        }
    }
    Some((live.mana_shapes(), out))
}

/// Prints one line a window for the boards of `seeds`, then the counts.
pub fn run(
    pool: &Pool,
    c: &Corpus,
    seeds: impl IntoIterator<Item = u64>,
    budget: u32,
    judged: bool,
) {
    let hex = |v: &[u32]| {
        v.iter()
            .map(|c| format!("{c:x}"))
            .collect::<Vec<_>>()
            .join(",")
    };
    let (mut tally, mut most) = (BTreeMap::<String, u64>::new(), 0);
    let (mut boards, mut windows, mut n, mut traps) = (0u64, 0u64, [0u64; 3], 0u64);
    for seed in seeds {
        let Some((shapes, found)) = of_board(pool, c, seed, (budget, judged)) else {
            continue;
        };
        boards += 1;
        println!("BOARD {seed} {}", shapes.join(" "));
        for (play, w) in found {
            windows += 1;
            for (n, v) in n.iter_mut().zip([&w.done, &w.dead, &w.open]) {
                *n += v.len() as u64;
            }
            let kind = if w.question { "QUESTION" } else { "WINDOW" };
            for (k, s) in w.said.iter().enumerate() {
                most = most.max(s.map_or(0, |(.., asked)| asked));
                *tally.entry(name(w.question, s)).or_default() += 1;
                if wrong(&w, k, s) {
                    println!(
                        "WRONG {} {k}: {kind} {seed} {play:x} [{}]",
                        name(w.question, s),
                        hex(&w.path)
                    );
                }
            }
            // Nothing finishes the payment and nothing gives it up (CR 601.2h, 734.1).
            if !w.question && !w.leaves && w.done.is_empty() && w.open.is_empty() {
                traps += 1;
                println!("TRAP {seed} {play:x} [{}]", hex(&w.path));
            }
            println!(
                "{kind} {seed} {play:x} [{}] done={} dead={} open={}",
                hex(&w.path),
                hex(&w.done),
                hex(&w.dead),
                hex(&w.open)
            );
        }
    }
    println!(
        "offers --windows: boards={boards} windows={windows} done={} dead={} open={} traps={traps}",
        n[0], n[1], n[2]
    );
    if judged {
        for (what, n) in tally {
            println!("JUDGED {what} {n}");
        }
        println!("JUDGED most {most}");
    }
}

/// Whether the search contradicts what the judge says of option `k` of a question, or of the
/// payment in a window: the option, or any answer of the window, completes the play or none does.
fn wrong(w: &Window, k: usize, s: &Said) -> bool {
    let of = |v: &[u32]| {
        let this = |&c: &u32| c == u32::from(class::CHOOSE) << 24 | k as u32;
        v.iter().any(|c| !w.question || this(c))
    };
    match s {
        Ok((Answer::Yes, ..)) => of(&w.dead) && !of(&w.done) && !of(&w.open),
        Ok((Answer::No, ..)) => of(&w.done),
        _ => false,
    }
}

/// The line of the count an answer of the judge belongs to.
fn name(question: bool, s: &Said) -> String {
    let at = if question { "option" } else { "window" };
    match s {
        Ok((Answer::Yes, ..)) => format!("{at}/yes"),
        Ok((Answer::No, ..)) => format!("{at}/no"),
        Ok((Answer::Unknown(why), left, _)) => format!("{at}/unknown/{why:?}/{left}"),
        Err(why) => format!("{at}/skip/{why:?}"),
    }
}
