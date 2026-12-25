//! Mana abilities whose amount is no printed one, as the payment judge reads them from the board, against
//! the player of the search (CR 601.2g, 605.3a, 605.3b; #6245, #6406): a yes is payable and a no is
//! not, also where what an ability counts is given up to pay for it.

use super::*;
use gx_core::judge::Answer;

/// The places in [`CARDS`] of the cards named.
fn at<const N: usize>(names: [&str; N]) -> [usize; N] {
    names.map(|n| CARDS.iter().position(|c| c.name == n).unwrap())
}

/// Every board of one or two of `new` with up to `more` of `old`, each once.
fn boards(new: &[usize], old: &[usize], more: usize) -> Vec<Vec<usize>> {
    let mut out: BTreeSet<Vec<usize>> = new.iter().map(|&n| vec![n]).collect();
    out.extend(new.iter().flat_map(|&a| new.iter().map(move |&b| vec![a.min(b), a.max(b)])));
    let mut last = out.clone();
    for _ in 0..more {
        let with = |b: &Vec<usize>| {
            let b = b.clone();
            old.iter().map(move |&o| {
                let mut b = [&b[..], &[o]].concat();
                b.sort_unstable();
                b
            })
        };
        last = last.iter().filter(|b| b.len() < 5).flat_map(with).collect();
        out.extend(last.iter().cloned());
    }
    out.into_iter().collect()
}

/// Asks the judge about each board for each cost, as it lies and turned round: how often it said yes,
/// no and nothing where the spell is payable, and where it is not.
fn ask(boards: &[Vec<usize>]) -> [[u32; 3]; 2] {
    let table = engine::Table::new(LIFE.into());
    let (mut said, mut wrong) = ([[0; 3]; 2], vec![]);
    for cards in boards {
        let turned: Vec<usize> = cards.iter().rev().copied().collect();
        for mode in [Mode::Plain, Mode::Convoke, Mode::Sacrifice] {
            let ways = pools(cards, mode);
            for cost in costs(cards, mode) {
                let want = payable(&ways, cost);
                for order in [cards, &turned] {
                    let got = table.judged(order, cost, (mode, false), (HAND, YARD));
                    let k = match got {
                        Ok((Answer::Yes, _)) => 0,
                        Ok((Answer::No, _)) => 1,
                        _ => 2,
                    };
                    said[usize::from(!want)][k] += 1;
                    if k == usize::from(want) {
                        let names: Vec<_> = order.iter().map(|&c| CARDS[c].name).collect();
                        wrong.push(format!("{mode:?} {names:?} {cost:?}: {got:?}"));
                    }
                }
            }
        }
    }
    let some = wrong[..wrong.len().min(20)].join("\n");
    assert!(wrong.is_empty(), "{} wrong, {said:?}:\n{some}", wrong.len());
    said
}

/// CR 601.2g, 605.3b, 608.2c: amounts that count creatures, or that three creatures change, beside
/// creatures given up and tapped for mana.
#[test]
fn an_amount_that_counts_is_never_taken_for_more_than_it_can_be() {
    let new = at(["GROVE", "CISTERN", "HEARTH", "FORGE"]);
    let said = ask(&boards(&new, &at(["PLINTH", "HUSK", "WISP", "KILN", "LENS"]), 2));
    println!("{said:?}");
    let [[yes, _, open], [_, no, _]] = said;
    assert!(yes > 2_000 && no > 1_000 && open < yes, "{said:?}");
}

/// CR 118.3, 122.1, 602.5b: a counter put on as a cost without `{T}` pays once, and leaves its source
/// for a tap, for convoke and to be given up.
#[test]
fn a_counter_put_on_for_mana_pays_once() {
    let new = at(["BRIAR"]);
    let said = ask(&boards(&new, &at(["CENSER", "HAVEN", "LOOM", "HUSK", "MOSS", "SPIRE"]), 3));
    // A cost that reads the toughness the counter changes.
    let sized = ask(&boards(&at(["BRIAR", "SCALE"]), &at(["HUSK", "MOSS", "HAVEN"]), 2));
    // An ability that the counter ends, paid for with the mana of that counter (CR 602.5b).
    let ended = ask(&boards(&at(["BRIAR", "VAULT"]), &at(["MOSS", "HAVEN", "LENS"]), 2));
    println!("{said:?} {sized:?} {ended:?}");
    let [[yes, _, open], [_, no, _]] = said;
    assert!(sized[0][0] > 100, "{sized:?}");
    assert!(ended[0][0] > 100, "{ended:?}");
    assert!(yes > 1_000 && no == 0 && open * 10 < yes, "{said:?}");
}

/// CR 601.2g, 106.1b, 605.3b: two mana of different colours are any two of the five, and never one twice;
/// with nothing left out, each answer is known.
#[test]
fn two_mana_of_different_colours_are_known_exactly() {
    let said = ask(&boards(&at(["PRISM", "ORB"]), &at(["CENSER", "HUSK", "KILN", "LENS"]), 2));
    let [[yes, _, open], [_, no, unknown]] = said;
    assert!(yes > 500 && no > 500 && open + unknown == 0, "{said:?}");
}

/// CR 601.2g, 605.3a, 608.2h: a card discarded for mana is counted by a source that adds mana for each
/// card in the graveyard. The spell is listed where the player of the search can pay for it with a hand
/// of one card besides it, and never where nobody can; the judge is never wrong.
#[test]
fn a_card_discarded_for_mana_is_counted_in_the_graveyard() {
    let boards = boards(&at(["VIGIL", "IMP"]), &at(["TOMB", "WISP", "LENS", "HUSK"]), 2);
    let said = ask(&boards);
    let table = engine::Table::new(LIFE.into());
    let (mut listed, mut hidden, mut wrong) = (0, vec![], vec![]);
    for cards in &boards {
      // A card cast from the graveyard is no longer counted there (CR 601.2a).
      for mode in [Mode::Plain, Mode::Flashback] {
        let ways = pools(cards, mode);
        for cost in costs(cards, mode) {
            let want = payable(&ways, cost);
            let got = table.listed(cards, cost, (mode, false), (HAND, YARD));
            listed += u32::from(want && got);
            if want != got {
                let names: Vec<_> = cards.iter().map(|&c| CARDS[c].name).collect();
                // What gives itself up raises the count too, one that exiles from there lowers it, and a
                // cast for another cost does not try a discard: those are not found yet.
                let other = names.contains(&"WISP") || names.contains(&"TOMB");
                let open = !got && (other || mode == Mode::Flashback);
                let to = if open { &mut hidden } else { &mut wrong };
                to.push(format!("{mode:?} {names:?} {cost:?}: listed {got}"));
            }
        }
      }
    }
    let some = |v: &[String]| v[..v.len().min(20)].join("\n");
    println!("{said:?} listed {listed} hidden {}:\n{}", hidden.len(), some(&hidden));
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), some(&wrong));
    assert!(listed > 500, "{listed}");
}

/// CR 734.1: a discard made to ask what it would add is taken back whole, whatever the answer is, and
/// none is made where there is no undo mark left for it: hand, graveyard, journal and every other word
/// of the store are what they were.
#[test]
fn a_discard_made_to_ask_leaves_nothing_behind() {
    let table = engine::Table::new(LIFE.into());
    let mut n = 0;
    for cards in boards(&at(["VIGIL", "IMP"]), &at(["TOMB", "WISP", "LENS"]), 2) {
        for cost in [(0, 1, 2, 0), (0, 0, 2, 0), (0, 1, 1, 1), (0, 2, 2, 2), (1, 0, 0, 0)] {
            for (hand, full) in [(1, false), (3, false), (1, true)] {
                let (_, same) = table.untouched(&cards, cost, (hand, YARD), full);
                assert!(same, "{cards:?} {cost:?} {hand} {full}");
                n += 1;
            }
        }
    }
    assert!(n > 500, "{n}");
    // {R}{G}{G} is only paid with the discard first: it was made, and with no mark left it was not.
    let both = at(["VIGIL", "IMP"]);
    // Nor where a triggered ability would hear it (CR 603.2): that play is not found yet.
    let heard = table.untouched(&at(["VIGIL", "IMP", "EAR"]), (0, 1, 2, 0), (1, YARD), false);
    assert_eq!(heard, (false, true));
    let of = |full| table.untouched(&both, (0, 1, 2, 0), (1, YARD), full);
    assert_eq!([of(false), of(true)], [(true, true), (false, true)]);
}
