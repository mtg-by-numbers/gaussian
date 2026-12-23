//! Shared harness for `target_lki_edges`: a four-seat Commander game with
//! configurable spells, kicked multi-target casts, and direct `Exec` runs.

#![allow(dead_code)]

use gx_compile::layout::types::{CREATURE, ENCHANTMENT, INSTANT};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::{Context, Exec, ExecError, Regs, Routine, Work, zone_code};
use gx_core::legal::{
    arg_of, class, class_of,
    operand::{Action, OBJECT_BASE, decode},
};
use gx_log::log::FullRing;
use gx_prog::casting::{self, Casting};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Spell, Target, Timing};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

pub type St = n4::Store;
pub type Dv = n4::Derived;

pub const SPELL_A: u16 = 1;
pub const SPELL_B: u16 = 2;
pub const BEAR: u16 = 3;
pub const ACTIVATOR: u16 = 4;

const RT_A: u16 = 11;
const RT_B: u16 = 12;
const RT_ACT: u16 = 13;

pub const ONE_OBJECT: [Target; 1] = [Target::plain(1 << zone_code::BATTLEFIELD, 0, false)];
pub const ONE_STACK: [Target; 1] = [Target::plain(1 << zone_code::STACK, 0, false)];
pub const OBJECT_AND_PLAYER: [Target; 2] = [
    Target::plain(1 << zone_code::BATTLEFIELD, 0, false),
    Target::plain(0, 0, true),
];

const DECK: [u16; 20] = [SPELL_A; 20];

pub struct Book {
    ops_a: [Op; 32],
    n_a: usize,
    targets_a: &'static [Target],
    kicker_a: bool,
    ops_b: [Op; 32],
    n_b: usize,
    targets_b: &'static [Target],
    act_ops: [Op; 8],
    n_act: usize,
}

impl Book {
    pub fn new(text_a: &str, targets_a: &'static [Target], kicker_a: bool) -> Self {
        let mut ops_a = [Op::ZERO; 32];
        let n_a = assemble(text_a, &mut ops_a).expect("spell A assembles") + 1;
        let mut ops_b = [Op::ZERO; 32];
        let n_b = assemble("RET", &mut ops_b).expect("spell B assembles") + 1;
        let mut act_ops = [Op::ZERO; 8];
        let n_act = assemble("GAIN_LIFE ctx.controller, #5\nRET", &mut act_ops)
            .expect("activator assembles")
            + 1;
        Self {
            ops_a,
            n_a,
            targets_a,
            kicker_a,
            ops_b,
            n_b,
            targets_b: &ONE_OBJECT,
            act_ops,
            n_act,
        }
    }

    pub fn with_spell_b(mut self, text_b: &str, targets_b: &'static [Target]) -> Self {
        let mut ops_b = [Op::ZERO; 32];
        let n_b = assemble(text_b, &mut ops_b).expect("spell B assembles") + 1;
        self.ops_b = ops_b;
        self.n_b = n_b;
        self.targets_b = targets_b;
        self
    }

    fn spell_a(&self) -> Spell<'_> {
        Spell {
            cost: [0; 8],
            targets: self.targets_a,
            timing: Timing::Instant,
            ops: &self.ops_a[..self.n_a],
            regs: 6,
            routine: RT_A,
            ..Spell::EMPTY
        }
    }

    fn spell_b(&self) -> Spell<'_> {
        Spell {
            cost: [0; 8],
            targets: self.targets_b,
            timing: Timing::Instant,
            ops: &self.ops_b[..self.n_b],
            regs: 6,
            routine: RT_B,
            ..Spell::EMPTY
        }
    }
}

const FREE_KICKER: [Casting; 1] = [Casting {
    flags: casting::flag::KICK,
    pips: [0; 8],
    ..Casting::NONE
}];

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            SPELL_A | SPELL_B => Face {
                types: INSTANT,
                ..Face::default()
            },
            BEAR => Face {
                types: CREATURE,
                power: 3,
                toughness: 3,
                ..Face::default()
            },
            ACTIVATOR => Face {
                types: ENCHANTMENT,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }

    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }

    fn has_casting(&self) -> bool {
        self.kicker_a
    }

    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        if card == SPELL_A && self.kicker_a {
            &FREE_KICKER
        } else {
            &[]
        }
    }

    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        match card {
            SPELL_A => Some(self.spell_a()),
            SPELL_B => Some(self.spell_b()),
            _ => None,
        }
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        match r {
            RT_A => Some(self.spell_a()),
            RT_B => Some(self.spell_b()),
            _ => None,
        }
    }

    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == ACTIVATOR && i == 0).then(|| Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                cost: [0; 8],
                timing: Timing::Instant,
                ops: &self.act_ops[..self.n_act],
                regs: 1,
                routine: RT_ACT,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }

    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == RT_ACT)
            .then(|| self.ability(ACTIVATOR, 0, 0))
            .flatten()
    }
}

#[derive(Default)]
pub struct Log {
    pub ring: FullRing,
    pub pop_counter_count: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if ev.event_kind() == Some(K::PopStack) && ev.cause == Cause::Counter as u8 {
            self.pop_counter_count += 1;
        }
        self.ring.append(ev);
    }
    fn mark(&self) -> FullMark {
        self.ring.mark()
    }
    fn check(&self, mark: FullMark) -> Result<(), FullLogError> {
        self.ring.check(mark)
    }
    fn restore(&mut self, mark: FullMark) -> Result<(), FullLogError> {
        self.ring.restore(mark)
    }
}

pub struct World {
    pub g: Box<St>,
    pub d: Box<Dv>,
    pub x: Box<Scratch>,
    pub book: Book,
    pub log: Log,
}

impl World {
    pub fn new(book: Book, life: u32) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            log: Log::default(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life,
                    format: 0,
                },
            )
            .unwrap();
        });
        w
    }

    pub fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut env,
        );
        f(&mut cx)
    }

    pub fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap()
    }

    pub fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    pub fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }

    pub fn life(&self, seat: usize) -> i32 {
        self.g.seats[seat].life
    }

    pub fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }

    pub fn stack_top(&self) -> ObjRef {
        let seg = zone::segment(
            &self.g.order,
            &self.g.zones,
            &n4::ZONE_HEADER_IDX,
            zone::stack(4),
        );
        let slot = *seg.first().expect("non-empty stack");
        ObjRef {
            slot,
            incarnation: self.g.slots[usize::from(slot)].incarnation,
        }
    }

    pub fn zone_of(&self, o: ObjRef) -> u8 {
        self.g.slots[usize::from(o.slot)].zone
    }

    pub fn put_in(&mut self, card: u16, seat: u8, zn: u8) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot as u32, pack_dest(zn, Pos::Bottom), Cause::Create)
                .with_b(u32::from(card) | (u32::from(seat) << 24));
            cx.emit_with(&ev, &[]).unwrap()
        });
        let s = &mut self.g.slots[usize::from(o.slot)];
        s.set_owner(seat);
        s.set_controller(seat);
        o
    }

    pub fn put_bf(&mut self, card: u16, seat: u8) -> ObjRef {
        self.put_in(card, seat, zone::battlefield(4))
    }

    pub fn exile_now(&mut self, o: ObjRef) {
        let owner = self.g.slots[usize::from(o.slot)].owner() as usize;
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(
                b,
                o.to_u32(),
                pack_dest(zone::exile(owner), Pos::Top),
                Cause::Effect,
            );
            cx.emit_with(&ev, &[]).unwrap()
        });
    }

    pub fn until_priority(&mut self, seat: u8) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && d.seat == seat {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("priority for seat {seat} never arrived");
    }

    pub fn pass_until_priority(&mut self, mut d: Decision, seat: u8) -> Decision {
        for _ in 0..64 {
            if d.kind == DecisionKind::Priority && d.seat == seat {
                return d;
            }
            d = decision(self.apply(&d, 0));
        }
        panic!("priority for seat {seat} never arrived");
    }

    pub fn find_cast(&mut self, d: &Decision, card_obj: ObjRef) -> u16 {
        for i in 0..d.count {
            let code = self.code(d, i);
            if class_of(code) == class::CAST
                && let Action::Cast { slot, .. } = decode(code)
                && slot == card_obj.slot
            {
                return i;
            }
        }
        panic!("no cast action for slot {}", card_obj.slot);
    }

    pub fn find_cast_any(&mut self, d: &Decision) -> u16 {
        for i in 0..d.count {
            if class_of(self.code(d, i)) == class::CAST {
                return i;
            }
        }
        panic!("no cast action");
    }

    pub fn find_activate(&mut self, d: &Decision, perm: ObjRef) -> u16 {
        for i in 0..d.count {
            let code = self.code(d, i);
            if class_of(code) == class::ACTIVATE
                && let Action::Activate { slot, .. } = decode(code)
                && slot == perm.slot
            {
                return i;
            }
        }
        panic!("no activate action for slot {}", perm.slot);
    }

    pub fn choose(&mut self, t: &Decision, want: u32) -> u16 {
        (0..t.count)
            .find(|&i| arg_of(self.code(t, i)) == want)
            .unwrap_or_else(|| panic!("no candidate {want}"))
    }

    pub fn resolve(&mut self, mut d: Decision) -> Decision {
        for _ in 0..64 {
            if d.kind == DecisionKind::Priority && self.stack_len() == 0 {
                return d;
            }
            d = decision(self.apply(&d, 0));
        }
        panic!("resolution never ended");
    }

    /// Casts kicked Spell A targeting a battlefield `BEAR` (r0) and Seat 1 (r1),
    /// then exiles the bear before resolution so `r0` is dead while `r1` stays legal.
    pub fn cast_kicked_with_exiled_bear(&mut self) -> Decision {
        let bear = self.put_bf(BEAR, 2);
        let d = self.until_priority(1);
        let cast_i = self.find_cast_any(&d);
        let d_kick = decision(self.apply(&d, cast_i));
        assert_eq!(d_kick.kind, DecisionKind::Choose);
        let t0 = decision(self.apply(&d_kick, 1));
        let i0 = self.choose(&t0, OBJECT_BASE + u32::from(bear.slot));
        let t1 = decision(self.apply(&t0, i0));
        let i1 = self.choose(&t1, 1);
        let p = decision(self.apply(&t1, i1));
        self.exile_now(bear);
        p
    }

    /// Runs a routine directly on `Exec`, returning the final `Regs` (or error).
    pub fn exec_direct(&mut self, text: &str, init: [u32; 8], dead: u8) -> Result<Regs, ExecError> {
        let mut ops = [Op::ZERO; 32];
        let n = assemble(text, &mut ops).expect("routine assembles") + 1;
        let routine = Routine {
            ops: &ops[..n],
            consts: &[],
        };
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut ex = Exec::new(Context::seats(0, 0), Work::from_env(&mut env));
        ex.regs.r = init;
        ex.regs.dead = dead;
        ex.run::<Full, dyn FullLog, St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut StoreRng,
            &routine,
            64,
        )?;
        Ok(ex.regs)
    }
}

pub fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}
