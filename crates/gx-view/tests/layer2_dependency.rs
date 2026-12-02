//! Layer 2 in dependency order (CR 613.8a, 613.8b, 613.8c, 613.1b, 613.7):
//! a control Aura's static, whose "you" is its source's controller as the
//! layers stand, waits for every control effect that would give its source
//! to another seat, whatever the timestamps. A loop of such waits falls
//! back to timestamp order. The walk over R gives what a rebuild gives, and
//! more than `chars::dep::MAX` layer-2 entries is a counted capacity stall.

gx_alloc::install!();

use gx_state::event::{Event, EventKind as K, SEAT_NONE, emit};
use gx_state::journal::{Journal, NoJournal};
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, attach, layer};
use gx_view::derive::{self, Buffer, ViewId};

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};

/// Cards: 1 a bear; 6 an Equipment (+1/+0 to the equipped creature); 14 a
/// control Aura (613.1b). Routine 101 is a control record on its source.
struct Prog;

const EQUIP: [Static; 1] = [Static {
    routine: 11,
    parts: 1,
    zones: 0,
}];
const CTL_AURA: [Static; 1] = [Static {
    routine: 14,
    parts: 1,
    zones: 0,
}];

const fn part(layer: u8, op: Op, p: i16, filter: Filter) -> Part {
    Part {
        layer,
        op,
        arg: 0,
        p,
        t: 0,
        from_regs: false,
        cda: false,
        filter,
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            6 => Face {
                types: ARTIFACT,
                attach: attach::EQUIPMENT,
                name,
                ..Face::default()
            },
            14 => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: CREATURE,
                name,
                ..Face::default()
            },
            _ => Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
                name,
                ..Face::default()
            },
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            6 => &EQUIP,
            14 => &CTL_AURA,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        Some(match (routine, i) {
            (11, 0) => part(layer::L7C, Op::ModPt, 1, Filter::ATTACHED),
            (14, 0) => Part {
                arg: Part::EFFECT_CONTROLLER,
                ..part(layer::L2, Op::Control, 0, Filter::ATTACHED)
            },
            (101, 0) => Part {
                arg: Part::EFFECT_CONTROLLER,
                ..part(layer::L2, Op::Control, 0, Filter::SELF)
            },
            _ => return None,
        })
    }
}

const TOP: [ViewId; 3] = [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand];

fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> ObjRef {
    match emit::<J, (), St>(g, d, &mut (), &ev, p) {
        Ok(o) => o,
        Err(e) => panic!("{ev:?}: {e:?}"),
    }
}

fn pull_all(g: &St, d: &mut Dv, w: &mut Scratch) {
    for v in TOP {
        derive::pull(g, d, &Prog, w, v).expect("pull");
    }
}

fn create(g: &mut St, d: &mut Dv, slot: u32, card: u32, seat: u8) -> u32 {
    let ev = Event::zone_move(
        0,
        slot,
        pack_dest(zone::battlefield(N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(card | u32::from(seat) << 24);
    em::<NoJournal>(g, d, ev, &[]).to_u32()
}

fn attach_to(g: &mut St, d: &mut Dv, a: u32, b: u32) -> Event {
    let ev = Event::new(K::Attach, 0).with_a(a).with_b(b);
    em::<NoJournal>(g, d, ev, &[]);
    ev
}

/// Slot `si`'s chars entry in `d`, `gen` and `changed` aside.
fn entry(d: &Dv, si: usize) -> gx_state::store::d06_layers::ChEntry {
    let mut e = gx_view::chars::get(&d.view(), si).expect("entry");
    (e.r#gen, e.changed) = (0, 0);
    e
}

/// Every slot's chars entry equal to a rebuild's, and the other views.
fn same(d: &Dv, full: &Dv) -> bool {
    (0..S).all(|s| {
        let z = gx_state::store::d06_layers::ChEntry::ZERO;
        let (mut x, mut y) = (
            gx_view::chars::get(&d.view(), s).unwrap_or(z),
            gx_view::chars::get(&full.view(), s).unwrap_or(z),
        );
        (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
        x == y
    }) && d.ce_entries == full.ce_entries
        && d.ce_orders == full.ce_orders
        && d.sba_cand == full.sba_cand
}

/// A rebuild of `g`'s views in `full`, equal to `d`'s.
fn rebuilt_same(g: &St, d: &Dv, w: &mut Scratch) -> bool {
    let mut full = Box::new(Dv::ZERO);
    pull_all(g, &mut full, w);
    same(d, &full)
}

/// CR 613.8a: seat 1's control Aura enchants seat 0's creature; a newer
/// control Aura of seat 2 enchants the first. The first waits for the
/// second, so seat 2 controls both.
#[test]
fn a_newer_control_aura_on_an_older_one_moves_its_creature() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let creature = create(&mut g, &mut d, 0, 1, 0);
    let older = create(&mut g, &mut d, 1, 14, 1);
    let newer = create(&mut g, &mut d, 2, 14, 2);
    attach_to(&mut g, &mut d, older, creature);
    attach_to(&mut g, &mut d, newer, older);
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        entry(&d, 1).controller(),
        2,
        "the newer Aura steals the older"
    );
    assert_eq!(entry(&d, 0).controller(), 2, "613.8a: the older Aura waits");
    assert!(rebuilt_same(&g, &d, &mut w));
}

/// CR 613.8a, 613.7: the same pair with the provider older (the first Aura
/// attached to the creature after the second enchants it, a new timestamp,
/// 613.7e): timestamp order and dependency order agree.
#[test]
fn an_older_provider_gives_the_same_answer() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let creature = create(&mut g, &mut d, 0, 1, 0);
    let first = create(&mut g, &mut d, 1, 14, 1);
    let stealer = create(&mut g, &mut d, 2, 14, 2);
    attach_to(&mut g, &mut d, stealer, first);
    attach_to(&mut g, &mut d, first, creature);
    pull_all(&g, &mut d, &mut w);
    assert_eq!(entry(&d, 1).controller(), 2);
    assert_eq!(entry(&d, 0).controller(), 2);
    assert!(rebuilt_same(&g, &d, &mut w));
}

/// CR 613.8c: after each application the waits are decided again. An
/// independent control Aura of seat 3 (oldest) applies first; then the
/// stealing Aura; then the Aura that waited for it. A change that re-walks
/// one creature gives what a rebuild gives.
#[test]
fn the_waits_are_decided_again_after_each_application() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let a = create(&mut g, &mut d, 0, 1, 0);
    let b = create(&mut g, &mut d, 1, 1, 0);
    let free = create(&mut g, &mut d, 2, 14, 3);
    let older = create(&mut g, &mut d, 3, 14, 1);
    let newer = create(&mut g, &mut d, 4, 14, 2);
    attach_to(&mut g, &mut d, free, b);
    attach_to(&mut g, &mut d, older, a);
    attach_to(&mut g, &mut d, newer, older);
    pull_all(&g, &mut d, &mut w);
    assert_eq!(entry(&d, 1).controller(), 3, "the independent Aura");
    assert_eq!(entry(&d, 0).controller(), 2, "the waiting Aura");
    let counters = Event::new(K::AddCounters, 0)
        .with_seat(SEAT_NONE)
        .with_a(a)
        .with_c(1 | 1 << 8);
    em::<NoJournal>(&mut g, &mut d, counters, &[]);
    pull_all(&g, &mut d, &mut w);
    assert_eq!(entry(&d, 0).controller(), 2, "the walk over R");
    assert!(rebuilt_same(&g, &d, &mut w));
}

/// CR 613.8b: two control Auras enchanting each other each wait for the
/// other; the earliest on the loop applies first, as timestamp order says.
#[test]
fn a_loop_falls_back_to_timestamp_order() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let x = create(&mut g, &mut d, 0, 14, 1);
    let y = create(&mut g, &mut d, 1, 14, 2);
    attach_to(&mut g, &mut d, x, y);
    attach_to(&mut g, &mut d, y, x);
    pull_all(&g, &mut d, &mut w);
    // x (older) gives y to seat 1; y then applies for seat 1 and gives x to
    // seat 1.
    assert_eq!(entry(&d, 1).controller(), 1);
    assert_eq!(entry(&d, 0).controller(), 1);
    assert!(rebuilt_same(&g, &d, &mut w));
}

/// More layer-2 entries than the dependency order holds is a counted
/// capacity stall, never a silent timestamp order.
#[test]
fn more_than_the_cap_of_layer_two_entries_is_a_capacity_stall() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let mut host = create(&mut g, &mut d, 0, 1, 0);
    let n = 33; // one over `chars::dep::MAX`
    for i in 0..n {
        let aura = create(&mut g, &mut d, 1 + i as u32, 14, 1 + (i % 3) as u8);
        attach_to(&mut g, &mut d, aura, host);
        host = aura;
    }
    let r = derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::Chars);
    assert_eq!(r.err(), Some(derive::DeriveError::Capacity(ViewId::Chars)));
}
