//! Optional ("up to N") targets on divided and modal spells must not require
//! legal candidates or distinct candidates for the optional slots (CR 115.3,
//! 115.6, 601.2c, 601.2d, 700.2a). Invented spells only. Every engine call
//! runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, cast, step};
use gx_core::exec::zone_code;
use gx_core::legal::{arg_of, class, class_of};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const DIVIDED_CARD: u16 = 1;
const MODAL_CARD: u16 = 2;
const BEAR: u16 = 9;
const DIVIDED_ROUTINE: u16 = 7;
const MODAL_ROUTINE: u16 = 8;
const IN_PLAY: u8 = 1 << zone_code::BATTLEFIELD;
const FIRST: u32 = 300;

fn three_creatures() -> &'static [Target] {
    let t = Target::plain(IN_PLAY, CREATURE, false);
    Box::leak(Box::new([t, t, t]))
}

fn two_creatures() -> &'static [Target] {
    let t = Target::plain(IN_PLAY, CREATURE, false);
    Box::leak(Box::new([t, t]))
}

struct Book {
    ops: [Op; 4],
    n: usize,
    divided_targets: &'static [Target],
    modal_targets: &'static [Target],
}

impl Book {
    fn new() -> Self {
        let mut ops = [Op::ZERO; 4];
        let n = assemble("RET", &mut ops).unwrap() + 1;
        Self {
            ops,
            n,
            divided_targets: three_creatures(),
            modal_targets: two_creatures(),
        }
    }
    fn divided_spell(&self) -> Spell<'_> {
        // {R}: "Deal 3 damage divided as you choose among one, two, or three target creatures."
        Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 0],
            targets: self.divided_targets,
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            regs: 2,
            divide: 3,
            routine: DIVIDED_ROUTINE,
            ..Spell::EMPTY
        }
    }
    fn modal_spell(&self) -> Spell<'_> {
        // {R}: Choose one —
        //   mode 0: target creature (required)
        //   mode 1: up to one target creature (optional)
        Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 0],
            targets: self.modal_targets,
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            regs: 2,
            modes: 2,
            routine: MODAL_ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        if card == BEAR {
            Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                ..Face::default()
            }
        } else {
            Face::default()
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
            DIVIDED_CARD => Some(self.divided_spell()),
            MODAL_CARD => Some(self.modal_spell()),
            _ => None,
        }
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        match r {
            DIVIDED_ROUTINE => Some(self.divided_spell()),
            MODAL_ROUTINE => Some(self.modal_spell()),
            _ => None,
        }
    }
    fn mode_targets(&self, routine: u16) -> &[u8] {
        // mode 0 -> target 0..1; mode 1 -> target 1..2.
        if routine == MODAL_ROUTINE {
            &[0, 1, 2]
        } else {
            &[]
        }
    }
    fn up_to_targets(&self, routine: u16) -> u16 {
        match routine {
            // Target 0 required; targets 1 and 2 optional ("one, two, or three").
            DIVIDED_ROUTINE => 0b110,
            // Mode 0 target 0 required; mode 1 target 1 optional ("up to one").
            MODAL_ROUTINE => 0b10,
            _ => 0,
        }
    }
}

struct NoLog;
impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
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
    book: Book,
}

impl World {
    fn new(card: u16) -> Self {
        let deck = [card; 20];
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
        });
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env, d.tag, i)
            .unwrap()
    }
    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }
    fn add_red(&mut self, seat: u8) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let key = mana::key(0, 3, mana::GENERIC);
            let ev = Event::new(K::AddMana, b)
                .with_seat(seat)
                .with_c(mana::word(key, 1));
            cx.emit_with(&ev, &[]).unwrap();
        });
    }
    fn put_bear(&mut self, slot: u32, seat: u8) {
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::battlefield(4), Pos::Bottom);
            let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(BEAR));
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[o.slot as usize].set_controller(seat);
    }
    fn first_priority_with_red(&mut self) -> Decision {
        let mut o = self.step();
        let mut seeded = false;
        for _ in 0..400 {
            let Outcome::Decision(d) = o else {
                panic!("ended before priority: {o:?}");
            };
            if d.kind == DecisionKind::Priority {
                if seeded {
                    return d;
                }
                for s in 0..4 {
                    self.add_red(s);
                }
                seeded = true;
            }
            o = self.apply(&d, 0);
        }
        panic!("never reached priority");
    }
    fn find_cast(&mut self, d: &Decision, card: u16) -> Option<u16> {
        for i in 0..d.count {
            let c = self.code(d, i);
            if class_of(c) == class::CAST {
                let (slot, _, _) = cast::split(arg_of(c));
                if self.g.slots[slot as usize].card == card {
                    return Some(i);
                }
            }
        }
        None
    }
}

/// CR 115.3, 115.6, 601.2c, 601.2d: "one, two, or three target creatures" with
/// 3 divided damage is uncastable with 0 creatures, and castable with 1 creature.
#[test]
fn divided_one_two_or_three_targets_castable_with_one_creature() {
    let mut empty = World::new(DIVIDED_CARD);
    let d0 = empty.first_priority_with_red();
    assert!(
        empty.find_cast(&d0, DIVIDED_CARD).is_none(),
        "first target is required, so 0 creatures must stay uncastable"
    );

    let mut one = World::new(DIVIDED_CARD);
    one.put_bear(FIRST, 1);
    let d1 = one.first_priority_with_red();
    let armed = gx_alloc::check::arm();
    assert!(
        one.find_cast(&d1, DIVIDED_CARD).is_some(),
        "one creature must satisfy 'one, two, or three target creatures'"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 115.6, 601.2c, 700.2a: a modal spell whose second mode has an optional
/// ("up to one") target is castable on an empty battlefield via mode 1.
#[test]
fn modal_spell_with_up_to_target_mode_castable_on_empty_battlefield() {
    let mut w = World::new(MODAL_CARD);
    let d = w.first_priority_with_red();
    let armed = gx_alloc::check::arm();
    let cast_opt = w
        .find_cast(&d, MODAL_CARD)
        .expect("mode 1 has an optional target and must make the spell castable");
    let d_mode = match w.apply(&d, cast_opt) {
        Outcome::Decision(d) => d,
        other => panic!("expected mode choice: {other:?}"),
    };
    assert_eq!(d_mode.kind, DecisionKind::Choose);
    assert_eq!(d_mode.count, 1, "only mode 1 is feasible on an empty board");
    assert_eq!(arg_of(w.code(&d_mode, 0)), 1);
    assert_eq!(armed.disarm(), 0);
}
