//! How often the payment judge runs out of steps on dealt boards (#7158). What it does not know is
//! left to a count that can be too low, and a play that can be paid is then not offered.

use gx_core::judge::{Answer, Why};

use super::engine::Payment;
use super::{CARDS, Draw, Mode, STARTS};

/// Boards dealt, and how many of their questions may run out of steps. Lower it when a change does
/// better; one that needs more hides plays.
const BOARDS: u32 = 1_500;
const MOST: u32 = 1;
/// The first of [`CARDS`], which it was measured with: a card added later deals no other boards.
const DEALT: usize = 31;

#[test]
fn few_questions_run_out_of_steps() {
    let (mut draw, mut out) = (Draw(7158), vec![]);
    for _ in 0..BOARDS {
        // One card in two has a row for each colour.
        let rows = ["BEACON", "KEY"].map(|n| CARDS.iter().position(|c| c.name == n).unwrap());
        let cards: Vec<usize> = (0..5 + draw.next(4))
            .map(|_| match draw.next(2) {
                0 => rows[draw.next(2)],
                _ => draw.next(DEALT),
            })
            .collect();
        let pip = |d: &mut Draw| d.next(3) as u8;
        let cost = (pip(&mut draw), pip(&mut draw), pip(&mut draw), pip(&mut draw));
        let start = &STARTS[draw.next(3)];
        let (mut play, mut spot) = Payment::new(&cards, cost, Mode::Plain, start);
        let said = play.said(&mut spot);
        if said == Answer::Unknown(Why::Budget) {
            let names: Vec<_> = cards.iter().map(|&c| CARDS[c].name).collect();
            out.push(format!("{} {cost:?}", names.join(" ")));
        }
    }
    println!("{} of {BOARDS}", out.len());
    assert!(out.len() as u32 <= MOST, "{} of {BOARDS}: {out:#?}", out.len());
}
