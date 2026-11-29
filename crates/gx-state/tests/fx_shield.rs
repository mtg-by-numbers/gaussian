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

/// F22: a used-up shield's row is zeroed when it is freed, as a never-used
/// row is, so the blob carries no dead shield; a rollback restores the
/// whole row (D6). Before the fix the freed row kept its recipient, source
/// and flags.
#[test]
fn a_freed_shield_row_is_zeroed_and_rolls_back_whole() {
    use gx_state::event::{open_mark, rollback};
    use gx_state::journal::Undo;
    use gx_state::store::d07_replacement::Shield;
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let live = Shield {
        recipient: 0x0001_0005,
        source: 0x0001_0007,
        remaining: 2,
        source_filter: 9,
        rider: 4,
        bits_controller: 0x21,
        flags: shield_flag::REGENERATION,
    };
    g.shields_free[0] &= !(1 << 3);
    g.shields[3] = live;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let armed = gx_alloc::check::arm();
    emit::<Undo, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::ShieldUse, 1).with_b(5).with_c(3),
        &[],
    )
    .unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_ne!(g.shields_free[0] & (1 << 3), 0, "freed");
    assert!(g.shields[3] == Shield::ZERO, "the freed row is zero");
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(g.shields[3] == live, "rollback restores the whole row");
    assert_eq!(g.shields_free[0] & (1 << 3), 0);
}
