//! Every permanent of the card-data release with a mana ability, alone on the battlefield: a spell of
//! one mana that it can pay for is offered (CR 601.2g, 605.3a; #7458). The spells are one plain
//! creature of each colour and one for generic mana, and the answer is the tool's own: it plays each
//! mana ability itself and looks whether the cast can be finished (`examples/offers/under.rs`). Skips,
//! saying so, when the release is absent.

gx_alloc::install!();

#[allow(dead_code)]
#[path = "../examples/offers/mod.rs"]
mod offers;

use gx_bench::real::Missing;
use gx_bench::real_cmdr::link::Pool;
use gx_compile::layout::{self, types};
use offers::boards::{self, Boards};

/// One creature for each of {B}, {W}, {G}, {U}, {R} and {1}.
const SPELLS: [&str; 6] = [
    "035d61a9-5ca2-4275-b8df-fcfa9f5c1b31",
    "045a9d3d-c20d-427f-a77b-0bffc6f55526",
    "04be1e69-2d5c-4931-8906-a6807b5b08ca",
    "08e6c786-d553-4c23-9137-cfad84146739",
    "099fd4b3-92fd-4b5f-bb4f-eefa6f09700c",
    "1cbcc073-1645-4d7f-98f4-7309d7b35692",
];

/// The parts the sources are split into, and the fewest sources that all of them hold together: fewer
/// means that the sweep lost its cards.
const PARTS: usize = 4;
const FLOOR: usize = 1200;

fn pool() -> Option<Pool> {
    match Pool::load() {
        Ok(p) => Some(p),
        Err(Missing::Absent) => {
            eprintln!("single_sources: SKIP: {}", gx_front::ogram::ABSENT);
            None
        }
        Err(e) => panic!("{e:?}"),
    }
}

/// The Oracle ids of the permanents that link and have a mana ability with no mana in its cost.
fn sources(pool: &Pool) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = vec![];
    for l in pool.all() {
        let Ok(row) = layout::compile(&l.card, &Default::default()) else {
            continue;
        };
        let permanent = row.types & (types::INSTANT | types::SORCERY) == 0;
        let free = |a: &layout::AbilityRow| a.mana && a.cost.iter().all(|&p| p == 0);
        if permanent && row.abilities.iter().any(free) && pool.reasons(&l.oracle_id).is_empty() {
            out.push(Box::leak(l.oracle_id.clone().into_boxed_str()));
        }
    }
    out.sort_unstable();
    out
}

/// The spells `source` pays for and the listing hides; `None` where the board does not link.
fn hidden(pool: &Pool, source: &'static str) -> Option<Vec<&'static str>> {
    let zones = [vec![source], SPELLS.to_vec(), vec![]];
    let found = boards::check(pool, &zones, 20, 300, &mut Boards::default())?;
    let under = found.iter().filter(|f| f.kind == "UNDER");
    Some(under.map(|f| f.card).collect())
}

fn sweep(part: usize) {
    let Some(pool) = pool() else {
        return;
    };
    let all = sources(&pool);
    assert!(all.len() >= FLOOR, "{} sources, fewer than {FLOOR}", all.len());
    let (mut n, mut bad) = (0, vec![]);
    for &id in all.iter().skip(part).step_by(PARTS) {
        let Some(h) = hidden(&pool, id) else {
            continue;
        };
        n += 1;
        if !h.is_empty() {
            bad.push((id, h));
        }
    }
    println!("single_sources: part {part}: {n} of {} sources", all.len());
    assert!(n * PARTS >= FLOOR, "part {part}: {n} boards of {} sources", all.len());
    assert!(bad.is_empty(), "{} sources hide a spell they pay for: {bad:?}", bad.len());
}

#[test]
fn a_source_alone_pays_for_what_is_listed_shard_a() {
    sweep(0);
}

#[test]
fn a_source_alone_pays_for_what_is_listed_shard_b() {
    sweep(1);
}

#[test]
fn a_source_alone_pays_for_what_is_listed_shard_c() {
    sweep(2);
}

#[test]
fn a_source_alone_pays_for_what_is_listed_shard_d() {
    sweep(3);
}

/// The sweep sees what it is for: with the loop in its effect read as before, each of the three hides
/// the green spell and the generic one.
#[test]
fn the_sweep_sees_a_source_that_counts_for_nothing_shard_a() {
    if !gx_state::mutant::LIVE {
        return;
    }
    let Some(pool) = pool() else {
        return;
    };
    for id in [
        "826e6a6f-3b66-4225-87ee-04e345e047b3",
        "c0d20e66-deb6-4a20-a2c1-8a79514e3792",
        "d33c3fbb-8306-4c2d-b0dd-88f12639da94",
    ] {
        let see = || hidden(&pool, id);
        let wrong = gx_state::mutant::with(Some("potential-loop-hides-the-mana"), see);
        assert!(wrong.is_some_and(|h| h.contains(&SPELLS[2])), "{id}");
    }
}
