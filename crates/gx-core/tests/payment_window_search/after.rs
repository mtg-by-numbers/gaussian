//! What the payment judge says after every step of a payment, planned or not, held against the
//! player that knows only the rules (CR 119.4, 601.2g, 601.2h): a yes where nothing pays any more, or
//! a no where something does, is wrong.

use gx_core::control::{DecisionKind, Topic};
use gx_core::judge::Answer;
use gx_core::legal::operand::{self, Action};

use super::engine::{Payment, Seen, Spot};
use super::player::{Ask, At, Bill};
use super::{Cost, Draw, Mode, Pips, STARTS, at, costs, first};

/// What a board draws from: sources that cost life, or take it, and what they pay with.
const DEALT: [&str; 14] = [
    "LEECH", "LEECH", "TITHE", "TITHE", "BRIAR", "THORN", "KEY", "LEVY", "HAVEN", "PEAT", "MOSS",
    "LENS", "CAIRN", "HUSK",
];
const MODES: [Mode; 4] = [Mode::Plain, Mode::Life, Mode::Sacrifice, Mode::Relic];

/// The answers of the judge: those counted, and the wrong ones.
#[derive(Default)]
struct Told {
    yes: u32,
    no: u32,
    unknown: u32,
    wrong: Vec<String>,
}

fn after(seen: Seen, cost: Pips) -> At {
    At {
        tapped: seen.tapped,
        gone: seen.gone,
        hand: seen.hand,
        yard: seen.yard,
        life: seen.life,
        marks: seen.marks,
        free: seen.free,
        bound: seen.bound,
        ..first(&STARTS[0], cost)
    }
}

/// Which of the listed answers to give; `None` to stop.
type Pick<'a> = dyn FnMut(&mut Payment, &Spot, &[u32]) -> Option<usize> + 'a;

/// Plays one payment by answers that `pick` takes from the list, and asks the judge at each window.
fn play(
    b: (&[usize], usize, Mode),
    cost: Pips,
    forgets: Option<Cost>,
    pick: &mut Pick,
    told: &mut Told,
) {
    let (cards, start, mode) = b;
    let bill = Bill { cards, mode, fixed: false };
    let (mut play, mut spot) = Payment::new(cards, cost, mode, &STARTS[start]);
    let begins = |&c: &u32| matches!(operand::decode(c), Action::Cast { .. } | Action::Activate { .. });
    let Some(i) = play.list(&mut spot).iter().position(begins) else {
        return;
    };
    spot = play.answer(&spot, i);
    // A run of steps that change nothing ends here.
    for _ in 0..24 {
        if spot.asked.kind == DecisionKind::Priority {
            return;
        }
        if spot.asked.topic == Topic::Mana {
            let now = after(play.seen(&spot), cost);
            // The window lists no answer that loses, so a no needs a board that no answer leads to:
            // the same one with one permanent more tapped.
            let up = |&p: &u8| (now.tapped | now.gone) >> p & 1 == 0;
            let more = (0..cards.len() as u8).filter(up);
            for tapped in std::iter::once(None).chain(more.map(Some)) {
                let at = At { tapped: now.tapped | tapped.map_or(0, |p| 1 << p), ..now };
                let pays = bill.finishes(at)[&(at, Ask::Window)];
                let says = play.says(&mut spot, forgets, tapped);
                match says {
                    Some(Answer::Yes) => told.yes += 1,
                    Some(Answer::No) => told.no += 1,
                    _ => told.unknown += 1,
                }
                if matches!((says, pays), (Some(Answer::Yes), false) | (Some(Answer::No), true)) {
                    let said = super::plan::said(cards, start, mode, cost);
                    told.wrong.push(format!("{said} {at:?}: {says:?}"));
                }
            }
        }
        let list = play.list(&mut spot);
        let Some(i) = pick(&mut play, &spot, &list) else {
            return;
        };
        spot = play.answer(&spot, i);
    }
}

/// `n` dealt boards, each with two costs, and three payments of each by answers drawn.
fn dealt(n: u64, seed: u64, forgets: Option<Cost>) -> Told {
    let (mut draw, mut told) = (Draw(seed), Told::default());
    for _ in 0..n {
        let size = 3 + draw.next(2);
        let cards: Vec<_> = (0..size).map(|_| at(DEALT[draw.next(DEALT.len())])).collect();
        let (start, mode) = (draw.next(STARTS.len()), MODES[draw.next(MODES.len())]);
        let costs = costs(&cards, &STARTS[start], mode);
        for _ in 0..costs.len().min(2) {
            let cost = costs[draw.next(costs.len())];
            for _ in 0..3 {
                let mut pick = |_: &mut Payment, _: &Spot, list: &[u32]| {
                    let ends = |&&i: &&usize| matches!(operand::decode(list[i]), Action::Done | Action::Abandon);
                    let on: Vec<_> = (0..list.len()).collect();
                    let on: Vec<_> = on.iter().filter(|i| !ends(i)).collect();
                    (!on.is_empty()).then(|| *on[draw.next(on.len())])
                };
                play((&cards, start, mode), cost, forgets, &mut pick, &mut told);
            }
        }
    }
    let (n, w) = (told.yes + told.no + told.unknown, told.wrong.len());
    println!("{n} windows: {} yes, {} no, {} not known; {w} wrong", told.yes, told.no, told.unknown);
    told
}

/// CR 119.4: a spell costs 2 life and {B}{G}, and there is 3 life. The land that makes {B}{B} for 2
/// life would leave 1, too little for the spell: the window does not list it, and the judge knows
/// that the rest pays.
#[test]
fn life_that_the_spell_s_own_cost_needs_is_not_offered_to_a_mana_ability() {
    let cards = ["LEECH", "HUSK", "BRIAR"].map(at);
    let (mut told, mut listed) = (Told::default(), vec![]);
    let mut pick = |p: &mut Payment, _: &Spot, list: &[u32]| {
        listed.extend(list.iter().filter_map(|&c| match operand::decode(c) {
            Action::Mana { slot, .. } => p.place(slot),
            _ => None,
        }));
        None
    };
    play((&cards, 1, Mode::Life), (1, 0, 1, 0), None, &mut pick, &mut told);
    // As it is, and with each permanent tapped besides: without the creature nothing makes {B} and {G}.
    assert_eq!((told.yes, told.no, told.unknown), (3, 1, 0), "{:?}", told.wrong);
    assert!(told.wrong.is_empty(), "{:?}", told.wrong);
    assert_eq!(listed, [2], "the creature alone");
}

/// CR 119.4, 601.2g, 601.2h: no answer on dealt boards is wrong, after any step.
#[test]
fn no_answer_of_the_judge_is_wrong_after_any_step() {
    let told = dealt(super::plan::var("GX_AFTER_BOARDS", 400), super::plan::var("GX_AFTER_SEED", 5), None);
    assert!(told.yes > 300 && told.no > 300, "{} yes, {} no", told.yes, told.no);
    assert!(told.unknown * 4 < told.yes, "{} not known", told.unknown);
    assert!(told.wrong.is_empty(), "{}:\n{}", told.wrong.len(), told.wrong.join("\n"));
}

/// The same finds a question that leaves out the life a mana ability costs.
#[test]
fn a_question_without_a_life_cost_gives_wrong_answers() {
    let told = dealt(400, 5, Some(Cost::TwoLife));
    assert!(told.wrong.len() > 20, "{}", told.wrong.len());
}

/// CR 702.51a, 119.4: {B}{B}{G}{1} with convoke, {B} in the pool, 3 life. Once both creatures of two
/// colours are tapped to help, a third may help too, and the land that costs 2 life may add any
/// colour: no plan loses life, for the creature that loses some for mana is only tapped to help.
#[test]
fn a_creature_tapped_to_help_does_not_lose_the_life_its_mana_ability_would() {
    let cards = ["TWIN", "TWIN", "BRIAR", "DOLL", "TITHE"].map(at);
    let (mut play, mut spot) = Payment::new(&cards, (2, 0, 1, 1), Mode::Convoke, &STARTS[1]);
    let mut take = |spot: &mut Spot, want: &dyn Fn(&Payment, &Spot, Action) -> bool| {
        let list = play.list(spot);
        let i = list.iter().position(|&c| want(&play, spot, operand::decode(c))).unwrap();
        let n = list.len();
        *spot = play.answer(spot, i);
        n
    };
    let help = |_: &Payment, s: &Spot, a: Action| {
        s.asked.topic == Topic::Mana && matches!(a, Action::Choose { .. })
    };
    let mana = |p: &Payment, slot: u16| p.place(slot) == Some(4);
    take(&mut spot, &|_, _, a| matches!(a, Action::Cast { .. }));
    take(&mut spot, &help);
    take(&mut spot, &|_, _, a| matches!(a, Action::Choose { .. }));
    take(&mut spot, &|_, _, a| matches!(a, Action::Choose { .. }));
    take(&mut spot, &|_, _, a| matches!(a, Action::Done));
    take(&mut spot.clone(), &help);
    take(&mut spot, &|p, _, a| matches!(a, Action::Mana { slot, .. } if mana(p, slot)));
    let colours = take(&mut spot, &|_, _, a| matches!(a, Action::Choose { .. }));
    assert_eq!(colours, 3);
}
