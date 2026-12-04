//! Release guard for the card-name universe (CR 201.4): a `NAME` choice lists
//! `S + U` entries, `S` the in-game shortlist (at most the slot count) and
//! `U` the release's card count (`Program::name_count`). The list must fit
//! `gx_core::control::choose::name::NAME_MAX`, since `Decision.count` is a
//! u16. Past it the pose is a counted capacity stall and a game would stall on
//! a card-name choice, so table growth fails here, in CI, instead.
//! Design: `DESIGN-blocked-bugs-1204`, section "#1607". Prints counts only;
//! skips, saying so, when the release is absent (it fails under
//! `GX_ORACLE_REQUIRE=1`).
gx_alloc::install!();

use gx_bench::real::{self, Missing};
use gx_core::control::choose::name::NAME_MAX;
use gx_state::store::n8;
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
    let s = n8::S as u32;
    println!("name_universe: name_count={u} shortlist_max={s} limit={NAME_MAX}");
    assert!(
        u + s <= NAME_MAX,
        "the card table ({u} names) plus the shortlist ({s}) exceeds NAME_MAX ({NAME_MAX}): \
         Decision.count is a u16 and u16::MAX means no list, so a card-name choice would stall. \
         See DESIGN-blocked-bugs-1204, section #1607: the universe is never cut (CR 201.4); \
         raise the limit by widening Decision.count"
    );
}
