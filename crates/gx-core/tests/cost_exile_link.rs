//! A card exiled to pay for a spell is linked to the permanent the spell becomes
//! (CR 607.2q, 400.7; Part of #4910); invented cards, four seats, every call armed.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, code, operand};

use gx_prog::casting::{Casting, flag};
use gx_prog::filter::{Atom, Filter, atom, cmp};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Leg, Spell, Timing, leg};
use gx_state::event::Event;
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const ELF: u16 = 2;
const HULK: u16 = 3;
const ZERO_ATOM: Atom = Atom { kind: 0, cmp: 0, value: 0, clauses: 0 };
const CREATURE_FILTER: Filter = Filter {
    atoms: [
        Atom { kind: atom::TYPE_ANY, cmp: cmp::EQ, value: CREATURE as i16, clauses: 0 },
        ZERO_ATOM,
        ZERO_ATOM,
        ZERO_ATOM,
    ],
    atoms_n: 1,
    ..Filter::ANY
};

struct Book {
    ret: [Op; 3],
    alt: [Casting; 1],
}

impl Book {
    /// `reads`: the face has an ability that reads the cards exiled with it.
    fn new(reads: bool) -> Self {
        let mut ret = [Op::ZERO; 3];
        assemble(if reads { "LINKED_SET s0, #0; RET" } else { "RET" }, &mut ret).unwrap();
        let alt = [Casting {
            flags: flag::ALTERNATIVE,
            alt: Leg { kind: leg::MOVE_EXILE, n: 1, filter: CREATURE_FILTER },
            ..Default::default()
        }];
        Self { ret, alt }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = if card == FILL { 0 } else { CREATURE };
        Face { types, power: 1, toughness: 1, name: u32::from(card) + 1, ..Face::default() }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] { &[] }
    fn part(&self, _: u16, _: u8) -> Option<Part> { None }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == HULK).then_some(Spell {
            cost: [0, 0, 0, 0, 1, 0, 0, 4],
            timing: Timing::Sorcery,
            ops: &self.ret,
            regs: 1,
            routine: 100,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == 100).then(|| self.spell(HULK, 0).unwrap())
    }
    fn has_casting(&self) -> bool { true }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        if card == HULK { &self.alt } else { &[] }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next: u32,
}

fn decision(o: Outcome) -> Decision {
    match o { Outcome::Decision(d) => d, other => panic!("{other:?}") }
}

impl World {
    fn new(reads: bool) -> Self {
        let mut w = Self { g: Box::new(St::EMPTY), d: Box::new(Dv::ZERO), x: Box::new(Scratch::ZERO), book: Book::new(reads), next: 300 };
        w.g.set_rng(&Xoshiro256::from_seed(17));
        let deck = [FILL; 20];
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| game::start_with(cx, &Setup { decks: &decks, life: 20, format: 0 }, Options { autopay: true }).unwrap());
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        f(&mut Ctx::new(&mut *self.g, &mut *self.d, &mut log, &mut env))
    }

    fn put(&mut self, card: u16, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, pack_dest(z, Pos::Bottom), Cause::Create).with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(o.slot)].set_controller(0);
        self.g.slots[usize::from(o.slot)].status &= !zone::status::SICK;
        o
    }

    fn apply_armed(&mut self, d: &Decision, i: u16) -> Decision {
        let armed = gx_alloc::check::arm();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let out = apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap();
        assert_eq!(armed.disarm(), 0);
        decision(out)
    }

    fn index_of(&mut self, d: &Decision, want: u32) -> u16 {
        (0..d.count)
            .find(|&i| {
                self.with(|cx| {
                    let f = cx.frame(d.frame).unwrap();
                    gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
                }) == want
            })
            .unwrap_or_else(|| panic!("{want:#x} not offered, kind {:?} count {}", d.kind, d.count))
    }

    fn main1(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut d = decision(step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap());
        for _ in 0..4000 {
            if d.kind == DecisionKind::Priority && d.seat == 0 && self.g.turn_plan.active == 0 && self.g.turn_plan.cursor == gx_core::control::step::id::MAIN1 {
                return d;
            }
            d = self.apply_armed(&d, 0);
        }
        panic!("seat 0 main1 not reached");
    }

    /// Casts `spell`, paying by exiling `pick`; returns the decision after the pick.
    fn cast(&mut self, spell: ObjRef, pick: ObjRef) -> Decision {
        let mut d = self.main1();
        let i = self.index_of(&d, code(class::CAST, cast::operand(spell.slot, 0, 0)));
        d = self.apply_armed(&d, i);
        assert_eq!(d.kind, DecisionKind::Choose);
        let i = self.index_of(&d, code(class::CHOOSE, u32::from(pick.slot) + operand::OBJECT_BASE));
        self.apply_armed(&d, i)
    }

}

/// A paid exile is linked only for a reading face; taking the cast back removes the row.
#[test]
fn a_reader_is_linked_and_the_undone_cast_leaves_no_link() {
    for reads in [false, true] {
        let mut w = World::new(reads);
        let (elf, hulk) = (w.put(ELF, zone::battlefield(4)), w.put(HULK, zone::hand(0)));
        let _ = w.main1();
        let before = w.g.links;
        let mut log = ();
        let h = gx_state::event::emit::open_mark_logged::<J, (), St>(&mut *w.g, &mut log).unwrap();
        w.cast(hulk, elf);
        assert_eq!(w.g.slots[usize::from(elf.slot)].zone, zone::exile(4));
        assert_eq!(w.g.links != before, reads);
        let mut keeps = [Event::ZERO; 16];
        gx_state::event::emit::rollback::<J, (), St>(&mut *w.g, &mut *w.d, &mut log, h, &mut keeps, &[]).unwrap();
        assert_eq!(w.g.links, before);
        assert_eq!(w.g.slots[usize::from(elf.slot)].zone, zone::battlefield(4));
    }
}
