//! Whole-game Commander bench row (`gx-bench::whole_game`, `real_cmdr_whole@4`):
//! cached deck lists match `real_cmdr::load`, lazy linking lowers only the
//! chosen cards, the row runs under the checking allocator with zero
//! allocations, two iterations play the exact same game (equal decision counts
//! and final store bytes), and the game ends or reaches the turn cap without a
//! stall. Counts and hashes only; no card names or Oracle ids in output.

gx_alloc::install!();

use gx_bench::real::Missing;
use gx_bench::real_cmdr::{self, link};
use gx_bench::{suite, whole_game};

fn skip() {
    println!("whole_game: SKIP: {}", gx_front::ogram::ABSENT);
}

fn dir_is_read_only(dir: &std::path::Path) -> bool {
    let probe = dir.join(format!(".whole-game-probe-{}", std::process::id()));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            false
        }
        Err(e) => matches!(
            e.kind(),
            std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem
        ),
    }
}

/// `real_cmdr::picked_lists` writes the derived cache in the release directory
/// (when writable), matches `real_cmdr::load`, and hits the cache on a second
/// read; linking through a fresh lazy `Pool` lowers only the four decks'
/// distinct cards.
#[test]
fn picked_lists_cache_matches_load_and_links_lazily() {
    let lists = match real_cmdr::picked_lists() {
        Ok(l) => l,
        Err(Missing::Absent) => return skip(),
        Err(Missing::Broken(e)) => panic!("{e}"),
    };
    let dir = gx_front::ogram::default_dir().expect(gx_front::ogram::ABSENT);
    let cache = real_cmdr::lists_cache_path(&dir);
    if cache.is_file() {
        let cached = real_cmdr::picked_lists().unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(cached, lists, "second call matches cached lists");
    } else {
        assert!(
            dir_is_read_only(&dir),
            "derived deck-list cache was written"
        );
    }

    let built = real_cmdr::load().unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(lists, built.lists(), "cached lists match real_cmdr::load");

    let pool = link::Pool::load().unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(pool.lowered_count(), 0, "lazy Pool::load lowers nothing");
    let linked = link::link(&pool, &lists).unwrap_or_else(|r| panic!("{:?}", r.by_reason));
    assert_eq!(
        pool.lowered_count(),
        linked.book.len() - gx_view::derive::Program::dungeons(&linked.book).len(),
        "link lowers only the chosen cards, no dungeon from outside the game"
    );
    assert_eq!(
        linked.book.len(),
        built.book.len(),
        "same distinct card count"
    );
    for k in 0..4 {
        assert_eq!(linked.decks[k], built.decks[k], "deck {k} card ids");
        assert_eq!(
            linked.commanders[k],
            vec![built.commanders[k]],
            "commander {k} card id"
        );
    }
    println!(
        "whole_game: linked cards={} lowered={}",
        linked.book.len(),
        pool.lowered_count()
    );
}

/// Two consecutive iterations of `real_cmdr_whole@4` run with zero allocations,
/// produce equal decision counts and final store bytes, and end or reach the
/// turn cap with zero capacity stalls.
#[test]
fn whole_game_row_runs_zero_alloc_and_repeats_identically() {
    let Some(two) = whole_game::verify_two_iterations().unwrap_or_else(|e| panic!("{e:?}")) else {
        return skip();
    };
    let h1 = gx_blob::codec::hash(&two.first_store);
    let h2 = gx_blob::codec::hash(&two.second_store);
    println!(
        "whole_game: decisions={} turns={} over={} stalls={} approx={} winners={:#06b} store_bytes={} hash={h1:#034x}",
        two.first.decisions,
        two.first.turns,
        two.first.over,
        two.first.stalls,
        two.first.mana_approx,
        two.first.winners,
        two.first_store.len()
    );
    assert_eq!(two.first_allocs, 0, "first iteration allocated");
    assert_eq!(two.second_allocs, 0, "second iteration allocated");
    assert!(two.first.decisions > 0, "game posed decisions");
    assert_eq!(
        two.first.decisions, two.second.decisions,
        "equal decision counts across iterations"
    );
    assert_eq!(two.first, two.second, "equal outcomes across iterations");
    assert_eq!(h1, h2, "equal final store hash");
    assert_eq!(
        two.first_store, two.second_store,
        "equal final store bytes across iterations"
    );
    assert_eq!(two.first.stalls, 0, "no capacity stalls");
    assert!(
        two.first.over || two.first.turns > whole_game::TURN_CAP,
        "game ended or reached turn cap (turns={}, over={})",
        two.first.turns,
        two.first.over
    );
}

/// `suite` registers `real_cmdr_whole` at 4 seats (active) and 8 seats
/// (waiting, four-seat decks only), and running the row allocates nothing.
#[test]
fn suite_registers_real_cmdr_whole_at_four_seats() {
    let b4 = suite::find("real_cmdr_whole", 4).expect("real_cmdr_whole@4 registered");
    assert_eq!(b4.seats, 4);
    assert_eq!(b4.per, 1);
    assert!(b4.waiting.is_empty(), "4-seat row is active");
    let r = (b4.run)(2).unwrap_or_else(|e| panic!("real_cmdr_whole@4: {e:?}"));
    assert_eq!(r.allocs, 0, "real_cmdr_whole@4 allocated");
    if gx_front::ogram::default_dir().is_some() {
        assert!(r.work > 0, "real_cmdr_whole@4 did work");
    }

    let b8 = suite::find("real_cmdr_whole", 8).expect("real_cmdr_whole@8 registered");
    assert!(!b8.waiting.is_empty(), "8-seat row is marked waiting");
    assert!((b8.run)(1).is_err(), "8-seat row errors as four-seat-only");
}

/// The derived Commander deck-list cache key changes whenever the lowering
/// key, any `gx-compile` source file, or the picker source changes, and is
/// independent of source-table order. Needs no card data.
#[test]
fn lists_cache_key_tracks_front_compile_and_picker_sources() {
    let front = gx_front::lower::cache::key();
    let picker = "picker-v1";
    let real = "real-v1";
    let base = real_cmdr::lists_cache_key_for(&front, gx_compile::COMPILE_SOURCES, picker, real);
    assert_eq!(base.len(), 16);
    assert_eq!(
        base,
        real_cmdr::lists_cache_key_for(&front, gx_compile::COMPILE_SOURCES, picker, real)
    );

    let mut reversed = gx_compile::COMPILE_SOURCES.to_vec();
    reversed.reverse();
    assert_eq!(
        base,
        real_cmdr::lists_cache_key_for(&front, &reversed, picker, real)
    );

    for target in ["layout.rs", "family.rs", "routine/mana.rs"] {
        let mut mutated = gx_compile::COMPILE_SOURCES.to_vec();
        let entry = mutated
            .iter_mut()
            .find(|(name, _)| *name == target)
            .expect("target in COMPILE_SOURCES");
        let edited = format!("{}\n// edit", entry.1);
        entry.1 = &edited;
        assert_ne!(
            base,
            real_cmdr::lists_cache_key_for(&front, &mutated, picker, real),
            "editing {target} must change deck-list cache key"
        );
    }

    assert_ne!(
        base,
        real_cmdr::lists_cache_key_for(
            "0000000000000000",
            gx_compile::COMPILE_SOURCES,
            picker,
            real
        )
    );
    assert_ne!(
        base,
        real_cmdr::lists_cache_key_for(&front, gx_compile::COMPILE_SOURCES, "picker-v2", real)
    );
    assert_ne!(
        base,
        real_cmdr::lists_cache_key_for(&front, gx_compile::COMPILE_SOURCES, picker, "real-v2")
    );

    let key = real_cmdr::lists_cache_key();
    assert_ne!(key, front, "deck-list cache key mixes in compiler sources");
    let path = real_cmdr::lists_cache_path(std::path::Path::new("/tmp/release"));
    assert_eq!(
        path,
        std::path::PathBuf::from(format!(
            "/tmp/release/cmdr-decks-v{}-{key}.tsv",
            real_cmdr::PICKER_VERSION
        ))
    );
}
