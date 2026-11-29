//! `real::load` reads the release's legality statuses once per process, not
//! once per load (review cost row C6): the memoised codes equal
//! `Release::legalities` for every card, and a second read is the same
//! allocation. `load` still succeeds with them. Skips, saying so, when the card release is absent.
gx_alloc::install!();

use gx_bench::real::{self, Missing};
use gx_front::ogram;
use std::sync::Arc;

#[test]
fn memoised_legalities_equal_the_direct_read_and_load_is_cheap() {
    let Some(dir) = ogram::default_dir() else {
        eprintln!("skip: card release absent");
        return;
    };
    let rel = ogram::Release::open(&dir).unwrap_or_else(|e| panic!("{e:?}"));
    let direct = rel.legalities().unwrap_or_else(|e| panic!("{e:?}"));
    let memo = real::legalities(&rel).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(!direct.is_empty());
    assert_eq!(direct.len(), memo.len());
    for (id, codes) in &direct {
        assert_eq!(memo.get(id), Some(codes), "{id}");
        assert_eq!(
            real::legality_of(memo.get(id)),
            real::legality_of(Some(codes)),
            "{id}"
        );
    }
    assert!(Arc::ptr_eq(
        &memo,
        &real::legalities(&rel).unwrap_or_else(|e| panic!("{e:?}"))
    ));
    match real::load() {
        Ok(_) => {}
        Err(Missing::Absent) => eprintln!("skip: card release absent"),
        Err(Missing::Broken(e)) => panic!("{e}"),
    }
}
