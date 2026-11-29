//! `ShieldUse` and the "once" shield (CR 615.8; 07 "Shield lifetime";
//! REVIEW-main-c078104 F22): a "prevent all the next time" shield ends at
//! its first use; an "all" shield without the flag keeps its amount.

gx_alloc::install!();

use gx_state::event::emit::shield_flag;
use gx_state::event::{EmitError, Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::store::{ObjRef, n4};

type St = n4::Store;
type Dv = n4::Derived;

fn em(g: &mut St, d: &mut Dv, ev: Event) -> Result<ObjRef, EmitError> {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[])
}

fn used_all(flags: u8) -> (bool, u16) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    g.shields_free[0] &= !1;
    g.shields[0].remaining = 0xFFFF;
    g.shields[0].flags = flags;
    let armed = gx_alloc::check::arm();
    em(
        &mut g,
        &mut d,
        Event::new(K::ShieldUse, 1).with_b(3).with_c(0),
    )
    .unwrap();
    assert_eq!(armed.disarm(), 0);
    (g.shields_free[0] & 1 != 0, g.shields[0].remaining)
}

/// CR 615.8: "the next time" with no amount (all) is used once and ends.
#[test]
fn a_once_all_shield_ends_at_its_first_use() {
    assert_eq!(used_all(shield_flag::ONCE), (true, 0));
}

/// CR 615.7: "prevent all damage this turn" keeps preventing.
#[test]
fn an_all_shield_without_once_stays() {
    assert_eq!(used_all(0), (false, 0xFFFF));
}
