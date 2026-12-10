//! The tree at a budget (`gx-bench::transition::n4`'s `search_tree.rs`): each
//! report-only row runs its units, two report runs print the same hashes, a
//! second run at one budget allocates nothing, and the sixteen roots at 64
//! simulations refuse nothing and stall nowhere. The rows are report-only and
//! in no gate, so this test is their guard.

gx_alloc::install!();

use gx_bench::suite;
use gx_bench::transition::n4::{
    Reuse, TreeCmdr, absent, search_tree_cmdr_report, search_tree_cmdr_reuse,
    search_tree_cmdr_roots,
};

/// Serialises the allocation test against every other test: the `search.node`
/// scope counters it reads are process-wide, not per thread.
static GATE: std::sync::RwLock<()> = std::sync::RwLock::new(());

/// The report-only rows, at four seats.
const ROWS: [&str; 7] = [
    "search_tree_cmdr_s64",
    "search_tree_cmdr_s100",
    "search_tree_cmdr_s100_held8",
    "search_tree_cmdr_s400",
    "search_redeal_cmdr",
    "search_tree_cmdr_s100_skip",
    "search_tree_cmdr_s100_opp0",
];

/// Whether the card release is absent (every row then skips).
fn absent_release() -> bool {
    match TreeCmdr::new() {
        Ok(Some(_)) => false,
        Ok(None) => {
            println!("search_tree: SKIP: {}", absent());
            true
        }
        Err(e) => panic!("search_tree: {e:?}"),
    }
}

#[test]
fn each_row_runs_two_units() {
    gx_alloc::alone!();
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    if absent_release() {
        return;
    }
    for name in ROWS {
        let b = suite::find(name, 4).unwrap_or_else(|| panic!("{name} is not a four-seat bench"));
        let r = (b.run)(2).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert!(r.work > 0, "{name}: two units did no work: {r:?}");
        assert_eq!(r.allocs, 0, "{name}: an allocation outside a scope");
    }
}

#[test]
fn the_held_worlds_row_runs_one_unit() {
    gx_alloc::alone!();
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    if absent_release() {
        return;
    }
    let r = gx_bench::transition::n4::search_tree_cmdr_s100_held8(1)
        .unwrap_or_else(|e| panic!("held8: {e:?}"));
    assert!(r.work > 0, "held8: one unit did no work: {r:?}");
    assert_eq!(r.allocs, 0, "held8: an allocation outside a scope");
}

#[test]
fn two_reports_print_the_same_hashes() {
    gx_alloc::alone!();
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(a) = search_tree_cmdr_report().unwrap_or_else(|e| panic!("{e:?}")) else {
        println!("search_tree: SKIP: {}", absent());
        return;
    };
    let b = search_tree_cmdr_report()
        .unwrap_or_else(|e| panic!("{e:?}"))
        .expect("the second report");
    assert!(a.contains("outcome "), "the report has no outcome hash");
    assert!(a.contains("totals "), "the report has no totals");
    assert_eq!(a, b, "two report runs disagreed");
}

#[test]
fn a_second_run_at_one_budget_allocates_nothing() {
    gx_alloc::alone!();
    let _g = GATE.write().unwrap_or_else(|e| e.into_inner());
    let Some(r) = search_tree_cmdr_reuse(64).unwrap_or_else(|e| panic!("{e:?}")) else {
        println!("search_tree: SKIP: {}", absent());
        return;
    };
    let Reuse {
        unscoped,
        allocs,
        bytes,
        first,
        second,
    } = r;
    assert_eq!(unscoped, 0, "the second run allocated outside a scope");
    assert_eq!(allocs, 0, "the second run took search.node memory");
    assert_eq!(bytes, 0, "the second run took search.node bytes");
    assert_eq!(first, second, "the reused slabs changed the outcome");
}

#[test]
fn sixteen_roots_at_64_simulations_refuse_nothing_and_stall_nowhere() {
    gx_alloc::alone!();
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(outs) = search_tree_cmdr_roots(64).unwrap_or_else(|e| panic!("{e:?}")) else {
        println!("search_tree: SKIP: {}", absent());
        return;
    };
    assert_eq!(outs.len(), 16, "the game gave {} roots", outs.len());
    let mut bad = Vec::new();
    for (r, o) in &outs {
        if o.failures() > 0 {
            bad.push(format!(
                "root {r}: refused_mark {} refused_list {} stalled {} ({o:?})",
                o.refused_mark, o.refused_list, o.stalled
            ));
        }
    }
    assert!(
        bad.is_empty(),
        "a search that silently refuses is worse than no search:\n{}",
        bad.join("\n")
    );
    let mut searched = 0;
    for (r, o) in &outs {
        // A root whose list holds one candidate once the priority mana
        // abilities are filtered is decided without a search (cut, one root
        // edge); every other root must be searched.
        if !o.searched {
            assert!(
                o.cut == 1 && o.root_n == 1 && o.sims == 0,
                "root {r}: not searched and not a single-candidate cut: {o:?}"
            );
            continue;
        }
        searched += 1;
        assert!(
            o.sims <= 64 && (o.sims == 64 || o.stopped_early),
            "root {r}: neither the whole budget nor the gap stop: {o:?}"
        );
        assert_eq!(
            o.scored + o.failures(),
            o.sims,
            "root {r}: the simulations are unaccounted for"
        );
    }
    assert!(searched > 0, "no root was searched at all");
}
