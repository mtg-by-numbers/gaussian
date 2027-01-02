//! Held-object sets owned by a delayed trigger record (CR 603.7a, 603.7b,
//! 603.7c, 400.7, 608.2b, 800.4a).
//!
//! Each `DELAY` with `gx_prog::delayed::HELD` writes one `Delayed` record with
//! `link::HELD` (bit 4) and one `LinkSet` row (`marks::link::HELD`,
//! `value = row`) per live member in the named set register, up to
//! `stack_word::MAX_GROUP` (320). On fire, `trigger::held::pend` carries only
//! that record's own live members as a live event group; when the record ends
//! (fire-once, turn expiry, or controller departure), its held link rows are
//! cleared in the same batch.

gx_alloc::install!();

use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, leave, loops, step,
};
use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_core::legal::{self, class, code};
use gx_core::marks::{link, used_rows};
use gx_prog::delayed;
use gx_prog::filter::{Atom, Filter, SUBTYPE_CELLS, Subtypes, atom, cmp};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx as OpCtx, Opcode, assemble};
use gx_prog::spell::{Cond, On, Spell, Trigger, cond, seat, tally};
use gx_state::event::emit::{
    COLLECT_NONE, NO_BODY, RESOLVE_KIND, RESOLVE_OBJ, frame_bytes, frame_set, open_mark, rollback,
    set_tail,
};
use gx_state::event::{EmitError, Event, EventKind as K, stack_word};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Filter as PartFilter, Op as PartOp, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const SOURCE_CARD: u16 = 2;
const ROUTINE_ACT: u16 = 100;
const ROUTINE_TRIG_END: u16 = 200;
const ROUTINE_TRIG_REPEAT: u16 = 201;
/// The end step's trigger that asks whether it still holds something (`cond::HOLDS`).
const ROUTINE_TRIG_HOLDS: u16 = 202;
/// `Delayed.flags` bit 4 (`gx_core::trigger::link::HELD`).
const FLAG_HELD: u8 = 16;

struct Guide {
    trig_ops: [Op; 4],
    trig_consts: [u32; 16],
}

impl Guide {
    fn new() -> Self {
        let mut trig_ops = [Op::ZERO; 4];
        assemble(
            "COUNT r0, #0\nGAIN_LIFE ctx.controller, r0\nRET",
            &mut trig_ops,
        )
        .unwrap();
        let mut f = Filter::ANY;
        f.atoms[0] = Atom {
            kind: atom::EVENT_GROUP,
            cmp: cmp::EQ,
            value: 0,
            clauses: 0,
        };
        f.atoms_n = 1;
        let mut trig_consts = [0u32; 16];
        let _ = f.encode(&mut trig_consts);
        Self {
            trig_ops,
            trig_consts,
        }
    }

    fn trigger_row(&self, routine: u16) -> Trigger<'_> {
        Trigger {
            on: On::Step(step::id::END),
            seat: seat::YOU,
            this: 0,
            filter: Filter::ANY,
            effect: Spell {
                ops: &self.trig_ops,
                consts: &self.trig_consts,
                regs: 2,
                routine,
                ..Spell::EMPTY
            },
        }
    }
}

impl Program for Guide {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            name: u32::from(card) + 1,
            ..Face::default()
        }
    }
    fn subtypes(&self, _: u16, _: u8) -> Subtypes {
        [0; SUBTYPE_CELLS]
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if routine != ROUTINE_ACT {
            return None;
        }
        let target = match i {
            0 => ROUTINE_TRIG_END,
            1 => ROUTINE_TRIG_REPEAT,
            2 => ROUTINE_TRIG_HOLDS,
            _ => return None,
        };
        Some(Part {
            layer: 0,
            op: PartOp::GrantTrigger,
            arg: u64::from(target),
            ext: 0,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: PartFilter::default(),
        })
    }
    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        matches!(routine, ROUTINE_TRIG_END..=ROUTINE_TRIG_HOLDS).then(|| self.trigger_row(routine))
    }
    fn trigger_cond(&self, routine: u16) -> Cond {
        match routine {
            ROUTINE_TRIG_HOLDS => Cond {
                kind: cond::HOLDS,
                ..Cond::NONE
            },
            _ => Cond::NONE,
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    guide: Guide,
    dec: Option<Decision>,
    next: u32,
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            guide: Guide::new(),
            dec: None,
            next: 400,
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 4] = [&[FILL; 20]; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: false }).unwrap();
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.guide, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn put(&mut self, card: u16, seat: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(z, Pos::Top);
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        o
    }

    /// Runs `asm` inside a synthetic `Resolve` frame with 1 set register `s0`
    /// seeded with `set_members`, returning the exec result.
    fn run_delay(
        &mut self,
        source: ObjRef,
        controller: u8,
        set_members: &[ObjRef],
        asm: &str,
    ) -> Result<(), ExecError> {
        let mut ops = [Op::ZERO; 16];
        let n = assemble(asm, &mut ops).unwrap();
        let slot = self.next;
        self.next += 1;
        let stack_obj = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::new(K::PushAbility, b)
                .with_seat(controller)
                .with_a(slot)
                .with_b(source.to_u32())
                .with_c(u32::from(ROUTINE_ACT));
            cx.emit_with(&ev, &[]).unwrap()
        });
        let set_len = self.g.slots.len() / 8;
        let size = FrameResolve::SIZE + set_tail::SETS + set_len;
        let tail = self.with(|cx| {
            let b = cx.batch().unwrap();
            let push = Event::new(K::FramePush, b)
                .with_a(NO_BODY)
                .with_c(frame_bytes(RESOLVE_KIND, size, 0));
            cx.emit_with(&push, &[]).unwrap();
            let top = usize::from(cx.g.control.top);
            let tail = top + FrameResolve::SIZE;
            let obj_ev = Event::new(K::FrameSet, b)
                .with_b(stack_obj.to_u32())
                .with_a(0)
                .with_c(frame_set((top + RESOLVE_OBJ) as u16, 4));
            cx.emit_with(&obj_ev, &[]).unwrap();
            let tail_hdr: u64 = 1u64 | (u64::from(COLLECT_NONE) << (8 * set_tail::COLLECT));
            let hdr_ev = Event::new(K::FrameSet, b)
                .with_b(tail_hdr as u32)
                .with_a((tail_hdr >> 32) as u32)
                .with_c(frame_set(tail as u16, 8));
            cx.emit_with(&hdr_ev, &[]).unwrap();
            let reg_base = tail + set_tail::SETS;
            for &m in set_members {
                let si = usize::from(m.slot);
                let word_at = reg_base + (si / 64) * 8;
                let cur = u64::from_le_bytes(cx.g.frames[word_at..word_at + 8].try_into().unwrap());
                let next = cur | (1u64 << (si % 64));
                let ev = Event::new(K::FrameSet, b)
                    .with_b(next as u32)
                    .with_a((next >> 32) as u32)
                    .with_c(frame_set(word_at as u16, 8));
                cx.emit_with(&ev, &[]).unwrap();
            }
            tail as u16
        });
        let routine = Routine {
            ops: &ops[..n + 1],
            consts: &[],
        };
        let mut ctx = Context::seats(controller, self.g.turn_plan.active);
        ctx.slots[OpCtx::Source as usize] = source.to_u32();
        let mut staged = [Event::ZERO; 64];
        let mut payload = [0u16; 16];
        let res = {
            let mut ex = Exec::new(
                ctx,
                Work {
                    staged: &mut staged,
                    payload: &mut payload,
                    derive: PullCx::new(&self.guide, &mut *self.x),
                },
            );
            ex.sets = Some(tail);
            ex.run::<J, (), St, StoreRng>(
                &mut *self.g,
                &mut *self.d,
                &mut (),
                &mut StoreRng,
                &routine,
                1000,
            )
            .map(|_| ())
        };
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let _ = cx.emit_with(&Event::new(K::FramePop, b), &[]);
            let _ = cx.emit_with(&Event::new(K::PopStack, b).with_a(stack_obj.to_u32()), &[]);
        });
        res
    }

    fn held_rows_of(&self, delayed_row: u16) -> Vec<ObjRef> {
        used_rows(&self.g.links_free, self.g.links.len())
            .filter_map(|i| self.g.links.get(i))
            .filter(|rec| rec.link == link::HELD && rec.value == delayed_row)
            .map(|rec| ObjRef::from_u32(rec.owner))
            .collect()
    }

    fn all_held_rows(&self) -> usize {
        used_rows(&self.g.links_free, self.g.links.len())
            .filter_map(|i| self.g.links.get(i))
            .filter(|rec| rec.link == link::HELD)
            .count()
    }

    fn used_delayed_rows(&self) -> Vec<usize> {
        used_rows(&self.g.delayed_free, self.g.delayed.len()).collect()
    }

    /// Fires a `StepBegin(END)` event for `seat` through `act`, returning
    /// every pending trigger's carried group members.
    fn fire_end_step(&mut self, seat: u8) -> Vec<Vec<ObjRef>> {
        let ev = Event::new(K::StepBegin, 0)
            .with_seat(seat)
            .with_c(u32::from(step::id::END));
        let mut pcx = PullCx::new(&self.guide, &mut *self.x);
        gx_core::act::act::<J, (), St>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut pcx,
            &[ev],
            &[],
            &[],
        )
        .unwrap();
        self.pending_groups()
    }

    /// The event group of every pending trigger, in the order of their rows.
    fn pending_groups(&self) -> Vec<Vec<ObjRef>> {
        used_rows(&self.g.pending_free, self.g.pending.len())
            .map(|i| {
                let p = self.g.pending[i];
                match stack_word::run(p.group_at) {
                    Some((first, count)) => self.g.targets[first..first + count].to_vec(),
                    None => Vec::new(),
                }
            })
            .collect()
    }

    fn find_code(&mut self, dec: &Decision, want: u32) -> Option<u16> {
        let (posing, kind) = (dec.frame, dec.kind);
        (0..dec.count).find(|&i| {
            self.with(|cx| {
                let f = cx.frame(posing).unwrap();
                legal::nth(cx, f, kind, u32::from(i)).unwrap()
            }) == want
        })
    }

    fn current(&mut self) -> Decision {
        if self.dec.is_none() {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &self.guide, &mut *self.x);
            let o =
                step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap();
            let Outcome::Decision(d) = o else {
                panic!("expected a decision");
            };
            self.dec = Some(d);
        }
        self.dec.unwrap()
    }

    fn pass(&mut self) {
        let d = self.current();
        let idx = match d.kind {
            DecisionKind::Priority => self.find_code(&d, code(class::PASS, 0)),
            DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => {
                self.find_code(&d, code(class::DONE, 0))
            }
            _ => Some(0),
        }
        .expect("a way to go on");
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.guide, &mut *self.x);
        match apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, idx)
            .unwrap()
        {
            Outcome::Decision(next) => self.dec = Some(next),
            other => panic!("expected decision, got {other:?}"),
        }
    }
}

/// CR 603.12, 608.2c: each REFLEX of one resolution takes along the live objects of the set register
/// its second operand names, as they are then. Whether there is a trigger is the guard before it.
#[test]
fn reflex_takes_its_set_along() {
    let mut w = World::new();
    let src = w.put(SOURCE_CARD, 0, zone::battlefield(4));
    let many: Vec<ObjRef> = (0..40).map(|_| w.put(FILL, 0, zone::exile(4))).collect();
    let part = delayed::PART;
    let asm = format!(
        "REFLEX #{part}, #1\nSET_OP s0, s0, #0\nREFLEX #{part}, #1\nSET_ADD s0, ctx.self, #0\n\
         REFLEX #{part}, #1\nREFLEX #{part}\nRET"
    );
    w.run_delay(src, 0, &many, &asm).unwrap();
    assert_eq!(w.pending_groups(), [many, vec![], vec![src], vec![]]);
}

#[test]
fn delay_held_writes_one_record_and_one_row_per_member() {
    let mut w = World::new();
    let src = w.put(SOURCE_CARD, 0, zone::battlefield(4));
    let c1 = w.put(FILL, 0, zone::exile(4));
    let c2 = w.put(FILL, 0, zone::exile(4));
    let c3 = w.put(FILL, 0, zone::exile(4));

    let key = delayed::held(0) | delayed::ONCE;
    let asm = format!("DELAY #0, #{}, #{key}\nRET", delayed::PROGRAM);
    w.run_delay(src, 0, &[c1, c2, c3], &asm).unwrap();

    let rows = w.used_delayed_rows();
    assert_eq!(rows.len(), 1, "one delayed record created");
    let row = rows[0];
    assert_ne!(w.g.delayed[row].flags & FLAG_HELD, 0, "HELD flag set");
    assert_eq!(w.g.delayed[row].named, 0);

    let mut held = w.held_rows_of(row as u16);
    held.sort_by_key(|o| o.to_u32());
    let mut want = vec![c1, c2, c3];
    want.sort_by_key(|o| o.to_u32());
    assert_eq!(held, want, "3 link rows keyed to the delayed record's row");
}

#[test]
fn fire_carries_only_its_own_live_members() {
    let mut w = World::new();
    let src = w.put(SOURCE_CARD, 0, zone::battlefield(4));
    let a1 = w.put(FILL, 0, zone::exile(4));
    let a2 = w.put(FILL, 0, zone::exile(4));
    let a3 = w.put(FILL, 0, zone::exile(4));
    let b1 = w.put(FILL, 0, zone::exile(4));
    let b2 = w.put(FILL, 0, zone::exile(4));
    let b3 = w.put(FILL, 0, zone::exile(4));

    let key = delayed::held(0) | delayed::ONCE;
    let asm = format!("DELAY #0, #{}, #{key}\nRET", delayed::PROGRAM);
    w.run_delay(src, 0, &[a1, a2, a3], &asm).unwrap();
    w.run_delay(src, 0, &[b1, b2, b3], &asm).unwrap();
    assert_eq!(w.used_delayed_rows().len(), 2);

    // Move `a1` out of exile to hand: new object (CR 400.7).
    w.with(|cx| {
        let b = cx.batch().unwrap();
        let mv = Event::zone_move(
            b,
            a1.to_u32(),
            pack_dest(zone::hand(0), Pos::Top),
            Cause::Effect,
        );
        cx.emit_with(&mv, &[]).unwrap();
    });

    let groups = w.fire_end_step(0);
    assert_eq!(groups.len(), 2, "both delayed records fired");
    assert_eq!(
        groups[0],
        vec![a2, a3],
        "record 0 carries only its 2 live members"
    );
    assert_eq!(
        groups[1],
        vec![b1, b2, b3],
        "record 1 carries only its 3 live members"
    );
    assert_eq!(w.all_held_rows(), 0, "fire-once cleared all held rows");
}

#[test]
fn once_fire_and_expiry_and_seat_leave_clear_held_rows() {
    // 1. Fire-once clears held rows; repeating keeps them.
    {
        let mut w = World::new();
        let src = w.put(SOURCE_CARD, 0, zone::battlefield(4));
        let c1 = w.put(FILL, 0, zone::exile(4));
        let c2 = w.put(FILL, 0, zone::exile(4));
        let key_repeat = delayed::held(0); // no ONCE
        let asm = format!("DELAY #1, #{}, #{key_repeat}\nRET", delayed::PROGRAM);
        w.run_delay(src, 0, &[c1, c2], &asm).unwrap();
        let groups = w.fire_end_step(0);
        assert_eq!(groups, vec![vec![c1, c2]]);
        assert_eq!(w.all_held_rows(), 2, "repeating record keeps its held rows");
        assert_eq!(w.used_delayed_rows().len(), 1);
    }

    // 2. Turn expiry at cleanup clears held rows (non-matching seat so it does not fire first).
    {
        let mut w = World::new();
        // Advance past mulligans into turn 1 priority.
        while w.current().kind != DecisionKind::Priority {
            w.pass();
        }
        let turn1 = w.g.turn_plan.turn_no;
        let active = w.g.turn_plan.active;
        let other = (active + 1) % 4;
        let src = w.put(SOURCE_CARD, other, zone::battlefield(4));
        let c1 = w.put(FILL, active, zone::exile(4));
        let c2 = w.put(FILL, active, zone::exile(4));
        // `other`'s `your-end` trigger expiring at end of `active`'s turn never fires,
        // and ends at `active`'s cleanup (`expire_delayed`).
        let key_turn = delayed::held(0) | delayed::THIS_TURN | delayed::ONCE;
        let asm = format!("DELAY #0, #{}, #{key_turn}\nRET", delayed::PROGRAM);
        w.run_delay(src, other, &[c1, c2], &asm).unwrap();
        assert_eq!(w.all_held_rows(), 2);
        w.dec = None;

        while w.g.turn_plan.turn_no == turn1 {
            w.pass();
        }
        assert!(
            w.used_delayed_rows().is_empty(),
            "expired record ended at cleanup"
        );
        assert_eq!(w.all_held_rows(), 0, "expiry cleared all held rows");
    }

    // 3. Seat leaving clears held rows.
    {
        let mut w = World::new();
        let src = w.put(SOURCE_CARD, 1, zone::battlefield(4));
        // Hold cards owned by seat 0 so they remain live after seat 1 leaves.
        let c1 = w.put(FILL, 0, zone::exile(4));
        let c2 = w.put(FILL, 0, zone::exile(4));
        let key = delayed::held(0) | delayed::ONCE;
        let asm = format!("DELAY #0, #{}, #{key}\nRET", delayed::PROGRAM);
        w.run_delay(src, 1, &[c1, c2], &asm).unwrap();
        assert_eq!(w.all_held_rows(), 2);

        w.with(|cx| {
            assert!(leave::leave(cx, 1 << 1).unwrap());
        });
        assert!(
            w.used_delayed_rows().is_empty(),
            "leaver's delayed record ended"
        );
        assert_eq!(w.all_held_rows(), 0, "seat leave cleared all held rows");
    }
}

/// CR 603.4, 603.7c, 400.7: a trigger that asks "if any of them is still there" is silent once none
/// is, and its record ends at the next cleanup; one that still holds a card waits for its step.
#[test]
fn a_record_that_asks_for_what_it_holds_ends_when_it_holds_nothing() {
    for left in [0usize, 1] {
        let mut w = World::new();
        while w.current().kind != DecisionKind::Priority {
            w.pass();
        }
        let turn1 = w.g.turn_plan.turn_no;
        let other = (w.g.turn_plan.active + 1) % 4;
        let src = w.put(SOURCE_CARD, other, zone::battlefield(4));
        let cards = [0, 0].map(|_| w.put(FILL, other, zone::exile(4)));
        let key = delayed::held(0) | delayed::ONCE;
        let asm = format!("DELAY #2, #{}, #{key}\nRET", delayed::PROGRAM);
        w.run_delay(src, other, &cards, &asm).unwrap();
        for c in &cards[left..] {
            w.with(|cx| {
                let b = cx.batch().unwrap();
                let to = pack_dest(zone::hand(usize::from(other)), Pos::Top);
                let mv = Event::zone_move(b, c.to_u32(), to, Cause::Effect);
                cx.emit_with(&mv, &[]).unwrap();
            });
        }
        w.dec = None;
        while w.g.turn_plan.turn_no == turn1 {
            w.pass();
        }
        assert_eq!(w.used_delayed_rows().len(), left, "{left} card left");
        let fired = w.fire_end_step(other);
        assert_eq!(fired.len(), left, "{left} card left");
        assert_eq!(w.all_held_rows(), 0);
    }
}

/// A delayed trigger is about every object of its set (CR 603.7c), past 32 too.
#[test]
fn a_held_set_past_32_is_whole() {
    let key = delayed::held(0) | delayed::ONCE;
    let asm = format!("DELAY #0, #{}, #{key}\nRET", delayed::PROGRAM);
    for n in [33usize, 100, 200] {
        let mut w = World::new();
        let src = w.put(SOURCE_CARD, 0, zone::battlefield(4));
        let members: Vec<ObjRef> = (0..n).map(|_| w.put(FILL, 0, zone::exile(4))).collect();
        w.run_delay(src, 0, &members, &asm).unwrap();
        assert_eq!(w.all_held_rows(), n);
        assert_eq!(w.fire_end_step(0), vec![members]);
        assert_eq!(w.all_held_rows(), 0);
    }
}

#[test]
fn a_wrong_held_key_is_an_operand_error() {
    let mut w = World::new();
    let src = w.put(SOURCE_CARD, 0, zone::battlefield(4));
    let c1 = w.put(FILL, 0, zone::exile(4));

    let named = delayed::held(0) | delayed::NAMED | delayed::ONCE;
    let asm = format!("DELAY #0, #{}, #{named}\nRET", delayed::PROGRAM);
    // CR 603.7c: nothing is linked for the event to be about, so no trigger is made.
    assert_eq!(w.run_delay(src, 0, &[c1], &asm).map(|_| ()), Ok(()));
    assert_eq!(w.all_held_rows(), 0);

    // Out-of-range set register (6) is also an operand error.
    let bad_reg = delayed::HELD | (6 << delayed::HELD_SHIFT) | delayed::ONCE;
    let asm_reg = format!("DELAY #0, #{}, #{bad_reg}\nRET", delayed::PROGRAM);
    assert_eq!(
        w.run_delay(src, 0, &[c1], &asm_reg),
        Err(ExecError::Operand {
            pc: 0,
            op: Opcode::Delay
        })
    );

    // PROGRAM bit combined with a filter bit it does not know is also an operand error.
    let bad_flt = delayed::PROGRAM | 16;
    let key = delayed::held(0) | delayed::ONCE;
    let asm_flt = format!("DELAY #0, #{bad_flt}, #{key}\nRET");
    assert_eq!(
        w.run_delay(src, 0, &[c1], &asm_flt),
        Err(ExecError::Operand {
            pc: 0,
            op: Opcode::Delay
        })
    );
}

#[test]
fn undo_of_the_delay_batch_removes_record_and_rows() {
    let mut w = World::new();
    let src = w.put(SOURCE_CARD, 0, zone::battlefield(4));
    let c1 = w.put(FILL, 0, zone::exile(4));
    let c2 = w.put(FILL, 0, zone::exile(4));

    let before = Box::new(*w.g);
    let mark = open_mark::<J, (), St>(&mut *w.g, &()).unwrap();

    let key = delayed::held(0) | delayed::ONCE;
    let asm = format!("DELAY #0, #{}, #{key}\nRET", delayed::PROGRAM);
    w.run_delay(src, 0, &[c1, c2], &asm).unwrap();
    assert_eq!(w.used_delayed_rows().len(), 1);
    assert_eq!(w.all_held_rows(), 2);

    rollback::<J, (), St>(&mut *w.g, &mut *w.d, &mut (), mark, &mut [], &[]).unwrap();
    assert!(*w.g == *before, "undo rollback restores store byte-equally");
}

#[test]
fn zero_members_makes_record_and_fires_empty_group() {
    let mut w = World::new();
    let src = w.put(SOURCE_CARD, 0, zone::battlefield(4));

    let key = delayed::held(0) | delayed::ONCE;
    let asm = format!("DELAY #0, #{}, #{key}\nRET", delayed::PROGRAM);
    w.run_delay(src, 0, &[], &asm).unwrap();

    assert_eq!(w.used_delayed_rows().len(), 1);
    assert_eq!(w.all_held_rows(), 0);
    let groups = w.fire_end_step(0);
    assert_eq!(groups, vec![Vec::<ObjRef>::new()], "fires with empty group");
    assert!(w.used_delayed_rows().is_empty());
}

#[test]
fn two_held_records_can_share_a_live_object() {
    let mut w = World::new();
    let src = w.put(SOURCE_CARD, 0, zone::battlefield(4));
    let shared = w.put(FILL, 0, zone::battlefield(4));

    let key = delayed::held(0) | delayed::ONCE;
    let asm = format!("DELAY #0, #{}, #{key}\nRET", delayed::PROGRAM);
    w.run_delay(src, 0, &[shared], &asm).unwrap();
    w.run_delay(src, 0, &[shared], &asm).unwrap();

    assert_eq!(w.used_delayed_rows().len(), 2);
    assert_eq!(
        w.all_held_rows(),
        2,
        "two distinct link rows for one shared live object"
    );
    let groups = w.fire_end_step(0);
    assert_eq!(groups, vec![vec![shared], vec![shared]]);
    assert_eq!(w.all_held_rows(), 0);
}

#[test]
fn held_rows_keep_loop_fingerprint_deterministic() {
    let build = || {
        let mut w = World::new();
        let src = w.put(SOURCE_CARD, 0, zone::battlefield(4));
        let c1 = w.put(FILL, 0, zone::exile(4));
        let c2 = w.put(FILL, 0, zone::exile(4));
        let key = delayed::held(0) | delayed::ONCE;
        let asm = format!("DELAY #0, #{}, #{key}\nRET", delayed::PROGRAM);
        w.run_delay(src, 0, &[c1, c2], &asm).unwrap();
        loops::fingerprint(&mut *w.g, &tally::Clamp::MASKED)
    };
    assert_eq!(
        build(),
        build(),
        "identical games with held rows hash identically"
    );
}

#[test]
fn full_link_pool_fails_by_name() {
    let mut w = World::new();
    let src = w.put(SOURCE_CARD, 0, zone::battlefield(4));
    let cap = w.g.links.len();
    // Fill every link row with live marks (distinct link ids on `src`).
    w.with(|cx| {
        let b = cx.batch().unwrap();
        for k in 0..cap {
            let ev = Event::new(K::LinkSet, b)
                .with_a(src.to_u32())
                .with_b(k as u32 | (1u32 << 16));
            cx.emit_with(&ev, &[]).unwrap();
        }
    });
    let c1 = w.put(FILL, 0, zone::exile(4));
    let key = delayed::held(0) | delayed::ONCE;
    let asm = format!("DELAY #0, #{}, #{key}\nRET", delayed::PROGRAM);
    let err = w.run_delay(src, 0, &[c1], &asm).unwrap_err();
    assert!(
        matches!(
            err,
            ExecError::Emit {
                err: EmitError::Capacity(_),
                ..
            }
        ),
        "expected capacity error on full link pool, got {err:?}"
    );
}

/// CR 609.7a, 603.7c: a token of the set that is gone and remembered for the choice of a source of damage
/// is listed behind the members as the trigger fires, and one entry after it tells the two apart. It is
/// left out where nothing remembers it, and where the pool would not keep a free run of 32 beside it.
#[test]
fn a_remembered_token_that_is_gone_is_listed_behind_the_members() {
    let key = delayed::held(0) | delayed::ONCE;
    let asm = format!("DELAY #0, #{}, #{key}\nRET", delayed::PROGRAM);
    // The members that stay, whether the one that goes is remembered, and the free entries of the pool.
    for (stay, remembered, free, listed) in [
        (0, true, 320, true),
        (1, true, 320, true),
        (1, false, 320, false),
        (1, true, 35, true),
        (1, true, 34, false),
        (0, true, 33, false),
        // With the token and the entry after it: a short list still, then a long one.
        (30, true, 320, true),
        (31, true, 320, true),
        (32, true, 320, true),
        (31, true, 32 + 33, false),
        (199, true, 320, true),
    ] {
        let mut w = World::new();
        let src = w.put(SOURCE_CARD, 0, zone::battlefield(4));
        let gone = w.put(FILL, 0, zone::battlefield(4));
        let there: Vec<ObjRef> = (0..stay).map(|_| w.put(FILL, 0, zone::exile(4))).collect();
        let mut set = there.clone();
        set.push(gone);
        w.run_delay(src, 0, &set, &asm).unwrap();
        w.with(|cx| {
            let b = cx.batch().unwrap();
            for id in [link::GONE_CARD, link::GONE_LOOKS] {
                let ev = Event::new(K::LinkSet, b)
                    .with_a(gone.to_u32())
                    .with_b(u32::from(id));
                if remembered {
                    cx.emit_with(&ev, &[]).unwrap();
                }
            }
            let end = pack_dest(zone::NONE, Pos::Top);
            cx.emit_with(&Event::zone_move(b, gone.to_u32(), end, Cause::Cease), &[])
                .unwrap();
        });
        for i in free..w.g.targets.len() {
            zone::set_bit(&mut w.g.targets_free, i, false);
        }
        let fired = w.fire_end_step(0);
        let mut want = there.clone();
        if listed {
            want.push(gone);
            want.push(ObjRef {
                slot: 0xF001,
                incarnation: u16::MAX,
            });
        }
        assert_eq!(
            fired,
            vec![want],
            "{stay} stay, remembered {remembered}, {free} free"
        );
        assert_eq!(w.all_held_rows(), 0);
    }
}

/// CR 603.7c, 608.2h: `DELAY` keeps the number in the register its key names, one below 0 as 0
/// (CR 107.1b); one the record has no room for fails by name, never cut off, and leaves no record.
#[test]
fn a_kept_number_rides_in_the_record_and_is_never_cut_off() {
    use delayed::{NUMBER, PROGRAM, number_of, with_number};
    let key = with_number(delayed::ONCE, 3);
    assert_eq!((number_of(key), number_of(key & !NUMBER)), (Some(3), None));
    assert_eq!(number_of(key | delayed::PLAYER), None, "a seat register fills the bits");
    let made = |lines: &str| {
        let mut w = World::new();
        let src = w.put(SOURCE_CARD, 0, zone::battlefield(4));
        let r = w.run_delay(src, 0, &[], &format!("{lines}\nDELAY #0, #{PROGRAM}, #{key}\nRET"));
        let kept: Vec<u16> = w
            .used_delayed_rows()
            .iter()
            .map(|&i| w.g.delayed[i].number)
            .collect();
        r.map(|_| kept).map_err(|_| w.used_delayed_rows().len())
    };
    assert_eq!(made("LOAD r3, #7"), Ok(vec![7]));
    let half = "LOAD r3, #32768";
    assert_eq!(made(&format!("{half}\nADD r3, r3, #32767")), Ok(vec![u16::MAX]));
    assert_eq!(made("LOAD r3, #0\nSUB r3, r3, #2"), Ok(vec![0]));
    assert_eq!(made(&format!("{half}\nADD r3, r3, #32768")), Err(0));
}
