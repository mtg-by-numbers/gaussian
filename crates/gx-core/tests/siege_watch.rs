//! SiegeWatch capacity and batch defense-add netting (CR 310.12b):
//! - Up to `WATCH_MAX` (16) distinct Sieges in one batch are watched without loss.
//! - A 17th distinct Siege returns `ActError::Trigger(TrigError::Full)` (counted stall).
//! - A repeated removal on an already-watched Siege at capacity still fits.
//! - Defense counters added in the same batch are netted before deciding whether
//!   a departed Siege lost its last defense counter.

gx_alloc::install!();

use gx_compile::layout::types::{BATTLE, CREATURE};
use gx_core::act::{self, ActError};
use gx_core::trigger::siege::{SIEGE_DEFEAT, WATCH_MAX};
use gx_core::trigger::{self, TrigError};
use gx_state::event::{EmitStore, Event, EventKind as K, designation, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program, layout};
use gx_view::derive::PullCx;
use gx_view::sba_cand::counter;

type St = n4::Store;
type Dv = n4::Derived;

const SIEGE_SUBTYPE: u16 = 1;
const FRONTIER_ID: u16 = 101;

struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, face: u8) -> Face {
        match (card, face) {
            (FRONTIER_ID, 0) => Face {
                types: BATTLE,
                name: 1010,
                mana_value: 2,
                ..Face::default()
            },
            (FRONTIER_ID, 1) => Face {
                types: CREATURE,
                power: 4,
                toughness: 4,
                name: 1011,
                no_cost: true,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn layout(&self, card: u16) -> u8 {
        if card == FRONTIER_ID {
            layout::TRANSFORMING
        } else {
            layout::NORMAL
        }
    }

    fn features(&self) -> Features {
        Features {
            faces: true,
            ..Features::NONE
        }
    }

    fn subtypes(&self, card: u16, face: u8) -> gx_prog::filter::Subtypes {
        if card == FRONTIER_ID && face == 0 {
            [SIEGE_SUBTYPE, 0, 0, 0, 0, 0]
        } else {
            [0; gx_prog::filter::SUBTYPE_CELLS]
        }
    }

    fn siege_subtype(&self) -> u16 {
        SIEGE_SUBTYPE
    }
}

static PROG: Cards = Cards;

struct Sink;

impl FullLog for Sink {
    fn append(&mut self, _: &Event) {}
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

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Sink,
    next: u16,
}

impl World {
    fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Sink,
            next: 100,
        }
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap()
    }

    fn create_siege(&mut self, owner: u8, defense: u32, protector: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let bf = zone::battlefield(n4::N);
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(bf, Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(FRONTIER_ID) | u32::from(owner) << 24);
        let obj = self.em(ev);
        let sl = &mut self.g.slots[obj.slot as usize];
        sl.set_controller(owner);
        sl.status &= !status::SICK;
        if defense > 0 {
            self.em(add_def(obj, defense));
        }
        self.em(Event::new(K::Designate, 0)
            .with_a(obj.to_u32())
            .with_c(u32::from(designation::PROTECTOR) | (u32::from(protector) + 1) << 8));
        obj
    }

    fn act_batch(&mut self, rows: &[Event]) -> Result<(), ActError> {
        let mut pcx = PullCx::new(&PROG, &mut *self.x);
        act::act::<Full, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut pcx,
            rows,
            &[],
            &[],
        )
        .map(|_| ())
    }

    fn pending_siege_defeats(&mut self) -> Vec<u32> {
        let r = self.g.regions();
        r.pending
            .iter()
            .enumerate()
            .filter(|(i, p)| {
                r.pending_free
                    .get(i / 32)
                    .is_some_and(|w| w & (1 << (i % 32)) == 0)
                    && p.ability == SIEGE_DEFEAT
            })
            .map(|(_, p)| p.source)
            .collect()
    }
}

fn rem_def(obj: ObjRef, n: u32) -> Event {
    Event::new(K::RemoveCounters, 0)
        .with_a(obj.to_u32())
        .with_c(u32::from(counter::DEFENSE) | n << 8)
}

fn add_def(obj: ObjRef, n: u32) -> Event {
    Event::new(K::AddCounters, 0)
        .with_a(obj.to_u32())
        .with_c(u32::from(counter::DEFENSE) | n << 8)
}

#[test]
fn sixteen_distinct_sieges_in_one_batch_all_watched_and_extra_row_on_same_fits() {
    let mut w = World::new();
    let mut sieges = Vec::with_capacity(WATCH_MAX);
    for i in 0..WATCH_MAX {
        let def = if i + 1 == WATCH_MAX { 3 } else { 5 };
        sieges.push(w.create_siege(0, def, 1));
    }
    let mut rows: Vec<Event> = sieges.iter().map(|&o| rem_def(o, 2)).collect();
    // Second removal row on the 16th Siege brings it to 0 without adding a 17th candidate.
    rows.push(rem_def(sieges[WATCH_MAX - 1], 1));

    let armed = gx_alloc::check::arm();
    w.act_batch(&rows).expect("16 distinct Sieges fit");
    assert_eq!(armed.disarm(), 0, "engine must not allocate");

    assert_eq!(
        w.pending_siege_defeats(),
        vec![sieges[WATCH_MAX - 1].to_u32()]
    );
}

#[test]
fn seventeenth_distinct_siege_returns_full_stall_without_dropping_trigger() {
    let mut w = World::new();
    let mut sieges = Vec::with_capacity(WATCH_MAX + 1);
    for _ in 0..=WATCH_MAX {
        sieges.push(w.create_siege(0, 3, 1));
    }
    let rows: Vec<Event> = sieges.iter().map(|&o| rem_def(o, 3)).collect();

    let armed = gx_alloc::check::arm();
    let err = w.act_batch(&rows).expect_err("17th distinct Siege stalls");
    assert_eq!(armed.disarm(), 0, "engine must not allocate");

    assert_eq!(err, ActError::Trigger(TrigError::Full));
    assert!(matches!(
        trigger::step_error(TrigError::Full),
        gx_core::control::StepError::Stall(_)
    ));
    assert!(
        w.pending_siege_defeats().is_empty(),
        "failed batch must not pend triggers"
    );
}

#[test]
fn departed_siege_nets_defense_added_in_same_batch() {
    let mut w = World::new();
    let held = w.create_siege(0, 2, 1);
    let defeated = w.create_siege(0, 2, 1);
    let stayed = w.create_siege(0, 2, 1);
    let gy = zone::graveyard(0);

    let rows = [
        // pre 2, +1, -2, leaves -> net 1 left, not defeated
        add_def(held, 1),
        rem_def(held, 2),
        Event::zone_move(0, held.to_u32(), pack_dest(gy, Pos::Top), Cause::Destroy),
        // pre 2, +1, -3, leaves -> net 0 left, defeated
        add_def(defeated, 1),
        rem_def(defeated, 3),
        Event::zone_move(
            0,
            defeated.to_u32(),
            pack_dest(gy, Pos::Top),
            Cause::Destroy,
        ),
        // pre 2, +1, -2, stays -> live count 1, not defeated
        add_def(stayed, 1),
        rem_def(stayed, 2),
    ];

    let armed = gx_alloc::check::arm();
    w.act_batch(&rows).expect("batch commits");
    assert_eq!(armed.disarm(), 0, "engine must not allocate");

    assert_eq!(w.pending_siege_defeats(), vec![defeated.to_u32()]);
}
