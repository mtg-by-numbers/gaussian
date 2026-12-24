//! The payment window of a spell that also costs 2 life, held against the player that knows only the
//! rules (CR 119.4, 118.3, 601.2g; #7066): a mana ability that takes the life the spell still needs is
//! not listed, and one that some way to pay uses is.

use super::{Draw, Finding, Mode, STARTS, at, costs, walk};

/// Sources that cost life, what they pay with, and sources that cost none. None taps another
/// permanent: what such a source needs is a question of its own (#6734), with life or without.
const DEALT: [&str; 9] = [
    "LEECH", "LEECH", "TITHE", "TITHE", "PEAT", "MOSS", "LENS", "CAIRN", "HUSK",
];

/// The wrong answers inside `n` payments of dealt boards, and how many questions they asked. Whether
/// the spell itself is listed is another question (#6761), and so is a window that it opened in vain.
fn dealt(n: u32, seed: u64) -> (Vec<Finding>, u64) {
    let (mut draw, mut found, mut asked, mut done) = (Draw(seed), vec![], 0, 0);
    while done < n {
        let size = 2 + draw.next(2);
        let mut cards: Vec<_> = (0..size).map(|_| at(DEALT[draw.next(DEALT.len())])).collect();
        // It takes 1 life, which is no cost: one of them leaves the 2 that the spell needs.
        if draw.next(2) == 0 {
            cards.push(at("BRIAR"));
        }
        let start = &STARTS[draw.next(STARTS.len())];
        let costs = costs(&cards, start, Mode::Life);
        if costs.is_empty() {
            continue;
        }
        done += 1;
        let w = walk(&cards, start, Mode::Life, costs[draw.next(costs.len())]);
        asked += w.asked;
        let inside = |f: &Finding| matches!(f.kind, "DEAD" | "HIDDEN" | "UNDONE") && f.question != "play";
        found.extend(w.found.into_iter().filter(inside));
    }
    (found, asked)
}

/// CR 119.4, 118.3, 601.2g: no listed answer takes the life the spell needs, and none that pays is
/// left out.
#[test]
fn a_window_keeps_the_life_the_spell_needs() {
    let (found, asked) = dealt(1_200, 7);
    assert!(asked > 1_500, "{asked}");
    assert!(found.is_empty(), "{}: {:#?}", found.len(), &found[..found.len().min(5)]);
}
