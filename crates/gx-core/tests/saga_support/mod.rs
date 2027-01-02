//! A hand-written test program and world for the Saga engine tests
//! (`saga_chapters.rs`, `saga_sba.rs`): three- and four-chapter Sagas, a Saga
//! with no chapter, and a Saga with one extra non-chapter trigger.

#![allow(dead_code)]

use gx_compile::layout::types::ENCHANTMENT;
use gx_core::act::{self, ActError};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_prog::filter::Filter as PFilter;
use gx_prog::op::d02_ir_program_filters::Op as ProgOp;
use gx_prog::op::{Ctx as OpCtx, Mode, Opcode};
use gx_prog::spell::{On, Spell, Trigger, seat as trig_seat, this as trig_this};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::derive::{PullCx, Source};
use gx_view::sba_cand::counter;

pub type St = n4::Store;
pub type Dv = n4::Derived;

pub const SAGA_SUBTYPE: u16 = 7;

/// Three chapters (I gains 1, II gains 2, III gains 4).
pub const THREE: u16 = 101;
/// Four chapters (each gains 1).
pub const FOUR: u16 = 102;
/// A Saga with no chapter ability.
pub const BARE: u16 = 103;
/// Three chapters plus a non-chapter trigger on any life gain.
pub const EXTRA: u16 = 104;

/// Three chapters with read ahead (no intrinsic lore counter).
pub const AHEAD3: u16 = 105;
/// Four chapters with read ahead.
pub const AHEAD4: u16 = 106;

pub const CH1: u16 = 301;
pub const CH2: u16 = 302;
pub const CH3: u16 = 303;
pub const FCH1: u16 = 311;
pub const FCH4: u16 = 314;
pub const EXTRA_RT: u16 = 321;
pub const LOSE_ALL_RT: u16 = 901;

const fn op(opcode: Opcode, modes: u8, a: u16, b: u16, c: u16) -> ProgOp {
    ProgOp::new(opcode, modes, a, b, c)
}

const fn gain(n: u16) -> [ProgOp; 2] {
    [
        op(
            Opcode::GainLife,
            (Mode::Ctx as u8) | ((Mode::Imm as u8) << 2),
            OpCtx::Controller as u16,
            n,
            0,
        ),
        ProgOp::ZERO,
    ]
}

static GAIN1: [ProgOp; 2] = gain(1);
static GAIN2: [ProgOp; 2] = gain(2);
static GAIN4: [ProgOp; 2] = gain(4);
static RET: [ProgOp; 1] = [ProgOp::ZERO];

/// `(routine, ops)` of the trigger rows of `card`, in order.
type Row = (u16, &'static [ProgOp]);
static THREE_ROWS: [Row; 3] = [(CH1, &GAIN1), (CH2, &GAIN2), (CH3, &GAIN4)];
static FOUR_ROWS: [Row; 4] = [(311, &GAIN1), (312, &GAIN1), (313, &GAIN1), (FCH4, &GAIN1)];

fn rows(card: u16) -> &'static [Row] {
    match card {
        THREE | EXTRA | AHEAD3 => &THREE_ROWS,
        FOUR | AHEAD4 => &FOUR_ROWS,
        _ => &[],
    }
}

fn row_of(routine: u16) -> Option<(u16, u8)> {
    [THREE, FOUR].into_iter().find_map(|c| {
        rows(c)
            .iter()
            .position(|r| r.0 == routine)
            .map(|k| (c, k as u8))
    })
}

pub struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, face: u8) -> Face {
        match (card, face) {
            (THREE | FOUR | BARE | EXTRA | AHEAD3 | AHEAD4, 0) => Face {
                types: ENCHANTMENT,
                name: u32::from(card) * 10,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn features(&self) -> Features {
        Features {
            faces: true,
            triggers: true,
            ..Features::NONE
        }
    }

    fn subtypes(&self, card: u16, face: u8) -> gx_prog::filter::Subtypes {
        if face == 0 && matches!(card, THREE | FOUR | BARE | EXTRA | AHEAD3 | AHEAD4) {
            [SAGA_SUBTYPE, 0, 0, 0, 0, 0]
        } else {
            [0; gx_prog::filter::SUBTYPE_CELLS]
        }
    }

    fn has_sagas(&self) -> bool {
        true
    }

    fn saga_subtype(&self) -> u16 {
        SAGA_SUBTYPE
    }

    fn final_chapter(&self, card: u16, face: u8) -> u8 {
        match (card, face) {
            (THREE | EXTRA | AHEAD3, 0) => 3,
            (FOUR | AHEAD4, 0) => 4,
            _ => 0,
        }
    }

    fn trigger_chapter(&self, card: u16, face: u8, i: u8) -> u8 {
        match (card, face) {
            (THREE | EXTRA | FOUR | AHEAD3 | AHEAD4, 0) if usize::from(i) < rows(card).len() => {
                i + 1
            }
            _ => 0,
        }
    }

    fn read_ahead(&self, card: u16, face: u8) -> bool {
        face == 0 && matches!(card, AHEAD3 | AHEAD4)
    }

    fn has_entries(&self) -> bool {
        true
    }

    fn entry(&self, card: u16, _face: u8) -> gx_prog::enter::Entry {
        if matches!(card, THREE | FOUR | EXTRA) {
            gx_prog::enter::Entry {
                counters: [(counter::LORE, 1), (0, 0)],
                ..gx_prog::enter::Entry::NONE
            }
        } else {
            gx_prog::enter::Entry::NONE
        }
    }

    fn trigger(&self, card: u16, face: u8, i: u8) -> Option<Trigger<'_>> {
        if face != 0 {
            return None;
        }
        if let Some(&(routine, ops)) = rows(card).get(usize::from(i)) {
            return Some(Trigger {
                on: On::Chapter,
                seat: trig_seat::ANY,
                this: trig_this::SOURCE,
                filter: PFilter::ANY,
                effect: Spell {
                    ops,
                    routine,
                    ..Spell::EMPTY
                },
            });
        }
        (card == EXTRA && i == 3).then_some(Trigger {
            on: On::GainLife,
            seat: trig_seat::ANY,
            this: 0,
            filter: PFilter::ANY,
            effect: Spell {
                ops: &RET,
                routine: EXTRA_RT,
                ..Spell::EMPTY
            },
        })
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        if routine == EXTRA_RT {
            return self.trigger(EXTRA, 0, 3);
        }
        row_of(routine).and_then(|(c, k)| self.trigger(c, 0, k))
    }

    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        (routine == LOSE_ALL_RT && part == 0).then_some(Part {
            ext: 0,
            layer: layer::L6,
            op: Op::RemoveAll,
            arg: 0,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }
}

pub static PROG: Cards = Cards;

pub struct Log {
    ev: Box<[Event]>,
    n: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.ev.get_mut(self.n) {
            *e = *ev;
        }
        self.n += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: self.n as u64,
            chain_hash: 0,
        }
    }
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, m: FullMark) -> Result<(), FullLogError> {
        self.n = m.ring_tail as usize;
        Ok(())
    }
}

pub struct W {
    pub g: Box<St>,
    pub d: Box<Dv>,
    pub x: Box<Scratch>,
    pub log: Box<Log>,
    next: u16,
}

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

impl W {
    /// A four-seat game stopped at the first upkeep priority.
    pub fn new(seed: u64) -> W {
        let mut w = W::started(seed);
        let o = w.step();
        w.until(o, |w, d| {
            d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == 1
        });
        w
    }

    /// A four-seat game dealt and ready to enter its first turn: no decision
    /// is posed yet, so a suspended batch's own choice is the first one.
    pub fn started(seed: u64) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: vec![Event::ZERO; 8192].into_boxed_slice(),
                n: 0,
            }),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        w
    }

    pub fn active(&self) -> u8 {
        self.g.turn_plan.active
    }

    pub fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    pub fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    pub fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    /// Plays on (every seat passes) to the first priority decision at step
    /// `cursor` of the turn, and returns it.
    pub fn play_to(&mut self, cursor: u8) -> Decision {
        let o = self.step();
        let Outcome::Decision(d) = self.until(o, |w, d| {
            d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == cursor
        }) else {
            panic!("expected priority at step {cursor}");
        };
        d
    }

    /// Passes priority until the stack is empty again.
    pub fn resolve_all(&mut self, d: &Decision) -> Decision {
        let o = self.apply(d, 0);
        let Outcome::Decision(d) = self.until(o, |w, d| {
            d.kind == DecisionKind::Priority && w.stack_len() == 0
        }) else {
            panic!("expected priority with an empty stack");
        };
        d
    }

    pub fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    /// Proposes `rows` through `act` (replacements and triggers apply).
    pub fn try_act(&mut self, rows: &[Event]) -> Result<(), ActError> {
        let mut pcx = PullCx::new(&PROG, &mut *self.x);
        act::act::<Full, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut pcx,
            rows,
            &[],
            &[],
        )
        .map(|_| ())
    }

    pub fn act_events(&mut self, rows: &[Event]) {
        self.try_act(rows).unwrap();
    }

    pub fn create_in(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = self.em(ev);
        if z == zone::battlefield(n4::N) {
            let sl = &mut self.g.slots[usize::from(r.slot)];
            sl.set_controller(owner);
            sl.status &= !zone::status::SICK;
        }
        r
    }

    /// A permanent put onto the battlefield without an entering event: no
    /// entry counters and no trigger.
    pub fn create_bf(&mut self, card: u16, owner: u8) -> ObjRef {
        self.create_in(card, owner, zone::battlefield(n4::N))
    }

    /// Lore counters written without observation.
    pub fn quiet_lore(&mut self, o: ObjRef, n: u32) {
        self.em(lore_row(o, n));
    }

    pub fn lore(&self, o: ObjRef) -> u32 {
        let f = self.g.facts();
        gx_view::sba_cand::counters_in(
            f.counter_spill,
            &f.slots[usize::from(o.slot)],
            counter::LORE,
        )
    }

    /// `(source, ability)` of every pending trigger.
    pub fn pending(&self) -> Vec<(u32, u16)> {
        self.g
            .pending
            .iter()
            .enumerate()
            .filter(|&(i, _)| self.g.pending_free[i / 32] & (1 << (i % 32)) == 0)
            .map(|(_, p)| (p.source, p.ability))
            .collect()
    }

    /// The routines of the pending triggers, sorted.
    pub fn pending_routines(&self) -> Vec<u16> {
        let mut v: Vec<u16> = self.pending().into_iter().map(|p| p.1).collect();
        v.sort_unstable();
        v
    }

    pub fn stack_len(&self) -> usize {
        let r = self.g.facts();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }

    pub fn life(&self, seat: u8) -> i32 {
        self.g.seats[usize::from(seat)].life
    }

    pub fn zone_of(&self, o: ObjRef) -> u8 {
        self.g.slots[usize::from(o.slot)].zone
    }

    pub fn on_battlefield(&self, o: ObjRef) -> bool {
        self.zone_of(o) == zone::battlefield(n4::N)
    }

    /// Whether the log holds a `ZoneMove` of `o` made with `cause`.
    pub fn moved_by(&self, o: ObjRef, cause: Cause) -> bool {
        self.log.ev[..self.log.n.min(self.log.ev.len())]
            .iter()
            .any(|e| {
                e.event_kind() == Some(K::ZoneMove) && e.a == o.to_u32() && e.cause == cause as u8
            })
    }

    /// A layer-6 "loses all abilities" effect on `scope`.
    pub fn lose_all_abilities(&mut self, ctl: u8, scope: ObjRef) {
        let k = (0..self.g.ce.len())
            .find(|&k| self.g.ce_free[k / 32] & (1 << (k % 32)) != 0)
            .expect("free ce record");
        let mut rec = CeRecord {
            src: scope.to_u32(),
            scope: scope.to_u32(),
            routine: LOSE_ALL_RT,
            dur_kind: dur::END_OF_TURN,
            ..CeRecord::ZERO
        };
        rec.set_controller(ctl);
        rec.set_flags(ce_flag::LOCKED);
        let mut words = [0u16; RECORD_WORDS];
        assert!(record_to_words(&rec, &mut words));
        let ev = Event::new(K::CeAdd, 0).with_a(0).with_c(k as u32);
        let mut pcx = PullCx::new(&PROG, &mut *self.x);
        act::act::<Full, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut pcx,
            &[ev],
            &[],
            &words,
        )
        .unwrap();
    }
}

/// An add of `n` lore counters to `o`.
pub fn lore_row(o: ObjRef, n: u32) -> Event {
    Event::new(K::AddCounters, 0)
        .with_a(o.to_u32())
        .with_c(u32::from(counter::LORE) | n << 8)
}

/// A removal of `n` lore counters from `o`.
pub fn unlore_row(o: ObjRef, n: u32) -> Event {
    Event::new(K::RemoveCounters, 0)
        .with_a(o.to_u32())
        .with_c(u32::from(counter::LORE) | n << 8)
}

/// A move of `o` from its zone onto the battlefield (it enters).
pub fn enter_row(o: ObjRef) -> Event {
    Event::zone_move(
        0,
        o.to_u32(),
        pack_dest(zone::battlefield(n4::N), Pos::Top),
        Cause::Effect,
    )
}

/// A gain of `n` life by `seat`.
pub fn gain_row(seat: u8, n: u32) -> Event {
    Event::gain_life(0, seat, n, 0)
}
