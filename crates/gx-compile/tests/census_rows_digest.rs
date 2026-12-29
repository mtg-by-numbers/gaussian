//! The compiled-rows digest (#6643): one line that changes when any pool card's compiled rows
//! change, and, asked, one line per card, so "this change left every program as it was" is a
//! `cmp` of two files and not a claim. It pins nothing: a change that means to alter a program
//! alters the digest, and says which cards in its pull request.
//!
//! Over every card of the pinned release it compiles the card as `gx_compile::layout` takes it
//! (all faces, class levels, case bars) and hashes the `Debug` text of its rows, or of its
//! refusal, with FNV-1a (64 bits; written out here so the value does not move with the
//! standard library's hasher). It prints `census: rows-digest cards <n> compiled <n> all
//! <hex>`. With `GX_ROWS_DIGEST=<file>` in the environment (Cargo only; Bazel's sandbox does
//! not pass it) it also writes `<oracle id> <text length> <hex>` per card, in release order:
//!
//! ```sh
//! GX_ROWS_DIGEST=$PWD/.spike/rows.base cargo test -p gx-compile --test tests census_rows_digest  # on the base
//! GX_ROWS_DIGEST=$PWD/.spike/rows.head cargo test -p gx-compile --test tests census_rows_digest  # on the head
//! cmp .spike/rows.base .spike/rows.head && echo byte-equal
//! ```
//!
//! The `Debug` text is compared between two builds of one toolchain; a row type whose `Debug`
//! changed differs on every card, which is the right answer. Without the release it skips.

gx_alloc::install!();
use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::statics::Op;
use gx_front::{lower, ogram};
use std::io::Write;

/// The environment variable naming the per-card file to write.
const OUT: &str = "GX_ROWS_DIGEST";

/// FNV-1a over `bytes`, continued from `h`.
fn fnv(h: u64, bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(h, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3))
}

/// The FNV-1a offset basis.
const BASIS: u64 = 0xcbf2_9ce4_8422_2325;

/// Whether each of the last `granted_abilities` abilities of `r` is one the face gives: an ability of
/// the face's own there would never be offered, and the given one would pass for its own (CR 113.10a).
fn gives_its_last_rows(r: &layout::Row) -> bool {
    let own = r.abilities.len() - usize::from(r.granted_abilities);
    let x = &r.effects;
    let effects = x.triggers.iter().chain(&x.abilities).chain([&x.spell]);
    let ops = (r.statics.iter().flat_map(|s| &s.parts).map(|p| p.op))
        .chain(effects.flatten().flatten().map(|p| p.op))
        // CR 707.9a: the exceptions of an entry as a copy name theirs in no part of an effect.
        .chain(r.enter.copy_given.iter().copied());
    let given: Vec<usize> = ops
        .filter_map(|op| match op {
            Op::GrantActivated(k) => Some(usize::from(k)),
            _ => None,
        })
        .collect();
    (own..r.abilities.len()).all(|k| given.contains(&k))
}

/// Whether [`gives_its_last_rows`] refuses `r`, a face that may enter as a copy with an ability, once an
/// ability of its own takes the last place, and once the copy no longer names what it gives; a face
/// with no such ability says nothing, nor one that gives the ability it prints, which is one row of its own.
fn an_own_row_there_is_refused(r: &layout::Row) -> Option<bool> {
    let named = |op: &Op| matches!(op, Op::GrantActivated(_));
    if r.granted_abilities == 0 || !r.enter.copy_given.iter().any(named) {
        return None;
    }
    let (mut own_last, mut unnamed) = (r.clone(), r.clone());
    own_last.abilities.push(r.abilities.first()?.clone());
    unnamed.enter.copy_given.clear();
    Some(!gives_its_last_rows(&own_last) && !gives_its_last_rows(&unnamed))
}

#[test]
fn every_cards_compiled_rows_have_one_digest() {
    assert_eq!(fnv(BASIS, b"a"), 0xaf63_dc4c_8601_ec8c, "FNV-1a of one byte");
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    st.set_card_names(
        cards
            .iter()
            .enumerate()
            .map(|(i, l)| (l.name.as_str(), i as u16 + 1)),
    );
    let mut out = std::env::var_os(OUT).map(|p| std::fs::File::create(p).expect("the digest file"));
    let (mut all, mut compiled) = (BASIS, 0usize);
    let mut out_of_place: Vec<String> = Vec::new();
    let mut refused: Vec<bool> = Vec::new();
    for l in cards.iter() {
        st.next_judged();
        let faces: Vec<&gx_ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        let levels: Vec<gx_compile::class::ClassBar> = l
            .levels
            .iter()
            .map(|lv| gx_compile::class::ClassBar {
                cost: lv.cost,
                first: lv.first,
            })
            .collect();
        let case = l.case.map(|m| gx_compile::case::CaseBar {
            to_solve: m.to_solve,
            solved_first: m.solved_first,
        });
        let text = match layout::compile_lowered(&faces, l.layout, &levels, case, &st) {
            Ok(rows) => {
                compiled += 1;
                if !rows.iter().all(gives_its_last_rows) {
                    out_of_place.push(l.oracle_id.to_string());
                }
                refused.extend(rows.iter().filter_map(an_own_row_there_is_refused));
                format!("{rows:?}")
            }
            Err(e) => format!("ERR {e:?}"),
        };
        let h = fnv(BASIS, text.as_bytes());
        all = fnv(fnv(all, l.oracle_id.as_bytes()), &h.to_le_bytes());
        if let Some(f) = &mut out {
            writeln!(f, "{} {} {h:016x}", l.oracle_id, text.len()).expect("the digest file writes");
        }
    }
    println!(
        "census: rows-digest cards {} compiled {compiled} all {all:016x}",
        cards.len()
    );
    assert!(
        out_of_place.is_empty(),
        "{} card(s) with an ability of their own among the given ones: {out_of_place:?}",
        out_of_place.len()
    );
    assert!(
        !refused.is_empty() && refused.iter().all(|&r| r),
        "an ability of the card's own passes for one its copy exception gives: {refused:?}"
    );
    assert!(compiled != 0, "no card of the release compiles: the census stopped seeing the pool");
}
