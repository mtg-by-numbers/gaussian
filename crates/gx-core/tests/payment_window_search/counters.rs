//! Sources whose mana ability removes a counter from them and has no `{T}` (CR 118.3, 122.1, 601.2g,
//! 602.2b; #6734), held against the player that knows only the rules: each counter pays once, for the
//! mana or for the play's own cost, and such an ability can pay for one of its own source with `{T}`.

use gx_state::store::d01_store_identity_zones::Slot;

use super::own::{Own, Part};
use super::player::{At, Bill};
use super::{CARDS, Draw, Finding, Mode, NO, Start, at, costs, hold, ty, walk};

/// The sources, of which a board has one.
pub const MARKED: [&str; 3] = ["M_ART", "M_CRE", "M_ANY"];
/// The kind of the counters: one that changes no size.
const KIND: u16 = 9;

/// The number of a cost part that removes `n` counters.
pub const fn word(n: u8) -> u16 {
    n as u16 | KIND << 8
}
/// The word of an event that puts `n` counters on an object.
pub fn put(n: u8) -> u32 {
    u32::from(KIND) | u32::from(n) << 8
}
/// The counters on the object in `s`, which has one kind of them.
pub fn on(s: &Slot) -> u8 {
    (s.counters_0 >> 8) as u8
}
/// The place of the source on the board `cards`.
pub fn place(cards: &[usize]) -> Option<usize> {
    cards.iter().position(|&c| MARKED.contains(&CARDS[c].name))
}

impl Bill<'_> {
    /// The counters that the source still has at `at`: none once it is gone.
    pub fn marks(&self, at: At) -> u8 {
        place(self.cards).filter(|p| at.gone >> p & 1 == 0).map_or(0, |_| at.marks)
    }
}

/// What is on the board beside it: none taps another permanent for mana or costs mana, which are
/// questions of their own.
const BESIDE: [&str; 7] = ["MOSS", "PEAT", "LENS", "GROVE", "HUSK", "CENSER", "SEED"];

/// The costs of the source's own ability beside its mana.
static PARTS: [&[Part]; 6] = [
    &[],
    &[Part::Counters(1)],
    &[Part::Counters(2)],
    &[Part::Life],
    &[Part::SelfSac],
    &[Part::Sac(ty::CREATURE)],
];

/// The wrong answers of `n` payments of boards with one such source, and how many questions they asked.
fn dealt(n: u32, seed: u64) -> (Vec<Finding>, u64) {
    let (mut draw, mut found, mut asked, mut done) = (Draw(seed), vec![], 0, 0);
    while done < n {
        let mut cards = vec![at(MARKED[draw.next(MARKED.len())])];
        for _ in 0..draw.next(3) {
            cards.insert(draw.next(cards.len() + 1), at(BESIDE[draw.next(BESIDE.len())]));
        }
        let start = Start { name: "", hand: 0, yard: 0, free: NO, bound: NO, marks: draw.next(4) as u8 };
        let mode = match draw.next(4) {
            0 => Mode::Plain,
            1 => Mode::Sacrifice,
            _ => Mode::Own(Own { tap: draw.next(3) != 0, parts: PARTS[draw.next(PARTS.len())] }),
        };
        let costs = costs(&cards, &start, mode);
        if costs.is_empty() {
            continue;
        }
        done += 1;
        let mut w = walk(&cards, &start, mode, costs[draw.next(costs.len())]);
        w.found.iter_mut().for_each(|f| f.board += &format!(" with {}", start.marks));
        asked += w.asked;
        found.extend(w.found);
    }
    (found, asked)
}

/// What is wrong today: the source is sacrificed for mana though its counter is still to be removed.
const KNOWN: &[(u32, &str, &str)] = &[
    (6734, "DEAD play", "Own(Counters(1)) M_CRE CENSER with 3 3001*1"),
    (6734, "STUCK window", "Own(Counters(1)) M_CRE CENSER with 3 3001*6"),
];

/// CR 118.3, 122.1, 601.2g, 602.2b: the play is listed when the counters pay for it, and not when one
/// of them would have to pay twice; every answer inside can finish the payment.
#[test]
fn a_counter_pays_once_and_for_its_own_source_too() {
    let (found, asked) = dealt(1_500, 11);
    assert!(asked > 1_500, "{asked}");
    hold(&found, KNOWN);
}
