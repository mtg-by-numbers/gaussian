//! Entering-counter grants (CR 614.1c, 614.12, 122.6) for objects that enter
//! face down and for counter accumulation:
//!
//! - A face-down entering object is a 2/2 creature with no subtypes (CR
//!   708.2a): a creature grant or an untyped grant applies to it, a subtype
//!   grant does not, whether it is manifested (a move with `TurnFaceDown`,
//!   CR 701.40a) or a face-down spell resolving (CR 708.4).
//! - A token copy of a face-down permanent copies the face-down profile
//!   (CR 707.2, 708.2a), so it reads as a creature too.
//! - Three distinct granted counter kinds are all placed (CR 122.6).
//! - The object's own entering counters and granted counters of one kind are
//!   one `AddCounters` row (CR 122.6, 616.1).
//!
//! Every engine call runs armed and allocates nothing.
gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::act::{self, ActError, Acted};
use gx_core::replace::ReplError;
use gx_prog::enter::{Entry, Grant};
use gx_prog::filter::Subtypes;
use gx_state::event::{EmitStore, Event, EventKind as K, emit::CREATE_TOKEN};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program, copy_val, face_down};
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx, Source, ViewId, Work};
use gx_view::sba_cand::{counter, counters_in};

type St = n4::Store;
type Dv = n4::Derived;

const SUB_ANGEL: u16 = 1;

const BANNER_GRANTER: u16 = 501;
const UNTYPED_GRANTER: u16 = 502;
const ANGEL_GRANTER: u16 = 503;
const HIDDEN_ANGEL: u16 = 504;
const DEFENSE_GRANTER: u16 = 505;
const LOYALTY_GRANTER: u16 = 506;
const OWN_TWO: u16 = 507;
/// Cards 600..=608 each grant one counter of kind `card - 590` (10..=18).
const KIND_GRANTER_FROM: u16 = 600;

const fn grant(types_any: u16, subtype: u16, counter: u8, n: u8) -> Grant {
    Grant {
        types_any,
        subtype,
        counter,
        n,
        per_types: 0,
        per_subtype: 0,
        flags: 0,
        ..Grant::NONE
    }
}

const CREATURE_GRANTS: [Grant; 1] = [grant(CREATURE, 0, counter::PLUS_ONE, 1)];
const UNTYPED_GRANTS: [Grant; 1] = [grant(0, 0, counter::PLUS_ONE, 2)];
const ANGEL_GRANTS: [Grant; 1] = [grant(0, SUB_ANGEL, counter::PLUS_ONE, 4)];
const DEFENSE_GRANTS: [Grant; 1] = [grant(CREATURE, 0, counter::DEFENSE, 1)];
const LOYALTY_GRANTS: [Grant; 1] = [grant(CREATURE, 0, counter::LOYALTY, 1)];
const KIND_GRANTS: [[Grant; 1]; 9] = {
    let mut out = [[grant(0, 0, 0, 0)]; 9];
    let mut i = 0;
    while i < 9 {
        out[i] = [grant(0, 0, 10 + i as u8, 1)];
        i += 1;
    }
    out
};

struct Book;

impl Program for Book {
    // Only face 0 is a row: any other face byte (a face-down profile's
    // `copy_val::PROFILE` bit included) names nothing, as in a compiled
    // program.
    fn face(&self, card: u16, face: u8) -> Face {
        if face != 0 {
            return Face::default();
        }
        Face {
            types: CREATURE,
            power: 3,
            toughness: 3,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn subtypes(&self, card: u16, face: u8) -> Subtypes {
        match card {
            HIDDEN_ANGEL | ANGEL_GRANTER if face == 0 => [SUB_ANGEL, 0, 0, 0, 0, 0],
            _ => [0; gx_prog::filter::SUBTYPE_CELLS],
        }
    }
    fn has_entries(&self) -> bool {
        true
    }
    fn entry(&self, card: u16, _face: u8) -> Entry {
        if card == OWN_TWO {
            Entry {
                flags: 0,
                counters: [(counter::PLUS_ONE, 2), (0, 0)],
                ..Entry::NONE
            }
        } else {
            Entry::NONE
        }
    }
    fn has_entry_grants(&self) -> bool {
        true
    }
    fn entry_grants(&self, card: u16, _face: u8) -> &[Grant] {
        match card {
            BANNER_GRANTER => &CREATURE_GRANTS,
            UNTYPED_GRANTER => &UNTYPED_GRANTS,
            ANGEL_GRANTER => &ANGEL_GRANTS,
            DEFENSE_GRANTER => &DEFENSE_GRANTS,
            LOYALTY_GRANTER => &LOYALTY_GRANTS,
            c if (KIND_GRANTER_FROM..KIND_GRANTER_FROM + 9).contains(&c) => {
                &KIND_GRANTS[usize::from(c - KIND_GRANTER_FROM)]
            }
            _ => &[],
        }
    }
}

/// Counts the `AddCounters` rows naming an object and keeps the last amount.
#[derive(Default)]
struct CountLog {
    rows: u32,
    last_n: u32,
}

impl FullLog for CountLog {
    fn append(&mut self, ev: &Event) {
        if ev.event_kind() == Some(K::AddCounters) && ev.a != 0 {
            self.rows += 1;
            self.last_n = ev.c() >> 8;
        }
    }
    fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: 0,
            chain_hash: 0,
        }
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

fn new_world() -> (Box<St>, Box<Dv>, Box<Scratch>) {
    (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    )
}

fn put(g: &mut St, d: &mut Dv, seat: u8, zone_id: u8, card: u16) -> ObjRef {
    let slot = {
        let r = g.regions();
        (0..r.slots.len())
            .find(|&i| zone::bit(r.free, i))
            .expect("free slot")
    };
    let ev = Event::zone_move(
        0,
        slot as u32 | u32::from(card) << 16,
        pack_dest(zone_id, Pos::Top),
        Cause::Create,
    )
    .with_b(u32::from(card) | u32::from(seat) << 24);
    let mut log = CountLog::default();
    gx_state::event::emit::<Full, _, _>(g, d, &mut log, &ev, &[]).expect("put")
}

fn free_slot(g: &mut St) -> usize {
    let r = g.regions();
    (0..r.slots.len())
        .find(|&i| zone::bit(r.free, i))
        .expect("free slot")
}

fn counters_of(g: &St, slot: usize, id: u8) -> u32 {
    let f = g.facts();
    counters_in(f.counter_spill, &f.slots[slot], id)
}

fn try_batch(
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    log: &mut CountLog,
    events: &[Event],
) -> Result<Acted, ActError> {
    let _arm = gx_alloc::check::arm();
    let mut pcx = PullCx {
        prog: &Book,
        work: Work::work(x),
    };
    act::act::<Full, _, _>(g, d, log, &mut pcx, events, &[], &[])
}

fn run_batch(g: &mut St, d: &mut Dv, x: &mut Scratch, events: &[Event]) -> CountLog {
    let mut log = CountLog::default();
    let res = try_batch(g, d, x, &mut log, events).expect("act succeeds");
    assert!(matches!(res, Acted::Done { .. }));
    log
}

/// Seat 0 controls a creature granter (+1), an untyped granter (+2) and an
/// Angel granter (+4) on the battlefield.
fn granters(g: &mut St, d: &mut Dv) {
    let bf = zone::battlefield(4);
    put(g, d, 0, bf, BANNER_GRANTER);
    put(g, d, 0, bf, UNTYPED_GRANTER);
    put(g, d, 0, bf, ANGEL_GRANTER);
}

/// CR 708.2a, 701.40a, 614.1c, 614.12: a manifested Angel card enters as a
/// 2/2 creature with no subtypes: the creature and untyped grants apply
/// (1 + 2), the Angel grant does not.
#[test]
fn a_manifested_card_gets_creature_and_untyped_grants() {
    let (mut g, mut d, mut w) = new_world();
    granters(&mut g, &mut d);
    let bf = zone::battlefield(4);
    let c = put(&mut g, &mut d, 0, zone::library(0), HIDDEN_ANGEL);
    let after = ObjRef {
        slot: c.slot,
        incarnation: zone::next_incarnation(c.incarnation),
    };
    let batch = [
        Event::zone_move(0, c.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect),
        Event::new(K::TurnFaceDown, 0)
            .with_a(after.to_u32())
            .with_cause(face_down::PLAIN),
    ];
    run_batch(&mut g, &mut d, &mut w, &batch);
    let s = g.slots[usize::from(c.slot)];
    assert_eq!(s.zone, bf);
    assert_ne!(s.status & status::FACE_DOWN, 0);
    assert_eq!(counters_of(&g, usize::from(c.slot), counter::PLUS_ONE), 3);
}

/// CR 708.2a, 708.4, 614.12: a face-down spell resolving enters as a 2/2
/// creature with no subtypes: 1 + 2 counters, not the Angel grant's 4.
#[test]
fn a_face_down_spell_gets_creature_and_untyped_grants() {
    let (mut g, mut d, mut w) = new_world();
    granters(&mut g, &mut d);
    let bf = zone::battlefield(4);
    let c = put(&mut g, &mut d, 0, zone::stack(4), HIDDEN_ANGEL);
    g.slots[usize::from(c.slot)].status |= status::FACE_DOWN;
    g.slots[usize::from(c.slot)].down = face_down::PLAIN;
    let ev = Event::zone_move(0, c.to_u32(), pack_dest(bf, Pos::Top), Cause::Resolve);
    run_batch(&mut g, &mut d, &mut w, &[ev]);
    let s = g.slots[usize::from(c.slot)];
    assert_eq!(s.zone, bf);
    assert_ne!(s.status & status::FACE_DOWN, 0);
    assert_eq!(counters_of(&g, usize::from(c.slot), counter::PLUS_ONE), 3);
}

/// CR 707.2, 708.2a: a token copy of a face-down permanent copies the
/// face-down profile (a 2/2 creature with no subtypes): the creature and
/// untyped grants apply, the Angel grant does not. The creation row is the
/// one `CREATE_TOKEN_COPY` stages from the source's `chars` copy value.
#[test]
fn a_token_copy_of_a_face_down_permanent_gets_creature_grants() {
    let (mut g, mut d, mut w) = new_world();
    let bf = zone::battlefield(4);
    let src = put(&mut g, &mut d, 0, bf, HIDDEN_ANGEL);
    g.slots[usize::from(src.slot)].status |= status::FACE_DOWN;
    g.slots[usize::from(src.slot)].down = face_down::PLAIN;
    granters(&mut g, &mut d);

    let v = {
        let mut pcx = PullCx {
            prog: &Book,
            work: Work::work(&mut *w),
        };
        pcx.pull(&*g, &mut *d, ViewId::Chars).expect("chars pull");
        chars::get(&d.view(), usize::from(src.slot))
            .expect("source chars")
            .copy
    };
    let face = copy_val::face(v);
    assert_ne!(face & copy_val::PROFILE, 0, "a face-down copy value");

    let s = free_slot(&mut g);
    let card = copy_val::card(v);
    let ev = Event::zone_move(
        0,
        s as u32 | u32::from(card) << 16,
        pack_dest(bf, Pos::Top),
        Cause::Create,
    )
    .with_b(u32::from(card) | u32::from(face) << 16)
    .with_flags(CREATE_TOKEN);
    run_batch(&mut g, &mut d, &mut w, &[ev]);
    assert_eq!(g.slots[s].zone, bf);
    assert_eq!(counters_of(&g, s, counter::PLUS_ONE), 3);
}

/// CR 614.1c, 122.6: three granters of three distinct counter kinds each
/// place their counters on the entering creature.
#[test]
fn three_distinct_granted_counter_kinds_are_all_placed() {
    let (mut g, mut d, mut w) = new_world();
    let bf = zone::battlefield(4);
    put(&mut g, &mut d, 0, bf, BANNER_GRANTER);
    put(&mut g, &mut d, 0, bf, DEFENSE_GRANTER);
    put(&mut g, &mut d, 0, bf, LOYALTY_GRANTER);
    let c = put(&mut g, &mut d, 0, zone::hand(0), HIDDEN_ANGEL);
    let ev = Event::zone_move(0, c.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
    run_batch(&mut g, &mut d, &mut w, &[ev]);
    let si = usize::from(c.slot);
    assert_eq!(counters_of(&g, si, counter::PLUS_ONE), 1);
    assert_eq!(counters_of(&g, si, counter::DEFENSE), 1);
    assert_eq!(counters_of(&g, si, counter::LOYALTY), 1);
}

/// A ninth distinct counter kind on one entering object is a counted
/// capacity stall (`ReplError::Staging`), never a panic or a dropped kind.
#[test]
fn a_ninth_distinct_counter_kind_is_a_capacity_stall() {
    let (mut g, mut d, mut w) = new_world();
    let bf = zone::battlefield(4);
    for i in 0..9 {
        put(&mut g, &mut d, 0, bf, KIND_GRANTER_FROM + i);
    }
    let c = put(&mut g, &mut d, 0, zone::hand(0), HIDDEN_ANGEL);
    let ev = Event::zone_move(0, c.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
    let mut log = CountLog::default();
    let res = try_batch(&mut g, &mut d, &mut w, &mut log, &[ev]);
    assert!(matches!(res, Err(ActError::Replace(ReplError::Staging))));
}

/// Eight distinct counter kinds fit: each is placed.
#[test]
fn eight_distinct_counter_kinds_are_all_placed() {
    let (mut g, mut d, mut w) = new_world();
    let bf = zone::battlefield(4);
    for i in 0..8 {
        put(&mut g, &mut d, 0, bf, KIND_GRANTER_FROM + i);
    }
    let c = put(&mut g, &mut d, 0, zone::hand(0), HIDDEN_ANGEL);
    let ev = Event::zone_move(0, c.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
    run_batch(&mut g, &mut d, &mut w, &[ev]);
    for k in 0..8u8 {
        assert_eq!(counters_of(&g, usize::from(c.slot), 10 + k), 1, "kind {k}");
    }
}

/// CR 122.6, 616.1: "enters with two +1/+1 counters" plus a granted +1/+1
/// counter is one event putting three counters: one `AddCounters` row.
#[test]
fn own_and_granted_counters_of_one_kind_are_one_row() {
    let (mut g, mut d, mut w) = new_world();
    let bf = zone::battlefield(4);
    put(&mut g, &mut d, 0, bf, BANNER_GRANTER);
    let c = put(&mut g, &mut d, 0, zone::hand(0), OWN_TWO);
    let ev = Event::zone_move(0, c.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
    let log = run_batch(&mut g, &mut d, &mut w, &[ev]);
    assert_eq!(counters_of(&g, usize::from(c.slot), counter::PLUS_ONE), 3);
    assert_eq!(log.rows, 1, "one AddCounters row");
    assert_eq!(log.last_n, 3);
}
