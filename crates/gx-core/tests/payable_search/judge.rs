//! `gx_core::judge` against the player of `payable_search`: the same invented cards, positions
//! and costs, without a game. The judge may say nothing only where the payment itself feeds a
//! graveyard cost, and each plan it gives is played out.

use std::collections::{BTreeMap, BTreeSet};

use gx_core::judge::{Answer, How, Plan, Question, Take, Use, Why, Yield, judge};
use gx_state::event::mana;

use super::{Act, At, CARDS, Cost, HAND, Mode, Pips, Pool, YARD, activate, start};
use super::{costs, deal, pairs, payable, pools_from, reach_from, ty};

/// The colour index of each place of a [`Pool`].
const COLOUR: [u8; 4] = [2, 3, 4, 5];

fn word(p: Pool) -> [u32; 2] {
    let mut w = [0; 2];
    let made = (0..4).filter(|&k| p[k] > 0);
    for (w, k) in w.iter_mut().zip(made) {
        *w = mana::word(mana::key(0, COLOUR[k], mana::GENERIC), p[k]);
    }
    w
}

/// The first `keep` objects of `set`: which card of a hand went is all the same, and which one
/// of a graveyard.
fn first(set: u32, keep: u8) -> u32 {
    let there = (0..32).filter(|i| set >> i & 1 != 0);
    there.take(keep.into()).fold(0, |s, i| s | 1 << i)
}

/// The cards of a hand and of a graveyard, after the `n` permanents of a board.
fn others(n: usize) -> (u32, u32) {
    let hand = ((1u32 << HAND) - 1) << n;
    (hand, ((1u32 << YARD) - 1) << (n + usize::from(HAND)))
}

fn creatures(cards: &[usize]) -> u32 {
    of(cards, ty::CREATURE)
}
fn of(cards: &[usize], t: u16) -> u32 {
    let hit = |&q: &usize| CARDS[cards[q]].types & t != 0;
    (0..cards.len()).filter(hit).fold(0, |s, q| s | 1 << q)
}

/// The board's mana abilities, as the judge is given them; with `convoke` each creature's tap for
/// the spell too (colourless creatures: one generic pip).
fn uses(cards: &[usize], convoke: bool) -> Vec<Use> {
    let (hand, _) = others(cards.len());
    let one = |obj: usize, tag: usize, a: &Act| {
        let take = |from, how| [Take { from, n: 1, how }, Take::default()];
        let mut u = Use { obj: obj as u8, tag: tag as u8, tap: a.tap, most: 64, ..Use::default() };
        u.add = Yield { words: word(a.made), ..Yield::default() };
        match a.cost {
            Cost::None => {}
            Cost::Itself => u.leaves = true,
            Cost::Sacrifice(t) => u.takes = take(of(cards, t), How::Leave),
            Cost::TapCreature => u.takes = take(creatures(cards), How::Tap),
            Cost::Discard => u.takes = take(hand, How::Leave),
            Cost::ExileFromYard => u.takes = take(u32::MAX, How::Yard),
            Cost::TwoLife => u.life = 2,
            // The question of the engine holds these; none of the boards here has one.
            Cost::Counter | Cost::SacrificeSound | Cost::WhileSound => unreachable!(),
            Cost::SacrificeTwo | Cost::TapTwo => unreachable!(),
        }
        u
    };
    let mut out = vec![];
    for (q, &c) in cards.iter().enumerate() {
        out.extend(CARDS[c].acts.iter().enumerate().map(|(i, a)| one(q, i, a)));
        if convoke && creatures(cards) >> q & 1 != 0 {
            let add = Yield { generic: 1, ..Yield::default() };
            out.push(Use { obj: q as u8, tag: 9, tap: true, late: true, most: 1, add, ..Use::default() });
        }
    }
    out
}

/// What the spell is: one of the listing's, or one with delve.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Spell {
    Of(Mode),
    Delve,
}
const SPELLS: [Spell; 4] =
    [Spell::Of(Mode::Plain), Spell::Of(Mode::Convoke), Spell::Of(Mode::Sacrifice), Spell::Delve];

/// The pools the spell can be paid from, each with the generic pips something else pays.
fn ways(cards: &[usize], at: At, spell: Spell) -> BTreeSet<(Pool, u8)> {
    match spell {
        Spell::Of(m) => pools_from(cards, at, m),
        Spell::Delve => reach_from(cards, at).iter().map(|a| (a.pool, a.yard)).collect(),
    }
}

/// How the judge answered, by reason, and its payments: the most and all.
#[derive(Default, Debug)]
struct Count {
    by: BTreeMap<String, u32>,
    worst: u16,
    leaves: u64,
}

/// Asks about `cards` at position `at` for each cost, as every caller asks: what is used and what
/// is in the pool is in the question. `told` is the board the player is given.
fn ask(cards: &[usize], told: &[usize], at: At, spell: Spell, c: &mut Count) -> Vec<String> {
    let (uses, mut wrong) = (uses(cards, spell == Spell::Of(Mode::Convoke)), vec![]);
    let (hand, yard) = others(cards.len());
    let own = [Take { from: creatures(cards), n: 1, how: How::Leave }];
    let mut pool = [0; mana::CELLS];
    let each = (0..4).map(|k| core::array::from_fn(|i| if i == k { at.pool[k] } else { 0 }));
    each.for_each(|one| gx_core::mana::merge(&mut pool, word(one)[0]));
    let ways = ways(told, at, spell);
    let mode = if let Spell::Of(m) = spell { m } else { Mode::Plain };
    let mut asked = costs(told, mode);
    asked.push((0, 0, 0, 0));
    // What went before is in the graveyard, as many as the player counts, or gone.
    let held = first(hand, at.hand);
    let went = u32::from(at.gone) | hand & !held | yard;
    let there = first(went, at.yard);
    for cost in asked {
        let (b, r, g, n) = cost;
        let q = Question {
            pool,
            life: at.life.into(),
            total: [0, 0, b, r, g, 0, 0, n],
            admit: 0,
            uses: &uses,
            fees: &[],
            own: if mode == Mode::Sacrifice { &own } else { &[] },
            tapped: at.tapped.into(),
            gone: went & !there,
            yard: there,
            delve: if spell == Spell::Delve { u32::MAX >> (32 - cards.len() as u32) | hand | yard } else { 0 },
            given: false,
            delves: spell == Spell::Delve,
            fed: true,
            more: false,
        };
        let mut plan = Plan::NONE;
        let (got, want) = (judge(&q, &mut plan), payable(&ways, cost));
        c.worst = c.worst.max(plan.leaves);
        c.leaves += u64::from(plan.leaves);
        *c.by.entry(format!("{got:?} {want}")).or_default() += 1;
        let ok = match got {
            Answer::Yes => want,
            Answer::No => !want,
            Answer::Unknown(w) => w == Why::Fed,
        };
        let names: Vec<_> = cards.iter().map(|&c| CARDS[c].name).collect();
        let (names, t, o) = (names.join(" "), at.tapped, at.gone);
        let here = format!("{spell:?} {names} tapped {t:b} gone {o:b} pool {:?} {cost:?}", at.pool);
        if !ok {
            wrong.push(format!("{here}: judge {got:?}, by hand {want}"));
        }
        if got == Answer::Yes && ok {
            let mut thin = plan;
            thin.thin(&q);
            for p in [&plan, &thin] {
                if !played(cards, at, (spell, cost), p, &q) {
                    wrong.push(format!("{here}: no payment: {:?} own {:?}", p.steps(), p.own));
                }
            }
        }
    }
    wrong
}

/// Whether the player can carry `plan` out and then pays `cost`.
fn played(cards: &[usize], mut at: At, (spell, cost): (Spell, Pips), plan: &Plan, q: &Question<'_>) -> bool {
    let mut help = 0;
    for s in plan.steps() {
        let u = q.uses[usize::from(s.by)];
        if u.late {
            if (at.tapped | at.gone) >> u.obj & 1 != 0 {
                return false;
            }
            at.tapped |= 1 << u.obj;
            help += 1;
            continue;
        }
        let a = &CARDS[cards[usize::from(u.obj)]].acts[usize::from(u.tag)];
        let took = s.took[0];
        for _ in 0..s.times {
            let next = activate(cards, at, u.obj.into(), a).into_iter().find(|to| match a.cost {
                Cost::Sacrifice(_) => u32::from(to.gone ^ at.gone) == took,
                Cost::TapCreature => {
                    let me = u32::from(a.tap) << u.obj;
                    u32::from(to.tapped ^ at.tapped) == took | me
                }
                _ => true,
            });
            let Some(to) = next else { return false };
            at = to;
        }
    }
    let left = |x: u32| x.count_ones() == 1 && x & creatures(cards) & !u32::from(at.gone) == x;
    let help = if spell == Spell::Delve { at.yard } else { help };
    let pays = payable(&[(at.pool, help)].into(), cost);
    pays && (spell != Spell::Of(Mode::Sacrifice) || left(plan.own[0]))
}

fn run(boards: &[Vec<usize>], everywhere: bool) -> Count {
    let (mut c, mut wrong) = (Count::default(), vec![]);
    for cards in boards {
        let all = || reach_from(cards, start()).into_iter().collect();
        let from: Vec<At> = if everywhere { all() } else { vec![start()] };
        for (at, spell) in from.into_iter().flat_map(|at| SPELLS.map(|m| (at, m))) {
            wrong.extend(ask(cards, cards, at, spell, &mut c));
        }
    }
    println!("{} boards: {c:?}", boards.len());
    let some = wrong[..wrong.len().min(20)].join("\n");
    assert!(wrong.is_empty(), "{} wrong:\n{some}", wrong.len());
    c
}

/// CR 601.2g, 601.2h, 605.3a, 118.3 (#6704): the judge and the player agree on every pair, from
/// every position the player reaches (the mana window's question, and automatic payment's).
#[test]
fn the_judge_agrees_on_every_pair_at_every_step() {
    let c = run(&pairs(), true);
    assert!(c.by["Yes true"] > 5_000 && c.by["No false"] > 2_000, "{c:?}");
}

/// CR 601.2g, 601.2h, 605.3a, 118.3 (#6704): and on three to five sources.
#[test]
fn the_judge_agrees_on_up_to_five_sources() {
    let c = run(&deal(100, 2, (3, 5)), false);
    assert!(c.by["Yes true"] > 2_000 && c.by["No false"] > 1_000, "{c:?}");
}

/// The comparison sees a judge that is wrong each way: here the player is told of one creature
/// fewer, then of one more, than the judge.
#[test]
fn a_judge_that_is_wrong_is_found() {
    let at = |n: &str| CARDS.iter().position(|c| c.name == n).unwrap();
    let (one, two) = ([at("PLINTH"), at("HUSK")], [at("PLINTH"), at("HUSK"), at("HUSK")]);
    let (mut c, sac) = (Count::default(), Spell::Of(Mode::Sacrifice));
    assert_eq!(ask(&two, &two, start(), sac, &mut c), Vec::<String>::new());
    let wrong = ask(&two, &one, start(), sac, &mut c).join("\n");
    assert!(wrong.contains("judge Yes, by hand false"), "{wrong}");
    let wrong = ask(&one, &two, start(), sac, &mut c).join("\n");
    assert!(wrong.contains("judge No, by hand true"), "{wrong}");
}

/// CR 601.2g: a question whose abilities of one object stand apart is not answered, whatever it
/// asks: never with a no.
#[test]
fn a_question_with_an_objects_uses_apart_is_not_answered() {
    let at = |n: &str| CARDS.iter().position(|c| c.name == n).unwrap();
    let cards = [at("MOSS"), at("PEAT"), at("KILN")];
    let sorted = uses(&cards, true);
    let mut late = sorted.clone();
    late.sort_by_key(|u| u.late);
    for (uses, apart) in [(&sorted, false), (&late, true)] {
        for n in 0..6 {
            let q = Question {
                pool: [0; mana::CELLS],
                life: 3,
                total: [0, 0, 0, 0, 0, 0, 0, n],
                admit: 0,
                uses,
                fees: &[],
                own: &[],
                tapped: 0,
                gone: 0,
                yard: 0,
                delve: 0,
                given: false,
                delves: false,
                fed: false,
                more: false,
            };
            let mut plan = Plan::NONE;
            let got = judge(&q, &mut plan);
            assert_eq!(got == Answer::Unknown(Why::Apart), apart, "{n}: {got:?}");
        }
    }
}

/// A longer run, `GX_PAY_BOARDS` boards of `GX_PAY_MIN` to `GX_PAY_MAX` cards from `GX_PAY_SEED`:
/// what it answers and how many payments it asks about. Over the budget is printed, not wrong.
#[test]
#[ignore = "minutes"]
fn a_larger_judge_search() {
    let var = |k: &str, d: u64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (boards, seed) = (var("GX_PAY_BOARDS", 300), var("GX_PAY_SEED", 3));
    let (mut c, mut wrong) = (Count::default(), vec![]);
    for cards in deal(boards as usize, seed, (var("GX_PAY_MIN", 5), var("GX_PAY_MAX", 6))) {
        for spell in SPELLS {
            wrong.extend(ask(&cards, &cards, start(), spell, &mut c));
        }
    }
    wrong.retain(|w| !w.contains("Unknown(Budget)"));
    println!("{c:?}");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
