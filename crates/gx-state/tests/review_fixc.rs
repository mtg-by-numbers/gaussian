//! REVIEW-main F4, F19, F27, F30: non-combat damage from a departed source
//! (CR 608.2h, 120.3), a choice run over the run limit, the zone-move
//! destination's packing, and a stacked keyword counter's timestamp
//! (CR 613.7c).

gx_alloc::install!();

use gx_state::event::emit::stack_word;
use gx_state::event::{EmitError, Event, EventKind as K, counter, emit};
use gx_state::journal::{Capacity, NoJournal};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, unpack_dest};

type St = n4::Store;
type Dv = n4::Derived;

fn em(g: &mut St, d: &mut Dv, ev: Event) -> Result<ObjRef, EmitError> {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[])
}

/// Slots 4 and 5: permanents of seats 1 and 2.
fn game() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    for i in 4..6u32 {
        let ev = Event::zone_move(
            0,
            i,
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(100 | (i - 3) << 24);
        em(&mut g, &mut d, ev).unwrap();
    }
    (g, d)
}

/// F4 (CR 608.2h, 120.3): a spell's damage to a player from a source that
/// has left the battlefield is still dealt; the occurrence row folds.
#[test]
fn non_combat_damage_from_a_departed_source_folds() {
    let (mut g, mut d) = game();
    let src = g.obj(4).unwrap().to_u32();
    let gone = Event::zone_move(
        1,
        src,
        pack_dest(zone::graveyard(1), Pos::Top),
        Cause::Destroy,
    );
    em(&mut g, &mut d, gone).unwrap();
    let armed = gx_alloc::check::arm();
    let dealt = Event::new(K::DamageDealt, 2)
        .with_a(src)
        .with_b(2)
        .with_c(3);
    assert!(em(&mut g, &mut d, dealt).is_ok());
    assert_eq!(armed.disarm(), 0);
}

/// F19: a choice run longer than [`stack_word::MAX_RUN`] is a capacity
/// stall, as a target run is, and writes nothing.
#[test]
fn a_choice_run_over_the_limit_stalls() {
    let (mut g, mut d) = game();
    let a = g.obj(5).unwrap().to_u32();
    let spell = em(&mut g, &mut d, Event::new(K::PushSpell, 1).with_a(a)).unwrap();
    let before = *g;
    let count = stack_word::MAX_RUN + 1;
    let ev = Event::new(K::StackWord, 1)
        .with_a(spell.to_u32())
        .with_b(1)
        .with_c((count as u32) << 8 | 1 << 20);
    match em(&mut g, &mut d, ev) {
        Err(EmitError::Capacity(x)) => assert_eq!(x.what, Capacity::Pool),
        other => panic!("{other:?}"),
    }
    assert!(*g == before);
}

/// F27: the destination packs the zone in bits 0 to 7 and the position in
/// bits 8 to 23 of the 24-bit `c` (03's `ZoneMove` row).
#[test]
fn a_destination_packs_zone_low_and_position_above() {
    let to = zone::graveyard(2);
    let c = pack_dest(to, Pos::FromTop(300));
    assert_eq!(c & 0xff, u32::from(to));
    assert_eq!(c >> 8, 300);
    assert!(c < 1 << 24);
    assert_eq!(unpack_dest(c), (to, Pos::FromTop(300)));
}

/// F30 (CR 613.7c): adding a keyword counter of a kind the object already
/// has refreshes its timestamp; removing one does not.
#[test]
fn a_stacked_keyword_counter_takes_a_new_timestamp() {
    let (mut g, mut d) = game();
    let a = g.obj(4).unwrap().to_u32();
    let kw = u32::from(counter::KEYWORD_FROM) + 2;
    let add = Event::new(K::AddCounters, 1).with_a(a).with_c(kw | 1 << 8);
    em(&mut g, &mut d, add).unwrap();
    let cell = g.slots[4].spill as usize;
    let first = g.counter_spill[cell].stamp;
    em(&mut g, &mut d, add).unwrap();
    let c = g.counter_spill[cell];
    assert_eq!(c.cell >> 8, 2);
    assert!(c.stamp > first, "stamp {} after {first}", c.stamp);
    assert_eq!(g.header.next_ts, c.stamp + 1);
    let remove = Event::new(K::RemoveCounters, 1)
        .with_a(a)
        .with_c(kw | 1 << 8);
    em(&mut g, &mut d, remove).unwrap();
    assert_eq!(g.counter_spill[cell].stamp, c.stamp);
}
