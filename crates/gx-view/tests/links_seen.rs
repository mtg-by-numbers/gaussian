//! The stamp of the check for ended links (`derive::links_seen`; CR 607.2a, 400.7): which moves make
//! the next check look again.

gx_alloc::install!();

use gx_state::event::facet;
use gx_state::store::n4::Derived as Dv;
use gx_view::derive::links_seen;

/// Moves the generation of facet `bit`.
fn moved(d: &mut Dv, bit: usize) {
    if let Some(w) = d.generations.as_chunks_mut::<4>().0.get_mut(bit) {
        *w = (u32::from_le_bytes(*w) + 1).to_le_bytes();
    }
}

/// Without a link to an exiled card only a new row is looked for. With one, also whatever takes the
/// card, its exiler or what waits for it away.
#[test]
fn what_can_end_a_link_makes_the_next_check_look() {
    let ends = facet::LINK | facet::ZONE | facet::STACK | facet::PENDING | facet::DELAYED;
    for (none, reads) in [(true, facet::LINK), (false, ends)] {
        for bit in 0..facet::COUNT {
            let mut d = Box::new(Dv::ZERO);
            links_seen::set(&mut *d, none);
            moved(&mut d, facet::LINK.trailing_zeros() as usize);
            links_seen::set(&mut *d, none);
            assert!(links_seen::fresh(&*d));
            moved(&mut d, bit);
            assert_eq!(links_seen::fresh(&*d), reads >> bit & 1 == 0, "{none} {bit}");
        }
    }
}

/// A zeroed `derived` (a game loaded or rebuilt) always looks.
#[test]
fn a_zeroed_derived_is_never_fresh() {
    assert!(!links_seen::fresh(&Dv::ZERO));
}
