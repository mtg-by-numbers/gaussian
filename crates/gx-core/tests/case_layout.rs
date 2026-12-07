//! Case card-frame layout (CR 720.1, 720.3a, 720.3b, 720.3c, 603.4, 400.7;
//! issue #845). Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_core::control::activate;
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, code};
use gx_prog::filter::{Clause, Filter as ProgFilter, cmp, patch, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, Cond, On, Spell, Timing, Trigger, cond};
use gx_state::event::emit::{face_change, is_solved};
use gx_state::event::{Event, EventKind as K, close_mark, emit, open_mark, rollback};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{
    Face, Filter, Op, Part, Program, Rel, Static, case_gate, layer, layout, zone_bit,
};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const BEAR: u16 = 10;
const CASE_CARD: u16 = 30;

const BATTLEFIELD: u128 = 1 << 2;

const DECK: [u16; 30] = [FILL; 30];

// Static routine ids:
//   index 0: always-on static (+1/+0 to your creatures)
//   index 1: Solved — static (+2/+2 to your creatures)
const RT_ST_BASE: u16 = 100;
const RT_ST_SOLVED: u16 = 101;

// Activated ability routine ids:
//   index 0: always-on ({0}: gain 1 life)
//   index 1: Solved — ({0}: gain 2 life)
const RT_AB_BASE: u16 = 200;
const RT_AB_SOLVED: u16 = 201;

// Trigger routine ids:
//   index 0: To solve — you control two or more creatures (end step)
//   index 1: Solved — at beginning of your upkeep, gain 3 life
const RT_TR_SOLVE: u16 = 300;
const RT_TR_SOLVED: u16 = 301;

const STATICS: [Static; 2] = [
    Static {
        routine: RT_ST_BASE,
        parts: 1,
        zones: zone_bit::BATTLEFIELD,
    },
    Static {
        routine: RT_ST_SOLVED,
        parts: 1,
        zones: zone_bit::BATTLEFIELD,
    },
];

fn your_creatures() -> ProgFilter {
    let lit = u128::from(CREATURE) << sig::TYPES | BATTLEFIELD << sig::ZONE;
    let mut f = ProgFilter::ANY;
    f.clauses[0] = Clause {
        mask: lit,
        want: lit,
        patch: patch::CTRL_EQ,
    };
    f.n = 1;
    f.with_reads()
}

struct Book {
    ret: [Instr; 2],
    gain1: [Instr; 3],
    gain2: [Instr; 3],
    gain3: [Instr; 3],
    solve_cond: Cond,
}

impl Book {
    fn new() -> Self {
        let mut ret = [Instr::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut gain1 = [Instr::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut gain1).unwrap();
        let mut gain2 = [Instr::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #2\nRET", &mut gain2).unwrap();
        let mut gain3 = [Instr::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #3\nRET", &mut gain3).unwrap();
        let solve_cond = Cond {
            kind: cond::COUNT,
            filter: your_creatures(),
            cmp: cmp::GE,
            value: 2,
        };
        Self {
            ret,
            gain1,
            gain2,
            gain3,
            solve_cond,
        }
    }

    fn ab(&self, i: u8) -> Option<Ability<'_>> {
        Some(match i {
            0 => Ability {
                any_player: false,
                cost: [0; 8],
                tap: false,
                mana: false,
                effect: Spell {
                    ops: &self.gain1,
                    regs: 1,
                    routine: RT_AB_BASE,
                    timing: Timing::Instant,
                    ..Spell::EMPTY
                },
                costs: &[],
                identity: 0,
                zone: 0,
            },
            1 => Ability {
                any_player: false,
                cost: [0; 8],
                tap: false,
                mana: false,
                effect: Spell {
                    ops: &self.gain2,
                    regs: 1,
                    routine: RT_AB_SOLVED,
                    timing: Timing::Instant,
                    ..Spell::EMPTY
                },
                costs: &[],
                identity: 0,
                zone: 0,
            },
            _ => return None,
        })
    }

    fn tr(&self, i: u8) -> Option<Trigger<'_>> {
        match i {
            0 => Some(Trigger {
                on: On::Step(id::END),
                seat: gx_prog::spell::seat::YOU,
                this: 0,
                filter: ProgFilter::ANY,
                effect: Spell {
                    ops: &self.ret,
                    regs: 1,
                    routine: RT_TR_SOLVE,
                    timing: Timing::Instant,
                    ..Spell::EMPTY
                },
            }),
            1 => Some(Trigger {
                on: On::Step(id::UPKEEP),
                seat: gx_prog::spell::seat::YOU,
                this: 0,
                filter: ProgFilter::ANY,
                effect: Spell {
                    ops: &self.gain3,
                    regs: 1,
                    routine: RT_TR_SOLVED,
                    timing: Timing::Instant,
                    ..Spell::EMPTY
                },
            }),
            _ => None,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, face: u8) -> Face {
        match (card, face) {
            (BEAR, 0) => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name: 10,
                ..Face::default()
            },
            (CASE_CARD, 0) => Face {
                types: ENCHANTMENT,
                name: 30,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn statics(&self, card: u16, face: u8) -> &[Static] {
        if card == CASE_CARD && face == 0 {
            &STATICS
        } else {
            &[]
        }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        if part != 0 {
            return None;
        }
        let your_creatures = Filter {
            self_only: false,
            types_any: CREATURE,
            ctl: Rel::You,
            other: false,
            attached: false,
        };
        let (p, t) = match routine {
            RT_ST_BASE => (1, 0),
            RT_ST_SOLVED => (2, 2),
            _ => return None,
        };
        Some(Part {
            ext: 0,
            layer: layer::L7C,
            op: Op::ModPt,
            arg: 0,
            p,
            t,
            from_regs: false,
            cda: false,
            filter: your_creatures,
        })
    }

    fn layout(&self, card: u16) -> u8 {
        if card == CASE_CARD {
            layout::CASE
        } else {
            layout::NORMAL
        }
    }

    fn features(&self) -> Features {
        Features {
            faces: true,
            triggers: true,
            ..Features::NONE
        }
    }

    fn has_cases(&self) -> bool {
        true
    }

    fn static_requires_solved(&self, card: u16, face: u8, i: u8) -> bool {
        card == CASE_CARD && face == 0 && i == 1
    }

    fn ability_requires_solved(&self, routine: u16) -> bool {
        routine == RT_AB_SOLVED
    }

    fn trigger_case_gate(&self, card: u16, face: u8, i: u8) -> u8 {
        if card == CASE_CARD && face == 0 {
            match i {
                0 => case_gate::TO_SOLVE,
                1 => case_gate::REQUIRES_SOLVED,
                _ => case_gate::NONE,
            }
        } else {
            case_gate::NONE
        }
    }

    fn trigger_solves_by_routine(&self, routine: u16) -> bool {
        routine == RT_TR_SOLVE
    }

    fn trigger_cond(&self, routine: u16) -> Cond {
        if routine == RT_TR_SOLVE {
            self.solve_cond
        } else {
            Cond::NONE
        }
    }

    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        if card == CASE_CARD && face == 0 {
            self.ab(i)
        } else {
            None
        }
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        match routine {
            RT_AB_BASE => self.ab(0),
            RT_AB_SOLVED => self.ab(1),
            _ => None,
        }
    }

    fn trigger(&self, card: u16, face: u8, i: u8) -> Option<Trigger<'_>> {
        if card == CASE_CARD && face == 0 {
            self.tr(i)
        } else {
            None
        }
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        match routine {
            RT_TR_SOLVE => self.tr(0),
            RT_TR_SOLVED => self.tr(1),
            _ => None,
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(seed: u64) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let book = Book::new();
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &book, &mut *x);
            let mut log = ();
            let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
            game::start(
                &mut cx,
                &Setup {
                    decks: &decks,
                    life: 40,
                    format: 0,
                },
            )
            .unwrap();
        }
        Self { g, d, x, book }
    }

    fn put_bf(&mut self, card: u16, owner: u8) -> ObjRef {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let slot = (0..cx.g.slots.len())
            .find(|&i| zone::bit(&cx.g.free, i))
            .expect("free slot") as u16;
        let b = cx.batch().unwrap();
        let ev = Event::zone_move(
            b,
            u32::from(slot),
            pack_dest(zone::battlefield(4), Pos::Top),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        cx.emit_with(&ev, &[]).unwrap()
    }

    fn move_obj(&mut self, obj: ObjRef, to: u8) -> ObjRef {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let b = cx.batch().unwrap();
        let ev = Event::zone_move(b, obj.to_u32(), pack_dest(to, Pos::Top), Cause::Effect);
        cx.emit_with(&ev, &[]).unwrap()
    }

    fn legal(&self, dec: &Decision) -> &[u32] {
        &self.x.legal[..usize::from(dec.count)]
    }

    fn active(&self) -> u8 {
        self.g.header.seat_fields
            [core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, active)]
    }

    fn drive_to(&mut self, mut stop: impl FnMut(&St, &Decision) -> bool) -> Decision {
        let mut o = step::<J, (), St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut Env::new(&mut StoreRng, &self.book, &mut *self.x),
        )
        .unwrap();
        for _ in 0..4000 {
            let Outcome::Decision(dec) = o else {
                panic!("expected decision, got {o:?}");
            };
            if stop(&self.g, &dec) {
                return dec;
            }
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &self.book, &mut *self.x);
            o = apply::<J, (), St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut (),
                &mut env,
                dec.tag,
                0,
            )
            .unwrap();
        }
        panic!("did not reach stop condition");
    }

    fn pass_once(&mut self, dec: Decision) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let Outcome::Decision(next) =
            apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, dec.tag, 0)
                .unwrap()
        else {
            panic!("expected decision");
        };
        next
    }

    fn pt(&mut self, slot: u16) -> (i16, i16) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        env.derive
            .pull(&*self.g, &mut *self.d, ViewId::Chars)
            .unwrap();
        let e = chars::get(&self.d.view(), usize::from(slot)).expect("chars entry");
        (e.power, e.toughness)
    }

    fn trig_abilities(&mut self, slot: u16) -> [u16; 4] {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        env.derive
            .pull(&*self.g, &mut *self.d, ViewId::TrigIndex)
            .unwrap();
        let ti = gx_view::trig_index::read(&*self.d).unwrap();
        let mut out = [0u16; 4];
        let mut n = 0;
        let mut cur = ti.by_object(usize::from(slot));
        while cur != gx_view::trig_index::NIL && n < 4 {
            out[n] = ti.entry(usize::from(cur)).ability;
            n += 1;
            cur = ti.next(usize::from(cur));
        }
        out
    }
}

#[test]
fn case_solves_at_end_step_and_unlocks_solved_abilities() {
    let mut w = World::new(0xCA5E_7200);
    let armed = gx_alloc::check::arm();
    let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
    let seat = up.seat;

    let bear1 = w.put_bf(BEAR, seat);
    let cs = w.put_bf(CASE_CARD, seat);
    let ts_before = w.g.slots[usize::from(cs.slot)].timestamp;

    let main1 = w.drive_to(|g, d| {
        d.kind == DecisionKind::Priority && d.seat == seat && g.turn_plan.cursor == id::MAIN1
    });

    // Enters unsolved (CR 720.3b, 720.3c): only base static (+1/+0), base ability,
    // and To-solve trigger are active.
    assert!(!is_solved(w.g.slots[usize::from(cs.slot)].ctl_base));
    assert_eq!(w.pt(bear1.slot), (3, 2));
    assert_eq!(w.trig_abilities(cs.slot), [RT_TR_SOLVE, 0, 0, 0]);
    let ab_base = code(class::ACTIVATE, activate::operand(cs.slot, 0));
    let ab_solved = code(class::ACTIVATE, activate::operand(cs.slot, 1));
    assert!(w.legal(&main1).contains(&ab_base));
    assert!(!w.legal(&main1).contains(&ab_solved));

    // Pass past seat's first end step with only 1 Bear (solve condition false, CR 720.3a):
    // must remain unsolved when the next turn starts.
    let _ = w.pass_once(main1);
    let next_turn = w.drive_to(|g, d| {
        let active = g.header.seat_fields
            [core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, active)];
        d.kind == DecisionKind::Priority && active != seat && g.turn_plan.cursor == id::MAIN1
    });
    assert!(
        !is_solved(w.g.slots[usize::from(cs.slot)].ctl_base),
        "Case must stay unsolved when condition is false at end step"
    );

    // Put a second Bear on the battlefield and advance around to seat's own MAIN1.
    let _bear2 = w.put_bf(BEAR, seat);
    let _ = w.pass_once(next_turn);
    let own_main = w.drive_to(|g, d| {
        let active = g.header.seat_fields
            [core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, active)];
        d.kind == DecisionKind::Priority
            && active == seat
            && d.seat == seat
            && g.turn_plan.cursor == id::MAIN1
    });
    assert!(!is_solved(w.g.slots[usize::from(cs.slot)].ctl_base));

    // Advance past seat's end step with 2 Bears: To-solve triggers and resolves!
    let _ = w.pass_once(own_main);
    let after_end = w.drive_to(|g, d| {
        let active = g.header.seat_fields
            [core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, active)];
        d.kind == DecisionKind::Priority && active != seat && g.turn_plan.cursor == id::MAIN1
    });
    assert!(
        is_solved(w.g.slots[usize::from(cs.slot)].ctl_base),
        "Case must become solved at end step when condition holds (CR 720.3a)"
    );
    assert_eq!(
        w.g.slots[usize::from(cs.slot)].timestamp,
        ts_before,
        "becoming solved preserves timestamp (CR 613.7a)"
    );
    // Base (+1/+0) + Solved (+2/+2) = 5/4!
    assert_eq!(w.pt(bear1.slot), (5, 4));
    // To-solve trigger is gone; Solved upkeep trigger is now indexed!
    assert_eq!(w.trig_abilities(cs.slot), [RT_TR_SOLVED, 0, 0, 0]);

    // On seat's next priority, Solved activated ability is available, and Solved upkeep
    // trigger fires on seat's next upkeep (+3 life).
    let life_before = w.g.seats[usize::from(seat)].life;
    let _ = w.pass_once(after_end);
    let next_own_main = w.drive_to(|g, d| {
        let active = g.header.seat_fields
            [core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, active)];
        d.kind == DecisionKind::Priority
            && active == seat
            && d.seat == seat
            && g.turn_plan.cursor == id::MAIN1
    });
    assert_eq!(
        w.g.seats[usize::from(seat)].life,
        life_before + 3,
        "Solved upkeep trigger must fire once Case is solved (CR 720.3c)"
    );
    assert!(w.legal(&next_own_main).contains(&ab_base));
    assert!(w.legal(&next_own_main).contains(&ab_solved));
    assert_eq!(w.active(), seat);
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn case_solve_rollback_is_byte_equal() {
    let mut w = World::new(0xCA5E_7201);
    let bear = w.put_bf(BEAR, 0);
    let cs = w.put_bf(CASE_CARD, 0);
    assert_eq!(w.pt(bear.slot), (3, 2));
    assert_eq!(w.trig_abilities(cs.slot), [RT_TR_SOLVE, 0, 0, 0]);

    let snap = w.g.clone();
    let armed = gx_alloc::check::arm();

    let mark = open_mark::<J, (), St>(&mut *w.g, &()).unwrap();
    let b = w.g.header.batch_next;
    let ev = Event::new(K::SetFace, b)
        .with_a(cs.to_u32())
        .with_c(1)
        .with_cause(face_change::SOLVE);
    emit::<J, (), St>(&mut *w.g, &mut *w.d, &mut (), &ev, &[]).unwrap();
    assert!(is_solved(w.g.slots[usize::from(cs.slot)].ctl_base));
    assert_eq!(w.pt(bear.slot), (5, 4));
    assert_eq!(w.trig_abilities(cs.slot), [RT_TR_SOLVED, 0, 0, 0]);

    let mut scratch_ev = [Event::ZERO; 4];
    let scratch_w = [0u16; 8];
    rollback::<J, (), St>(
        &mut *w.g,
        &mut *w.d,
        &mut (),
        mark,
        &mut scratch_ev,
        &scratch_w,
    )
    .unwrap();
    assert!(*w.g == *snap, "store must be byte-equal after rollback");
    assert!(!is_solved(w.g.slots[usize::from(cs.slot)].ctl_base));
    assert_eq!(w.pt(bear.slot), (3, 2));
    assert_eq!(w.trig_abilities(cs.slot), [RT_TR_SOLVE, 0, 0, 0]);
    let _ = close_mark::<St>(&mut *w.g, mark);
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn case_solved_resets_on_zone_change_and_is_not_copiable() {
    let mut w = World::new(0xCA5E_7202);
    let armed = gx_alloc::check::arm();
    let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
    let seat = up.seat;

    let bear = w.put_bf(BEAR, seat);
    let cs = w.put_bf(CASE_CARD, seat);

    // Solve the original Case directly via SetFace{SOLVE, 1}.
    {
        let b = w.g.header.batch_next;
        let ev = Event::new(K::SetFace, b)
            .with_a(cs.to_u32())
            .with_c(1)
            .with_cause(face_change::SOLVE);
        emit::<J, (), St>(&mut *w.g, &mut *w.d, &mut (), &ev, &[]).unwrap();
    }
    assert!(is_solved(w.g.slots[usize::from(cs.slot)].ctl_base));
    assert_eq!(w.pt(bear.slot), (5, 4));

    // A second Case entering as a copy starts unsolved (CR 720.3b).
    let copy = w.put_bf(CASE_CARD, seat);
    assert!(!is_solved(w.g.slots[usize::from(copy.slot)].ctl_base));
    // Solved original (+3/+2) + unsolved copy (+1/+0) -> 6/4.
    assert_eq!(w.pt(bear.slot), (6, 4));

    let main1 = w.drive_to(|g, d| {
        d.kind == DecisionKind::Priority && d.seat == seat && g.turn_plan.cursor == id::MAIN1
    });
    assert!(
        w.legal(&main1)
            .contains(&code(class::ACTIVATE, activate::operand(cs.slot, 1))),
        "solved original's Solved ability active"
    );
    assert!(
        !w.legal(&main1)
            .contains(&code(class::ACTIVATE, activate::operand(copy.slot, 1))),
        "unsolved copy's Solved ability gated"
    );

    // Leaving battlefield and returning resets solved designation (CR 400.7, 720.3b).
    let gy = w.move_obj(cs, zone::graveyard(usize::from(seat)));
    let back = w.move_obj(gy, zone::battlefield(4));
    assert!(!is_solved(w.g.slots[usize::from(back.slot)].ctl_base));
    // Two unsolved Cases (+1/+0 each) -> 4/2.
    assert_eq!(w.pt(bear.slot), (4, 2));
    assert_eq!(armed.disarm(), 0);
}
