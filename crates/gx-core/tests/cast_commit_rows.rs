//! Journal batches when casting a commander from the graveyard while its
//! CR 903.9a return is pending (CR 601.2a, 601.2i, 608.2g, 903.9a).
//!
//! The `Undesignate` that clears the pending return rides on the `PushSpell`
//! batch (CR 601.2a, 903.9a); `CastCommitted` (CR 601.2i) carries no
//! commander-undesignate probe and lands as a single-row batch. Invented
//! cards only. Every engine call runs armed with zero allocations.

gx_alloc::install!();

use core::mem::offset_of;

use gx_compile::layout::types;
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, cast, step,
};
use gx_core::legal::{self, class, code};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Spell, Timing};
use gx_state::event::emit::commander as cmdr;
use gx_state::event::{Event, EventKind as K, designation, emit, mana};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;

const CARD: u16 = 301;
const RECAST: u16 = 302;
const MANA_SRC: u16 = 303;
const ROUTINE: u16 = 9;
const RECAST_ROUTINE: u16 = 10;
const MANA_ROUTINE: u16 = 11;
const ADD_ONE: [u32; 1] = [mana::word(mana::key(0, 5, mana::GENERIC), 1)];

struct Book {
    recast_ops: [Op; 8],
    recast_n: usize,
    mana_ops: [Op; 3],
    consts: [u32; 1],
}

impl Book {
    fn new() -> Self {
        let mut recast_ops = [Op::ZERO; 8];
        let text = "\
LOAD r1, k0
SET_ADD s0, r1, #0
CAST s0, #0, #65535
RET";
        let recast_n = assemble(text, &mut recast_ops).unwrap() + 1;
        let mut mana_ops = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut mana_ops).unwrap();
        Self {
            recast_ops,
            recast_n,
            mana_ops,
            consts: [0],
        }
    }

    fn cmdr_spell(&self) -> Spell<'_> {
        let mut cost = [0u8; 8];
        cost[GENERIC] = 2;
        Spell {
            cost,
            timing: Timing::Instant,
            regs: 1,
            routine: ROUTINE,
            ..Spell::EMPTY
        }
    }

    fn recast_spell(&self) -> Spell<'_> {
        Spell {
            cost: [0; 8],
            timing: Timing::Instant,
            ops: &self.recast_ops[..self.recast_n],
            consts: &self.consts,
            regs: 0x12,
            routine: RECAST_ROUTINE,
            ..Spell::EMPTY
        }
    }

    fn mana_ability(&self) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: true,
            effect: Spell {
                ops: &self.mana_ops,
                consts: &ADD_ONE,
                regs: 1,
                routine: MANA_ROUTINE,
                timing: Timing::Instant,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        if card == RECAST {
            return Face {
                types: types::INSTANT,
                name: 2,
                ..Face::default()
            };
        }
        if card == MANA_SRC {
            return Face {
                types: types::LAND,
                name: 3,
                ..Face::default()
            };
        }
        Face {
            types: types::CREATURE,
            power: 2,
            toughness: 2,
            name: 1,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        match card {
            CARD => Some(self.cmdr_spell()),
            RECAST => Some(self.recast_spell()),
            _ => None,
        }
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        match r {
            ROUTINE => Some(self.cmdr_spell()),
            RECAST_ROUTINE => Some(self.recast_spell()),
            _ => None,
        }
    }
    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        matches!((card, face, i), (MANA_SRC, 0, 0)).then(|| self.mana_ability())
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == MANA_ROUTINE).then(|| self.mana_ability())
    }
}

struct Log {
    ev: [Event; 8192],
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
        FullMark::ZERO
    }
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
    book: Book,
    next: u16,
}

const DECK: [u16; 12] = [CARD; 12];

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl W {
    /// A four-seat Commander game (format row 0) at its first priority decision.
    fn new(seed: u64) -> (W, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 8192],
                n: 0,
            }),
            book: Book::new(),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 40,
                    format: 0,
                },
            )
            .unwrap()
        });
        let o = w.step();
        let d = w.until(o, |_, d| d.kind == DecisionKind::Priority);
        (w, decision(d))
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut *self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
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

    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..2000 {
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

    fn index_of(&mut self, d: &Decision, want: u32) -> Option<u16> {
        let posing = d.frame;
        let kind = d.kind;
        let count = d.count;
        self.with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count))
                .find(|&i| legal::nth(cx, f, kind, i) == Some(want))
                .map(|i| i as u16)
        })
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    fn create(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Top), Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    fn commander(&mut self, owner: u8, z: u8, k: u8) -> ObjRef {
        let r = self.create(CARD, owner, z);
        let mark = Event::new(K::Designate, 0)
            .with_a(r.to_u32())
            .with_c(u32::from(designation::COMMANDER) | u32::from(k + 1) << 8);
        self.em(mark);
        r
    }

    fn move_to(&mut self, o: ObjRef, z: u8, cause: Cause) -> ObjRef {
        self.em(Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(z, Pos::Top),
            cause,
        ))
    }

    fn add_mana(&mut self, seat: u8, n: u8) {
        let key = mana::key(0, 5, mana::GENERIC);
        self.em(Event::new(K::AddMana, 0)
            .with_seat(seat)
            .with_c(mana::word(key, n)));
    }

    fn pool_units(&self, seat: usize) -> u32 {
        (0..mana::CELLS)
            .map(|i| u32::from(mana::count(mana::cell(&self.g.seats[seat].mana_pool, i))))
            .sum()
    }
}

/// CR 601.2i, 903.9a: casting a commander from its graveyard while its 903.9a
/// return is pending clears the return with a single `Undesignate` row on
/// `PushSpell`'s batch, and `CastCommitted` lands in its own single-row batch.
#[test]
fn commander_cast_from_graveyard_keeps_single_undesignate_and_single_commit_row() {
    let (mut w, d0) = W::new(7);
    let seat = d0.seat;
    let cmd = w.commander(seat, zone::battlefield(n4::N), 0);
    let helper = w.create(RECAST, seat, zone::hand(usize::from(seat)));

    // Advance past `d0` to `seat`'s next priority so `helper` is in the legal list.
    let o = w.apply(&d0, 0);
    let d = decision(w.until(o, |_, d| d.kind == DecisionKind::Priority && d.seat == seat));
    let idx = w
        .index_of(&d, code(class::CAST, cast::operand(helper.slot, 0, 0)))
        .expect("helper listed from hand");
    let mut o = w.apply(&d, idx);
    // Three seats pass; the fourth seat's pass resolves `helper` before any SBA check.
    for _ in 0..3 {
        let p = decision(o);
        assert_eq!(p.kind, DecisionKind::Priority);
        o = w.apply(&p, 0);
    }
    let last = decision(o);
    assert_eq!(last.kind, DecisionKind::Priority);

    // Move the commander to its owner's graveyard so its CR 903.9a return is pending.
    let dead = w.move_to(cmd, zone::graveyard(usize::from(seat)), Cause::Destroy);
    let bit = cmdr::return_bit(0);
    assert_ne!(
        cmdr::flags(&w.g.seats[usize::from(seat)]) & bit,
        0,
        "CR 903.9a: return must be pending before the cast"
    );
    w.add_mana(seat, 2);
    w.book.consts[0] = dead.to_u32();

    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    let after = decision(w.apply(&last, 0));
    assert_eq!(armed.disarm(), 0);

    assert_eq!(
        after.kind,
        DecisionKind::Priority,
        "CR 601.2i, 903.9a: cast completed and no 903.9a offer remains"
    );
    assert_eq!(
        w.g.slots[dead.slot as usize].zone,
        zone::stack(n4::N),
        "commander is now a spell on the stack"
    );
    assert_eq!(w.pool_units(usize::from(seat)), 0, "commander cost paid");
    assert_eq!(
        cmdr::flags(&w.g.seats[usize::from(seat)]) & bit,
        0,
        "CR 903.9a: pending return cleared by the cast"
    );

    let rows = &w.log.ev[from..w.log.n.min(8192)];
    let pushes: Vec<Event> = rows
        .iter()
        .copied()
        .filter(|e| e.event_kind() == Some(K::PushSpell))
        .collect();
    assert_eq!(pushes.len(), 1, "one PushSpell for the cast");
    let push = pushes[0];
    assert_ne!(push.batch, 0);

    let undesignates: Vec<Event> = rows
        .iter()
        .copied()
        .filter(|e| e.event_kind() == Some(K::Undesignate))
        .collect();
    assert_eq!(
        undesignates.len(),
        1,
        "CR 903.9a: whole cast holds exactly one Undesignate row"
    );
    assert_eq!(
        undesignates[0].batch, push.batch,
        "CR 903.9a: the Undesignate rides on PushSpell's batch"
    );
    assert_eq!(
        undesignates[0].c(),
        u32::from(designation::CMDR_RETURN) | (1 << 8),
        "CR 903.9a: clears commander 0's pending return bit"
    );

    let commits: Vec<Event> = rows
        .iter()
        .copied()
        .filter(|e| e.event_kind() == Some(K::CastCommitted))
        .collect();
    assert_eq!(commits.len(), 1, "CR 601.2i: one CastCommitted row");
    let committed = commits[0];
    assert_ne!(committed.batch, 0);
    assert_ne!(committed.batch, push.batch);

    let commit_batch_rows: Vec<Event> = rows
        .iter()
        .copied()
        .filter(|e| e.batch == committed.batch)
        .collect();
    assert_eq!(
        commit_batch_rows.len(),
        1,
        "CR 601.2i: CastCommitted's batch holds exactly one row: {commit_batch_rows:?}"
    );
}

/// CR 601.2i, 903.9a: the commit stage proposes `CastCommitted` directly and
/// adds no `Undesignate` row even if the cast commander slot is in a 903.9a
/// return zone with its return bit pending; reverting `cast.rs:613` to
/// `begin::push_spell` fails this test.
#[test]
fn commit_stage_adds_no_undesignate_for_a_pending_return() {
    let (mut w, d0) = W::new(7);
    let seat = d0.seat;
    let cmd = w.commander(seat, zone::hand(usize::from(seat)), 0);
    // Two mana sources so the commander is castable and the mana window pauses
    // at stage::MANA (the last decision before stage::COMMIT).
    let _s0 = w.create(MANA_SRC, seat, zone::battlefield(n4::N));
    let _s1 = w.create(MANA_SRC, seat, zone::battlefield(n4::N));

    let o = w.apply(&d0, 0);
    let d = decision(w.until(o, |_, d| d.kind == DecisionKind::Priority && d.seat == seat));
    w.add_mana(seat, 2);
    let idx = w
        .index_of(&d, code(class::CAST, cast::operand(cmd.slot, 0, 0)))
        .expect("commander listed from hand");

    let mana_d = decision(w.apply(&d, idx));
    assert_eq!(mana_d.kind, DecisionKind::Choose);
    let on_stack = ObjRef {
        slot: cmd.slot,
        incarnation: w.g.slots[cmd.slot as usize].incarnation,
    };
    assert_eq!(w.g.slots[cmd.slot as usize].zone, zone::stack(n4::N));
    let frame_obj = w.with(|cx| {
        let f = cx.frame(mana_d.frame).expect("cast frame live");
        assert_eq!(f.kind, FrameKind::Cast);
        assert_eq!(f.pc, cast::stage::MANA);
        ObjRef::from_u32(cx.read(f.at as usize + offset_of!(CastFrame, obj), 4) as u32)
    });
    assert_eq!(frame_obj, on_stack);

    // White-box setup: move the cast commander slot into its owner's graveyard
    // through `emit` (keeping zone segments consistent and setting the 903.9a
    // pending-return bit) and point `CastFrame.obj` at that live incarnation.
    let in_gy = w.move_to(on_stack, zone::graveyard(usize::from(seat)), Cause::Destroy);
    assert!(
        cmdr::returns_from(w.g.slots[in_gy.slot as usize].zone, n4::N),
        "CR 903.9a: graveyard is a return zone"
    );
    assert_ne!(
        cmdr::flags(&w.g.seats[usize::from(seat)]) & cmdr::return_bit(0),
        0,
        "CR 903.9a: return bit must be pending before commit"
    );
    w.with(|cx| {
        cx.set(
            mana_d.frame as usize + offset_of!(CastFrame, obj),
            4,
            u64::from(in_gy.to_u32()),
        )
        .unwrap();
    });
    // `cx.set` emits `FrameSet`, which bumps `control`'s generation; re-read
    // the still-pending mana-window decision for its current tag.
    let mana_d = decision(w.step());

    let done_idx = w
        .index_of(&mana_d, code(class::DONE, 0))
        .expect("DONE listed in mana window");
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    let _after = decision(w.apply(&mana_d, done_idx));
    assert_eq!(armed.disarm(), 0);

    let rows = &w.log.ev[from..w.log.n.min(8192)];
    let commits: Vec<Event> = rows
        .iter()
        .copied()
        .filter(|e| e.event_kind() == Some(K::CastCommitted))
        .collect();
    assert_eq!(commits.len(), 1, "CR 601.2i: one CastCommitted row");
    let committed = commits[0];
    assert_ne!(committed.batch, 0);

    let commit_batch_rows: Vec<Event> = rows
        .iter()
        .copied()
        .filter(|e| e.batch == committed.batch)
        .collect();
    assert_eq!(
        commit_batch_rows.len(),
        1,
        "CR 601.2i, 903.9a: CastCommitted's batch holds exactly one row: {commit_batch_rows:?}"
    );
    assert!(
        !commit_batch_rows
            .iter()
            .any(|e| e.event_kind() == Some(K::Undesignate)),
        "CR 601.2i, 903.9a: commit stage emits no Undesignate row: {commit_batch_rows:?}"
    );
}
