//! Release guard for the card-name universe (CR 201.4): a `NAME` choice lists
//! `S + U` entries, `S` the shortlist (the names of the cards' other faces) and
//! `U` the release's card count (`Program::name_count`). The list must fit
//! `gx_core::control::choose::name::NAME_MAX`, since `Decision.count` is a
//! u16. Past it the pose is a counted capacity stall and a game would stall on
//! a card-name choice, so table growth fails here, in CI, instead.
//! Design: `DESIGN-blocked-bugs-1204`, section "#1607". Prints counts only;
//! skips, saying so, when the release is absent (it fails under
//! `GX_ORACLE_REQUIRE=1`).
gx_alloc::install!();

use gx_bench::real::{self, Missing};
use gx_compile::filter::{EXTRA_NAME_BASE, EXTRA_NAME_CAP, Subtypes};
use gx_core::control::choose::name::NAME_MAX;
use gx_front::{lower, ogram};
use gx_view::ce::part::Program;

#[test]
fn release_name_universe_fits_the_declared_limit() {
    let real = match real::load() {
        Ok(r) => r,
        Err(Missing::Absent) => {
            println!("name_universe: SKIP: {}", gx_front::ogram::ABSENT);
            return;
        }
        Err(Missing::Broken(e)) => panic!("{e}"),
    };
    let u = real.book.name_count();
    let s = real.book.choosable_names().len() as u32;
    println!("name_universe: name_count={u} shortlist={s} limit={NAME_MAX}");
    assert!(
        u + s <= NAME_MAX,
        "the card table ({u} names) plus the shortlist ({s}) exceeds NAME_MAX ({NAME_MAX}): \
         Decision.count is a u16 and u16::MAX means no list, so a card-name choice would stall. \
         See DESIGN-blocked-bugs-1204, section #1607: the universe is never cut (CR 201.4); \
         raise the limit by widening Decision.count"
    );
}

/// Every name of the release has an id of 16 bits of its own: the table of the whole release, the
/// fullest there is, gives no id to two names. Prints how far it is from its two limits.
#[test]
fn the_names_of_the_whole_release_fit_sixteen_bits() {
    let Some(dir) = ogram::default_dir() else {
        println!("name_universe: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached(&rel).expect("the release lowers");
    let st = Subtypes::default();
    real::faces::name_cards(&all, &st);
    let names = st.card_names();
    let mut ids: Vec<u16> = names.iter().map(|(_, id)| *id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), names.len(), "one id for two names");
    let other = ids.iter().filter(|&&id| id >= EXTRA_NAME_BASE).count();
    println!(
        "name_universe: cards={} of {EXTRA_NAME_BASE}, names of other faces={other} of {EXTRA_NAME_CAP}",
        all.len()
    );
    assert!(all.len() < usize::from(EXTRA_NAME_BASE) && other < usize::from(EXTRA_NAME_CAP));
}

#[test]
#[should_panic(expected = "reach the ids of other names")]
fn more_cards_than_card_name_ids_are_refused() {
    let card = lower::Lowered::default();
    let cards = core::iter::repeat_n(&card, usize::from(EXTRA_NAME_BASE));
    real::faces::name_cards(cards, &Subtypes::default());
}

#[test]
#[should_panic(expected = "names of other faces")]
fn more_other_names_than_ids_are_refused() {
    let names = 0..=usize::from(EXTRA_NAME_CAP);
    let card = lower::Lowered {
        face_names: names.map(|k| format!("Name {k}")).collect(),
        ..Default::default()
    };
    real::faces::name_cards([&card], &Subtypes::default());
}
