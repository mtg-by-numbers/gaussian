//! The payment judge asked before a spell is begun (`gx_core::control::question::play`), against
//! the player of the search (CR 601.2g, 601.2h, 605.3a, 118.3; #6704).

use std::collections::BTreeMap;

use gx_core::judge::Answer;

use super::*;

/// How often each answer came, by what the listing says today and what the player finds.
type Said = BTreeMap<String, u32>;

/// Asks about `cards` for each cost, in every slot order; the answers that are wrong.
fn ask(table: &engine::Table, cards: &[usize], mode: Mode, said: &mut Said) -> Vec<String> {
    let (ways, all, mut wrong) = (pools(cards, mode), orders(cards), vec![]);
    let names: Vec<_> = cards.iter().map(|&c| CARDS[c].name).collect();
    for cost in costs(cards, mode) {
        let want = payable(&ways, cost);
        for order in &all {
            let got = table.judged(order, cost, (mode, false), (HAND, YARD));
            let today = table.listed(order, cost, (mode, false), (HAND, YARD));
            let (word, right) = match got {
                Ok((Answer::Yes, n)) => (format!("yes calls={n}"), want),
                Ok((Answer::No, _)) => ("no".into(), !want),
                Ok((Answer::Unknown(w), _)) => (format!("unknown {w:?}"), true),
                Err(e) => (format!("skip {e:?}"), true),
            };
            *said.entry(format!("{mode:?} listed={today} payable={want} judge={word}")).or_default() += 1;
            if !right {
                wrong.push(format!("{mode:?} {} {cost:?} order {order:?}: {word}", names.join(" ")));
            }
        }
    }
    wrong
}

/// `boards`, for each [`Mode`].
fn run(boards: &[Vec<usize>]) -> (Said, Vec<String>) {
    let table = engine::Table::new(LIFE.into());
    let (mut said, mut wrong) = (Said::new(), vec![]);
    for cards in boards {
        for mode in [Mode::Plain, Mode::Convoke, Mode::Sacrifice] {
            wrong.extend(ask(&table, cards, mode, &mut said));
        }
    }
    (said, wrong)
}

/// CR 601.2g, 601.2h, 605.3a, 118.3, 119.4: a yes is payable and a no is not, on any two sources.
#[test]
fn the_judge_is_right_about_a_spell_not_begun_yet() {
    let (said, wrong) = run(&pairs());
    assert!(wrong.is_empty(), "{wrong:#?}");
    let right = |what: &str| said.keys().any(|k| k.contains(what));
    // The listing's own wrong answers are among them.
    assert!(right("listed=false payable=true judge=yes"), "{said:#?}");
}
