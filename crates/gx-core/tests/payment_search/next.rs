//! [`search_next`] against the slow search: what is still payable once a step is taken, with abilities
//! under way (CR 601.2g, 602.2b, 605.3a, 605.3c).
//!
//! On every dealt table each step that can be taken is the first one: a row, with each thing it can pick,
//! or paid for from the pool. And each ability with a mana cost is under
//! way, alone and beneath another one.

use gx_core::payment::search::{Ask, First, Next, Told, search_next};
use gx_core::payment::step::bit;
use gx_core::payment::table::{Row, Seat, State, flag};

use super::slow::Place;
use super::*;

/// One question about a table: the step that is taken, what is under way, and the same for the slow
/// search.
#[derive(Clone, Debug)]
struct Case {
    first: Option<First>,
    begun: Vec<u64>,
    from: Vec<Place>,
    /// The step is out of the records.
    open: bool,
}

/// The rows of the ability of `r`.
fn rows_of(t: &Table, r: &Row) -> u64 {
    let mine = |q: &Row| (q.obj, q.ability) == (r.obj, r.ability);
    let all = t.seat.rows().iter().enumerate();
    all.filter(|q| mine(q.1)).fold(0, |m, (i, _)| m | 1 << i)
}

/// The steps that can be taken now.
fn firsts(t: &Table, ask: &Ask) -> Vec<Case> {
    let (seat, s, mut out) = (&t.seat, &t.state, Vec::new());
    let case = |first, from: Vec<State>| Case {
        first: Some(first),
        begun: Vec::new(),
        from: from.into_iter().map(|s| (s, Vec::new())).collect(),
        open: false,
    };
    for (i, r) in seat.rows().iter().enumerate() {
        if slow::helps(seat, r) || !seat.can(r, s) || t.taps_only && !r.only_taps() {
            continue;
        }
        if r.fee != 0 {
            // What pays for it is in the pool.
            let mut from = Vec::new();
            let open = slow::uses(ask, s, r, &mut from);
            let (rows, with) = (1 << i, 0);
            out.push(Case {
                open,
                ..case(First { rows, with }, from)
            });
            continue;
        }
        let can = seat.can_pick(r, s);
        let withs = (0..32).map(|x| 1u32 << x).filter(|x| r.n != 0 && can & x != 0);
        for with in withs.chain([0]) {
            let all = slow::choices(can, r.n.into()).into_iter();
            let picks: Vec<_> = all.filter(|p| p & with == with).collect();
            let mut from = Vec::new();
            for &p in picks.iter().filter(|&&p| !seat.open(r, p)) {
                let mut q = *s;
                seat.make(r, p, &mut q);
                from.extend(slow::adds(ask, q, r));
            }
            let open = picks.iter().any(|&p| seat.open(r, p));
            let rows = 1 << i;
            out.push(Case {
                open,
                ..case(First { rows, with }, from)
            });
        }
    }
    out
}

/// The abilities that can be under way, alone and one inside another.
fn under_way(t: &Table) -> Vec<Case> {
    let rows = || (0u8..).zip(t.seat.rows());
    let can = |r: &Row| r.fee != 0 && t.seat.can(r, &t.state) && !t.taps_only;
    let id = |r: &Row| (r.obj, r.ability);
    let lone = |r: &Row| rows_of(t, r).count_ones() == 1;
    let mut lists = Vec::new();
    for (i, r) in rows().filter(|r| can(r.1) && lone(r.1)) {
        lists.push(vec![i]);
        let others = rows().filter(|q| can(q.1) && lone(q.1) && id(q.1) != id(r));
        lists.extend(others.map(|q| vec![i, q.0]));
    }
    let case = |begun: Vec<u8>| Case {
        first: None,
        begun: begun.iter().map(|i| 1 << i).collect(),
        from: vec![(t.state, begun)],
        open: false,
    };
    lists.into_iter().map(case).collect()
}

/// What is wrong with the answer to `c`, if anything; and the two answers.
fn asked(t: &Table, c: &Case) -> (Option<String>, Option<Slow>, Told) {
    let play = t.play();
    let ask = t.ask(&play);
    let next = Next {
        first: c.first,
        begun: &c.begun,
        ..Next::NONE
    };
    let told = search_next(&ask, &next, None);
    let most = number("GX_PAY_MOST", 10_000) as usize;
    let slow = match slow::answer_from(&ask, &c.from, most) {
        Some(Slow::Not) if c.open => Some(Slow::Open),
        s => s,
    };
    let fine = match (slow, told.answer) {
        (Some(Slow::Paid), Answer::Yes) | (Some(Slow::Not), Answer::No) | (None, _) => true,
        (Some(Slow::Open), Answer::Limit(Why::Open)) => true,
        // What a row that stands for several abilities says of one begun early.
        (_, Answer::Limit(Why::Open)) => t.crowded() || vague(t) || more(t) || c.open,
        (_, Answer::Limit(_)) => true,
        _ => false,
    };
    let bad = || format!("slow {slow:?}, fast {told:?}");
    ((!fine).then(bad), slow, told)
}

fn all(deal: impl Fn(u64, u8) -> Table) {
    let (first, n) = (number("GX_PAY_SEED", 0), number("GX_PAY_TABLES", 1_500));
    // For a first step, for one ability under way and for two: paid, not, a limit where the slow search
    // knows it.
    let mut seen = [[0u32; 3]; 3];
    for seed in first..first + n {
        let t = deal(seed, 5);
        let play = t.play();
        let mut cases = firsts(&t, &t.ask(&play));
        cases.extend(under_way(&t));
        for c in &cases {
            let (bad, slow, told) = asked(&t, c);
            if let Some(e) = bad {
                panic!(
                    "table {seed}: {e}\n{:?} under way {:x?}\n{t}",
                    c.first, c.begun
                );
            }
            let row = &mut seen[c.begun.len()];
            match (slow, told.answer) {
                (Some(Slow::Paid), Answer::Yes) => row[0] += 1,
                (Some(Slow::Not), Answer::No) => row[1] += 1,
                (Some(Slow::Paid | Slow::Not), _) => row[2] += 1,
                _ => {}
            }
        }
    }
    println!("{n} tables: paid, not, not known, for a first step, one under way, two: {seen:?}");
    for [paid, not, limit] in seen {
        assert!(
            paid > 100 && not > 100 && limit <= (paid + not) / 10,
            "{seen:?}"
        );
    }
}

#[test]
fn it_says_what_is_left_after_a_step() {
    all(Table::deal);
}

#[test]
fn it_says_so_on_rare_tables() {
    all(Table::rare);
}

/// The same with one ability under way on tables of which some steps are not in the records, but made by
/// somebody who knows them: they can give up its source (CR 113.7a, 602.2b, 605.3a).
#[test]
fn it_goes_on_with_an_ability_under_way() {
    let (first, n) = (number("GX_PAY_SEED", 0), number("GX_PAY_TABLES", 1_500));
    let most = number("GX_PAY_MOST", 10_000) as usize;
    // Paid and not, with steps made by the rules; not known.
    let mut seen = [0u32; 3];
    for seed in first..first + n {
        let (t, marks) = open::deal(seed);
        for c in under_way(&t).iter().filter(|c| c.begun.len() == 1) {
            let play = t.play();
            let Some(slow) = slow::answer_from(&t.ask(&play), &c.from, most) else {
                continue;
            };
            for fresh in [false, true] {
                let (told, made) = open::ask_next(&t, marks, &c.begun, fresh);
                let place = match (slow, told.answer) {
                    (Slow::Paid, Answer::Yes) => 0,
                    (Slow::Not, Answer::No) => 1,
                    (_, Answer::Limit(_)) => 2,
                    (slow, told) => panic!(
                        "table {seed}: slow {slow:?}, fast {told:?}\n{marks:x?} under way {:x?}, {fresh}\n{t}",
                        c.begun
                    ),
                };
                seen[place] += u32::from(made != 0 || place == 2);
            }
        }
    }
    println!("{n} tables, one under way: paid, not, not known: {seen:?}");
    assert!(seen[0] > 20 && seen[1] > 20, "{seen:?}");
}

/// An ability under way is paid for before the play is, also where the pool pays already.
#[test]
fn a_play_is_not_paid_with_an_ability_under_way() {
    let mut t = Table::deal(0, 1);
    (t.seat, t.own, t.plain) = (Seat::NONE, Vec::new(), Vec::new());
    (t.total, t.life, t.energy, t.delve, t.keep) = ([0; 8], 0, 0, 0, 0);
    t.taps_only = false;
    (t.seat.objs, t.seat.rows, t.seat.fees) = (1, 1, 1);
    (t.seat.field, t.state) = (bit(0), State::default());
    t.state.field = bit(0);
    t.seat.fee[0].pips[0] = 1;
    t.seat.row[0] = Row {
        fee: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    let play = t.play();
    let said = |begun: &[u64]| {
        let next = Next { begun, ..Next::NONE };
        search_next(&t.ask(&play), &next, None).answer
    };
    assert_eq!((said(&[]), said(&[1])), (Answer::Yes, Answer::No));
}
