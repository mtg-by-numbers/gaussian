//! `MOVE_SET` exiling more cards from libraries than one batch holds (CR 101.4, 608.2e): a card whose
//! exile is replaced (CR 614.1a, 614.5) is asked about once, and every other card is exiled. Every run
//! armed: zero allocations.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_log::replay::{Record, verify_into};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Timing};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::{Full, FullLog, Journal, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, ZoneClass, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::{ReplDef, class, filter, flags, qual, routine};

type St = n4::Store;
type Dv = n4::Derived;
type Rec = Record<St>;

const ROUTINE: u16 = 7;
const SWEEP: u16 = 1;
/// "If this card would be exiled from anywhere, you may have it stay where it is instead."
const KEEP: u16 = 2;
const DECK: [u16; 90] = [SWEEP; 90];

const KEEP_DEF: [ReplDef; 1] = [ReplDef {
    kind: K::ZoneMove,
    zq: 1 << ZoneClass::ToExile as u16,
    qualifier: qual::ANY,
    class: class::OTHER,
    flags: flags::OPTIONAL,
    routine: routine::code(routine::DROP, 0),
    affected: filter::SELF_ANYWHERE,
    source: filter::ANY,
}];

/// Each player exiles their library; the caster gains 1 life for each
/// card exiled this way.
const EXILE_ALL: &str = "\
LOAD r0, #0
TAKE_TOP s1, r0, #99
SET_OP s0, s1, #2
ADD r0, r0, #1
LT r1, r0, #4
JUMP_IF r1, #1
MOVE_SET s0, #4101, #3
COUNT_SET r1, s0, #0
GAIN_LIFE ctx.controller, r1
RET";

struct Book {
    ops: [Op; 16],
    n: usize,
}

impl Book {
    fn new(text: &str) -> Self {
        let mut ops = [Op::ZERO; 16];
        let n = assemble(text, &mut ops).unwrap() + 1;
        Self { ops, n }
    }

    fn spell_of(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 1, 0, 0, 0, 0, 0],
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            regs: 0x28,
            routine: ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face { Face::default() }
    fn statics(&self, _: u16, _: u8) -> &[Static] { &[] }
    fn part(&self, _: u16, _: u8) -> Option<Part> { None }
    fn has_repl_defs(&self) -> bool { true }
    fn repl_defs(&self, card: u16, _: u8) -> &[ReplDef] {
        if card == KEEP { &KEEP_DEF } else { &[] }
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == SWEEP).then(|| self.spell_of())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.spell_of())
    }
}

struct World<J, L> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    log: L,
    _j: core::marker::PhantomData<J>,
}

impl<J: Journal, L: FullLog> World<J, L> {
    fn new(text: &str, log: L) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(text),
            log,
            _j: core::marker::PhantomData,
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start(cx, &Setup { decks: &decks, life: 20, format: 0 }).unwrap();
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, L, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::<J, L, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut self.log, &mut env);
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, L, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, L, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env, d.tag, i).unwrap()
    }

    fn life(&self, seat: usize) -> i32 { self.g.seats[seat].life }
    fn stack_len(&self) -> usize { self.g.zones[zone::stack(4) as usize].len as usize }

    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else { panic!("{o:?}") };
            if d.kind == DecisionKind::Priority {
                if d.count > 1 { return d; }
                for s in 0..4 {
                    self.with(|cx| {
                        let b = cx.batch().unwrap();
                        let ev = Event::new(K::AddMana, b)
                            .with_seat(s)
                            .with_c(mana::word(mana::key(0, 2, mana::GENERIC), 1));
                        cx.emit_with(&ev, &[]).unwrap();
                    });
                }
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }

    fn cast_and_resolve(&mut self, d: Decision) -> (usize, i32, u32) {
        let caster = d.seat as usize;
        let before = self.life(caster);
        let Outcome::Decision(mut cur) = self.apply(&d, 1) else { panic!("no priority") };
        let mut choices = 0u32;
        for _ in 0..64 {
            if cur.kind == DecisionKind::Choose { choices += 1; }
            let Outcome::Decision(next) = self.apply(&cur, 0) else { panic!("unexpected") };
            cur = next;
            if cur.kind == DecisionKind::Priority && self.stack_len() == 0 {
                return (caster, self.life(caster) - before, choices);
            }
        }
        panic!("the resolution never ended");
    }
}

/// CR 614.1a, 614.5: the card on top of the first library stays there. It is in the first batch, and the
/// cards that batch has no room for go without it: one question, one card left, all the others exiled.
#[test]
fn a_card_that_stays_is_not_tried_again_with_the_rest() {
    let mut w = World::<NoJournal, ()>::new(EXILE_ALL, ());
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let keep: ObjRef = w.with(|cx| {
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::library(0), Pos::Top);
        let ev = Event::zone_move(b, 600, to, Cause::Create).with_b(u32::from(KEEP));
        cx.emit_with(&ev, &[]).unwrap()
    });
    let len = |w: &World<NoJournal, ()>, z: u8| {
        w.g.slots.iter().filter(|s| s.zone == z).count()
    };
    let cards: usize = (0..4).map(|s| len(&w, zone::library(s))).sum();
    assert!(cards > w.x.staged.len(), "more than one batch holds");
    let (_, gained, choices) = w.cast_and_resolve(d);
    assert_eq!(choices, 1, "CR 614.5: asked once");
    assert_eq!(w.g.slots[keep.slot as usize].zone, zone::library(0));
    assert_eq!(len(&w, zone::exile(4)), cards - 1);
    assert_eq!(gained as usize, cards - 1, "exiled this way");
    assert_eq!(armed.disarm(), 0);
}

/// CR 101.4, 701.17a: cards of four libraries put into graveyards in more than one batch have one batch id, and
/// the log played again gives the same store.
#[test]
fn a_mill_in_batches_replays() {
    let mut base = Box::new(St::EMPTY);
    base.set_rng(&Xoshiro256::from_seed(3));
    let text = EXILE_ALL.replace("#4101, #3", "#4099, #5");
    let mut w = World::<Full, Rec>::new(&text, Rec::new(*base));
    let d = w.until_cast();
    let in_libraries = |w: &World<Full, Rec>| {
        let z = (0..4).map(zone::library);
        z.map(|z| w.g.slots.iter().filter(|s| s.zone == z).count()).sum::<usize>()
    };
    let cards = in_libraries(&w);
    assert!(cards > w.x.staged.len(), "more than one batch holds");
    let (_, gained, _) = w.cast_and_resolve(d);
    assert_eq!((gained as usize, in_libraries(&w)), (cards, 0));
    let mut moved = w.log.log.rows().map(Event::from_bytes);
    let milled = |e: &Event| {
        e.event_kind() == Some(K::ZoneMove) && (0..4).any(|s| e.c[0] == zone::graveyard(s))
    };
    let first = moved.find(milled).expect("a milled card").batch;
    let same = 1 + moved.filter(|e| milled(e) && e.batch == first).count();
    assert_eq!(same, cards, "one event");
    let mut replayed = Box::new(St::EMPTY);
    let mut rd = Box::new(Dv::ZERO);
    verify_into(&w.log, &*w.g, &mut *replayed, &mut *rd).expect("replay of a mill in batches");
}
