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
    // The judge is asked about both kinds, and the listing now says the same.
    assert!(right("listed=true payable=true judge=yes"), "{said:#?}");
    assert!(right("listed=false payable=false judge=no"), "{said:#?}");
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

/// CR 601.2g: what one question of a listing may spend comes from the position alone. It is the same
/// with the permanents in any order, before a listing, after one, and on the board copied; and it is
/// less where the hand has more spells to ask about.
#[test]
fn the_part_of_a_question_is_read_from_the_board_alone() {
    let table = engine::Table::new(LIFE.into());
    for cards in pairs() {
        for hand in [0, 3] {
            let parts: Vec<_> = orders(&cards).iter().map(|o| table.parts(o, (hand, YARD))).collect();
            let [first, again, listed] = parts[0];
            assert!(first > 0 && parts.iter().all(|p| *p == [first; 3]), "{cards:?} {parts:?} {again} {listed}");
        }
    }
}

/// CR 601.2g, 702.51a: the same on larger boards where creatures help to pay, the permanents in
/// shuffled orders: what helps is written into a question after the mana abilities were read. The
/// first board needs all of its creatures, and the last source stands between them.
#[test]
fn the_judge_is_right_where_creatures_help_on_larger_boards() {
    let table = engine::Table::new(LIFE.into());
    let (mut wrong, mut asked, mut yes) = (vec![], 0u32, 0u32);
    let at = |n: &str| CARDS.iter().position(|c| c.name == n).unwrap();
    let first = ["SPIRE", "CAIRN", "DOLL", "DOLL", "WITCH"].map(at).to_vec();
    for cards in [vec![first], deal(100, 11, (4, 6))].concat() {
        let ways = pools(&cards, Mode::Convoke);
        let mut orders = vec![cards.clone(), cards.iter().rev().copied().collect()];
        orders.extend((1..cards.len()).step_by(2).map(|k| [&cards[k..], &cards[..k]].concat()));
        for cost in costs(&cards, Mode::Convoke) {
            let want = payable(&ways, cost);
            for order in &orders {
                asked += 1;
                let got = table.judged(order, cost, (Mode::Convoke, false), (HAND, YARD));
                let said = got.map(|(a, _)| a);
                yes += u32::from(said == Ok(Answer::Yes));
                if said == Ok(Answer::Yes) && !want || said == Ok(Answer::No) && want {
                    let names: Vec<_> = order.iter().map(|&c| CARDS[c].name).collect();
                    wrong.push(format!("{} {cost:?}: {said:?}", names.join(" ")));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} of {asked}: {:#?}", wrong.len(), &wrong[..wrong.len().min(9)]);
    assert!(yes > 0 && yes < asked, "{yes} of {asked}");
}
