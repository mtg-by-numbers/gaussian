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

/// `boards`, for each of `modes`.
fn run(boards: &[Vec<usize>], modes: &[Mode]) -> (Said, Vec<String>) {
    let table = engine::Table::new(LIFE.into());
    let (mut said, mut wrong) = (Said::new(), vec![]);
    for cards in boards {
        for &mode in modes {
            wrong.extend(ask(&table, cards, mode, &mut said));
        }
    }
    (said, wrong)
}

/// CR 601.2g, 601.2h, 605.3a, 118.3, 119.4: a yes is payable and a no is not, on any two sources.
#[test]
fn the_judge_is_right_about_a_spell_not_begun_yet() {
    let (said, wrong) = run(&pairs(), &[Mode::Plain, Mode::Convoke, Mode::Sacrifice]);
    assert!(wrong.is_empty(), "{wrong:#?}");
    let right = |what: &str| said.keys().any(|k| k.contains(what));
    // The listing's own wrong answers are among them.
    assert!(right("listed=false payable=true judge=yes"), "{said:#?}");
}

/// CR 709.3, 702.34a, 702.138a, 118.9, 601.2a, 118.3: the same for one half of a split card, and
/// for a flashback and an escape, whose cards are on the stack while they are paid for; and none is
/// left without an answer.
#[test]
fn the_judge_is_right_about_a_half_a_flashback_and_an_escape() {
    let modes = [Mode::Half, Mode::Flashback, Mode::FlashbackSacrifice, Mode::Escape];
    let (said, wrong) = run(&pairs(), &modes);
    assert!(wrong.is_empty(), "{} {:#?}\n{said:#?}", wrong.len(), &wrong[..wrong.len().min(9)]);
    for m in modes {
        for answer in ["payable=true judge=yes", "payable=false judge=no"] {
            let of = |k: &String| k.starts_with(&format!("{m:?} ")) && k.contains(answer);
            assert!(said.keys().any(of), "{m:?} {answer}: {said:#?}");
        }
    }
    assert!(!said.keys().any(|k| k.contains("judge=skip")), "{said:#?}");
}
