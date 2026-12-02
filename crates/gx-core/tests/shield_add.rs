//! `replace::add_event` and `ShieldAdd` through `act` (CR 615.1a, 615.7; 07
//! "Shields"): `add_event` picks the lowest free shield row, stages the 8-word
//! record, and `act` installs it so a subsequent `DamageDealt` batch prevents
//! damage through the existing `ShieldUse` path. Every engine call runs armed
//! with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::act::{self, Acted};
use gx_core::replace::{self, result};
use gx_state::event::emit::SHIELD_WORDS;
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Default::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
}

/// CR 615.1a, 615.7: `add_event` picks the lowest free row, `act` commits the
/// `ShieldAdd`, and a subsequent `DamageDealt` batch prevents damage and
/// reduces `remaining` (then frees the row when spent).
#[test]
fn add_event_picks_the_lowest_free_row_and_the_shield_prevents() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    g.header.seat_fields[0] = 2;
    g.seats[0].life = 20;
    g.seats[1].life = 20;

    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let src = emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::zone_move(0, 0, bf, Cause::Create).with_b(1),
        &[],
    )
    .unwrap();

    let armed = gx_alloc::check::arm();

    // First shield takes row 0; second takes row 1.
    let placeholder = Shield {
        recipient: 0,
        source: src.to_u32(),
        remaining: 1,
        ..Shield::ZERO
    };
    let mut words = [0u16; SHIELD_WORDS + 2];
    let ev0 = replace::add_event(&*g, &placeholder, &mut words, 0, 0).expect("row 0");
    assert_eq!(ev0.c(), 0);
    let mut pcx = PullCx::new(&Cards, &mut *x);
    let out = act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &[ev0], &[], &words)
        .expect("act add row 0");
    assert!(matches!(out, Acted::Done { emitted: 1, .. }));

    let ev1 = replace::add_event(&*g, &placeholder, &mut words, 0, 0).expect("row 1");
    assert_eq!(ev1.c(), 1);
    let out = act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &[ev1], &[], &words)
        .expect("act add row 1");
    assert!(matches!(out, Acted::Done { emitted: 1, .. }));

    // Free row 0 so the lowest free row is 0 again, while row 1 remains used.
    let end0 = Event::new(K::ShieldEnd, 0).with_c(0);
    act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &[end0], &[], &[])
        .expect("act end row 0");

    // Stage the prevention shield for seat 1 (remaining 5) at non-zero offset 2.
    let sh = Shield {
        recipient: 1,
        source: src.to_u32(),
        remaining: 5,
        bits_controller: 1,
        ..Shield::ZERO
    };
    let add = replace::add_event(&*g, &sh, &mut words, 2, 0).expect("lowest free row 0");
    assert_eq!(add.c(), 0, "picks lowest free row");
    assert_eq!(add.a, 2, "carries payload offset");
    let out = act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &[add], &[], &words)
        .expect("act add shield");
    assert!(matches!(out, Acted::Done { emitted: 1, .. }));
    assert!(g.shields[0] == sh);
    assert_eq!(g.shields_free[0] & 1, 0);

    // Deal 3 damage to seat 1: all 3 prevented, remaining falls to 2.
    let hit3 = Event::new(K::DamageDealt, 0)
        .with_a(src.to_u32())
        .with_b(1)
        .with_c(3);
    let out = act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &[hit3], &[], &[])
        .expect("act hit 3");
    assert!(matches!(out, Acted::Done { result: r, .. } if r & result::PREVENTED != 0));
    assert_eq!(g.seats[1].life, 20, "all 3 damage prevented");
    assert_eq!(g.shields[0].remaining, 2, "remaining lowered by 3");
    assert_eq!(g.shields_free[0] & 1, 0, "shield still live");

    // Deal 4 more damage to seat 1: 2 prevented, 2 dealt, shield freed and zeroed.
    let hit4 = Event::new(K::DamageDealt, 0)
        .with_a(src.to_u32())
        .with_b(1)
        .with_c(4);
    let out = act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &[hit4], &[], &[])
        .expect("act hit 4");
    assert!(matches!(out, Acted::Done { result: r, .. } if r & result::PREVENTED != 0));
    assert_eq!(g.seats[1].life, 18, "2 damage prevented, 2 dealt");
    assert_ne!(g.shields_free[0] & 1, 0, "spent shield freed");
    assert!(g.shields[0] == Shield::ZERO, "freed row zeroed");

    assert_eq!(armed.disarm(), 0);
}

/// When every shield row is in use (or the staging buffer is too short),
/// `add_event` returns `None`.
#[test]
fn a_full_pool_makes_no_event() {
    let mut g = Box::new(St::EMPTY);
    let sh = Shield {
        recipient: 0,
        remaining: 3,
        ..Shield::ZERO
    };
    let mut words = [0u16; SHIELD_WORDS];
    let armed = gx_alloc::check::arm();
    // Short staging slice returns None even with free rows.
    assert_eq!(
        replace::add_event(&*g, &sh, &mut words[..SHIELD_WORDS - 1], 0, 0),
        None
    );
    assert_eq!(replace::add_event(&*g, &sh, &mut words, 1, 0), None);
    // Full pool returns None.
    g.shields_free.fill(0);
    assert_eq!(replace::add_event(&*g, &sh, &mut words, 0, 0), None);
    assert_eq!(armed.disarm(), 0);
}
