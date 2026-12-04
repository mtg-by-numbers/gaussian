//! The Commander search sim (`gx-bench::transition::n4::SimCmdr`): the mark
//! and fork children give the same per-simulation leaf over every root at
//! D = 8 and D = 32, every root store is live byte for live byte before and
//! after a run, and the measured body allocates nothing while armed. The
//! plain sim's own guarantees are pinned by `docs/bench/methods.md`; this row
//! is report-only and has no gate, so this test is its guard.

gx_alloc::install!();

use gx_bench::transition::n4::{Child, Leaf, SIM_PER_ROOT, SimCmdr, St, sim_at};

/// What a leaf must agree on across the two children: the fork names no mark
/// buffer bytes saved, so `saved` is left out on purpose.
fn same(a: &Leaf, b: &Leaf) -> bool {
    a.life == b.life && a.over == b.over && a.common == b.common && a.posed == b.posed
}

#[test]
fn mark_and_fork_agree_over_every_root_and_every_store_stays_live() {
    let Some(mut s) = SimCmdr::new().unwrap_or_else(|e| panic!("{e:?}")) else {
        println!("search_sim_cmdr: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let roots = s.roots();
    assert!(roots > 0, "the Commander game gave no root");
    let sims = roots * SIM_PER_ROOT as usize;
    let before: Vec<Box<St>> = (0..roots)
        .map(|r| Box::new(*s.root_store(r).unwrap()))
        .collect();

    // `Vec::with_capacity` once, so the loop below only pushes: an
    // allocation while armed is a failure.
    let mut mark: Vec<Leaf> = Vec::with_capacity(sims);
    let mut fork: Vec<Leaf> = Vec::with_capacity(sims);
    let armed = gx_alloc::check::arm();
    let mut res = Ok(());
    'depths: for depth in [8u32, 32, 48] {
        for how in [Child::Mark, Child::Fork] {
            let dst = if how == Child::Mark {
                &mut mark
            } else {
                &mut fork
            };
            dst.clear();
            for i in 0..sims as u64 {
                let (r, j) = sim_at(i, roots);
                match s.sim(r, j, depth, how) {
                    Ok(leaf) => dst.push(leaf),
                    Err(e) => {
                        res = Err(e);
                        break 'depths;
                    }
                }
            }
        }
        for (i, (a, b)) in mark.iter().zip(fork.iter()).enumerate() {
            assert!(
                same(a, b),
                "D = {depth}, simulation {i}: mark {a:?} fork {b:?}"
            );
        }
        assert!(
            mark.iter().any(|l| l.common > 0),
            "D = {depth}: no rollout decision was answered"
        );
    }
    let allocs = armed.disarm();
    s.release();
    if let Err(e) = res {
        panic!("search_sim_cmdr: {e:?}");
    }
    assert_eq!(allocs, 0, "the measured body allocated");
    for (r, b) in before.iter().enumerate() {
        let g = s.root_store(r).expect("root store");
        assert!(SimCmdr::live_eq(g, b), "root {r} came back changed");
    }
}
