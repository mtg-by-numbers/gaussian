//! The census pool holds every card with a `legal`, `restricted` or `banned`
//! status in any of the seven tracked paper formats (`ogram::LEGALITY_FORMATS`,
//! per D23): Commander-banned cards with a tracked-format status are in the
//! pool, while cards with no tracked-format status (such as digital-only cards)
//! stay outside it. Needs card data.

gx_alloc::install!();

use gx_front::lower;
use gx_front::ogram::{self, Release};

/// A Commander-banned card with a Vintage restricted status in the pinned release.
const COMMANDER_BANNED_TRACKED: &str = "0677f49e-f8bf-4349-af52-2ccde9287c2e";

#[test]
fn pool_matches_any_tracked_format_status() {
    let Some(dir) = ogram::default_dir() else {
        println!("pool_tracked_formats: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let pool = rel.pool_shared().expect("the pool builds");
    let legalities = rel.legalities_shared().expect("legalities build");

    let mut commander_banned_in_pool = 0usize;
    let mut outside_pool = 0usize;
    for (id, codes) in legalities.iter() {
        let tracked = codes.iter().any(|&c| c != 0);
        assert_eq!(
            pool.contains(id),
            tracked,
            "oracle id {id} codes={codes:?}: pool membership must equal tracked-format status"
        );
        if tracked && !matches!(codes[0], 1 | 2) {
            commander_banned_in_pool += 1;
        }
        if !tracked {
            outside_pool += 1;
        }
    }
    assert!(
        pool.contains(COMMANDER_BANNED_TRACKED),
        "Commander-banned tracked-format card {COMMANDER_BANNED_TRACKED} must be in the pool"
    );
    assert!(
        commander_banned_in_pool > 0,
        "release has Commander-banned cards in tracked formats"
    );
    assert!(
        outside_pool > 0,
        "release still has cards outside every tracked format"
    );

    let verdicts = lower::verdicts_shared(&rel).expect("verdicts build");
    assert!(
        verdicts.contains_key(COMMANDER_BANNED_TRACKED),
        "widened pool card {COMMANDER_BANNED_TRACKED} is judged by the census"
    );
}
