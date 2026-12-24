//! `offers --boards --answers`: a listed answer that changes nothing (#6705; CR 118.3, 601.2g,
//! 605.3a). Every answer of the board's decision and of the questions below it, [`DEPTH`] deep, is
//! taken on a copy. One that leaves the store and the question as they were was listed though it
//! cannot be taken: whoever picks by the position alone picks it for ever.

use std::collections::BTreeMap;

use gx_bench::real_cmdr::link::Pool;
use gx_core::control::{Decision, Outcome};
use gx_core::legal::operand::{self, Action};

use super::Arena;
use super::boards::{Board, Corpus, board, distinct, show, start};

/// Answers taken one after another, and questions asked for one board.
const DEPTH: usize = 3;
const ASKED: u32 = 4096;

/// What the walk of one board met.
#[derive(Default)]
pub struct Walk {
    pub asked: u32,
    pub answers: u64,
    /// Answers the engine refused: the codes that lead to each, its own, and the error.
    pub refused: Vec<(Vec<u32>, String)>,
    /// The answers that change nothing: the codes that lead to each and its own.
    pub still: Vec<Vec<u32>>,
    path: Vec<u32>,
}

impl Walk {
    /// Takes every answer of `d`, the decision of `copies[0]`, on the next copy, and goes on there.
    pub fn visit<A: Arena>(&mut self, copies: &mut [A], d: &Decision) {
        let Some((here, below)) = copies.split_first_mut() else {
            return;
        };
        if below.is_empty() || self.asked == ASKED {
            return;
        }
        self.asked += 1;
        // Listing may write to the store (#6706): it is done on the copy.
        below[0].restore(here);
        let list = below[0].list(d);
        for (i, &code) in list.iter().enumerate() {
            below[0].restore(here);
            self.answers += 1;
            self.path.push(code);
            match below[0].answer(d, i as u16) {
                Ok(Outcome::Decision(n)) if asks(&n) == asks(d) && below[0].same(here) => {
                    self.still.push(self.path.clone());
                }
                Ok(Outcome::Decision(n)) => self.visit(below, &n),
                Ok(_) => {}
                Err(e) => self.refused.push((self.path.clone(), e)),
            }
            self.path.pop();
        }
    }
}

/// The question `d` asks; its tag counts writes.
fn asks(d: &Decision) -> impl PartialEq + use<> {
    (
        d.seat,
        d.answerer,
        d.kind as u8,
        d.topic as u8,
        d.frame,
        d.count,
    )
}

/// The walk of one board, and the card and ability of each answer in [`Walk::still`]; `None` when
/// the board does not link.
pub fn of(pool: &Pool, (zones, life): &Board, bare: bool) -> Option<(Walk, Vec<String>)> {
    let copies = start(pool, zones, *life, (false, bare), DEPTH + 1)?;
    let (mut copies, asked): (Vec<_>, Vec<_>) = copies.into_iter().unzip();
    let mut w = Walk::default();
    w.visit(&mut copies, &asked[0]);
    let ids = distinct(zones);
    let name = |path: &Vec<u32>| match operand::decode(*path.last()?) {
        Action::Mana { slot, ability } | Action::Activate { slot, ability } => {
            let card = usize::from(copies[0].card(slot)).checked_sub(1)?;
            Some(format!("{} ability {ability}", ids.get(card)?))
        }
        a => Some(format!("{a:?}")),
    };
    let names = w
        .still
        .iter()
        .map(|p| name(p).unwrap_or_default())
        .collect();
    Some((w, names))
}

/// Prints one line for each board and card with such an answer, then the counts.
pub fn run(pool: &Pool, c: &Corpus, seeds: impl IntoIterator<Item = u64>) {
    let (mut boards, mut cut, mut all, mut pairs) = (0, 0, Walk::default(), 0);
    for seed in seeds {
        let b = board(seed, c);
        let Some((w, names)) = of(pool, &b, c.bare) else {
            continue;
        };
        boards += 1;
        cut += u32::from(w.asked == ASKED);
        all.answers += w.answers;
        for (path, e) in &w.refused {
            println!("REFUSED seed={seed} {e} at={path:x?} board=[{}]", show(&b));
        }
        let mut by = BTreeMap::<&String, (u32, &Vec<u32>)>::new();
        for (name, path) in names.iter().zip(&w.still) {
            by.entry(name).or_insert((0, path)).0 += 1;
        }
        for (name, (n, path)) in by {
            println!(
                "STILL seed={seed} {name} times={n} first={path:x?} board=[{}]",
                show(&b)
            );
            pairs += 1;
        }
        all.still.extend(w.still);
        all.refused.extend(w.refused);
    }
    println!(
        "offers --answers: boards={boards} answers={} refused={} cut={cut} still={} on {pairs} pairs",
        all.answers,
        all.refused.len(),
        all.still.len()
    );
}
