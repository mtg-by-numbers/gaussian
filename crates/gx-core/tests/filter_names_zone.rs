//! A filter that names the battlefield is asked of the permanents and not of
//! the cards elsewhere (CR 109.2, 400.1): the test of a subtype asks the program
//! once for each object it looks at, and that is counted, for the `COUNT` op of
//! a resolving routine and for a trigger's "if you control" condition (603.4).

gx_alloc::install!();

use core::cell::Cell;

use gx_compile::layout::types::CREATURE;
use gx_core::act::act;
use gx_core::control::{Env, StoreRng};
use gx_core::exec::{Context, Exec, Routine, Work as ExecWork};
use gx_prog::filter::{Atom, Clause, Filter, MAX_WORDS, SUBTYPE_CELLS, atom, cmp, patch, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Cond, On, Spell, Trigger, cond, seat, this};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::Full;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static, zone_bit};
use gx_view::derive::{PullCx, Work};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

/// The one subtype's id.
const DRUID: u16 = 1;
/// Permanents, cards in a library and cards in a graveyard, all Druids.
const BOARD: [(u16, u8); 3] = [(5, zone::battlefield(4)), (40, zone::library(1)), (3, zone::graveyard(0))];

struct Book {
    cond: Cond,
    asked: Cell<u32>,
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face { types: CREATURE, power: 1, toughness: 1, ..Face::default() }
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn subtypes(&self, _: u16, _: u8) -> [u16; SUBTYPE_CELLS] {
        self.asked.set(self.asked.get() + 1);
        [DRUID, 0, 0, 0, 0, 0]
    }
    fn features(&self) -> Features {
        Features { triggers: true, ..Features::NONE }
    }
    /// The card in slot 0: "Whenever a creature becomes tapped, if ...".
    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        (card == 1 && i == 0).then_some(TAPPED)
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        (routine == 50).then_some(TAPPED)
    }
    fn trigger_cond(&self, _: u16) -> Cond {
        self.cond
    }
}

const TAPPED: Trigger<'static> = Trigger {
    on: On::Tapped,
    seat: seat::ANY,
    this: this::ANY,
    filter: Filter::ANY,
    effect: Spell { routine: 50, ..Spell::EMPTY },
};

/// "A Druid creature", in the zone with one-hot bit `zone`, 0 for any.
fn druids(zone: u8) -> Filter {
    let mut f = Filter::ANY;
    let want = u128::from(CREATURE) << sig::TYPES | u128::from(zone) << sig::ZONE;
    (f.clauses[0], f.n) = (Clause { mask: want, want, patch: patch::NONE }, 1);
    let a = Atom { kind: atom::SUBTYPE, cmp: cmp::EQ, value: DRUID as i16, clauses: 1 };
    (f.atoms[0], f.atoms_n) = (a, 1);
    f.with_reads()
}

fn board() -> (Box<St>, Box<Dv>) {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let setup = Event::new(K::GameSetup, 1).with_c(2).with_b(20).with_seat(0);
    emit::<J, (), _>(&mut *g, &mut *d, &mut (), &setup, &[]).unwrap();
    let mut slot = 0;
    for (n, z) in BOARD {
        for _ in 0..n {
            let card = if slot == 0 { 1 } else { 2 };
            let ev = Event::zone_move(2, slot, pack_dest(z, Pos::Top), Cause::Create).with_b(card);
            emit::<J, (), _>(&mut *g, &mut *d, &mut (), &ev, &[]).unwrap();
            slot += 1;
        }
    }
    (g, d)
}

/// What `COUNT` answers for `f`, and the objects it looked at.
fn counted(f: &Filter) -> (u32, u32) {
    let (mut g, mut d) = board();
    let mut scratch = Box::new(Scratch::ZERO);
    let book = Book { cond: Cond::NONE, asked: Cell::new(0) };
    let mut ops = [Op::ZERO; 4];
    let n = assemble("COUNT r0, #0\nRET", &mut ops).unwrap() + 1;
    let mut words = [0u32; MAX_WORDS];
    let len = f.encode(&mut words);
    let routine = Routine { ops: &ops[..n], consts: &words[..len] };
    let (mut srng, mut xr) = (StoreRng, StoreRng);
    let mut got = (0, 0);
    // The first run settles the views; the second is the one counted.
    for _ in 0..2 {
        book.asked.set(0);
        let armed = gx_alloc::check::arm();
        let mut env = Env::new(&mut srng, &book, &mut *scratch);
        let mut ex = Exec::new(Context::seats(0, 0), ExecWork::from_env(&mut env));
        ex.run::<J, (), _, _>(&mut *g, &mut *d, &mut (), &mut xr, &routine, 64).unwrap();
        got = (ex.regs.r[0], book.asked.get());
        assert_eq!(armed.disarm(), 0);
    }
    got
}

/// CR 608.2b, 400.1: `COUNT` over the battlefield looks at the five permanents.
/// Over another zone, or with no zone named, it still finds every object there.
#[test]
fn a_count_over_the_battlefield_looks_at_the_permanents_only() {
    assert_eq!(counted(&druids(zone_bit::BATTLEFIELD)), (5, 5));
    assert_eq!(counted(&druids(zone_bit::GRAVEYARD)).0, 3);
    assert_eq!(counted(&druids(zone_bit::LIBRARY)).0, 40);
    assert_eq!(counted(&druids(0)).0, 48);
}

/// CR 603.4: "if there are `n` or more" holds at five permanents and not at six,
/// though 43 cards elsewhere would pass but for their zone, and asking it looks
/// at no card there.
#[test]
fn a_trigger_condition_over_the_battlefield_looks_at_the_permanents_only() {
    for (least, fires) in [(5, 1), (6, 0)] {
        let (mut g, mut d) = board();
        let mut scratch = Box::new(Scratch::ZERO);
        let cond = Cond {
            kind: cond::COUNT,
            filter: druids(zone_bit::BATTLEFIELD),
            cmp: cmp::GE,
            value: least,
        };
        let book = Book { cond, asked: Cell::new(0) };
        let a = g.regions().slots[1].incarnation;
        let who = gx_state::store::ObjRef { slot: 1, incarnation: a }.to_u32();
        let mut pcx = PullCx { prog: &book, work: Work::work(&mut *scratch) };
        let mut go = |k: K, batch: u16| {
            let ev = [Event::new(k, batch).with_a(who)];
            act::<J, (), _>(&mut *g, &mut *d, &mut (), &mut pcx, &ev, &[], &[]).unwrap();
        };
        // The untap settles the views.
        go(K::Untap, 30);
        book.asked.set(0);
        go(K::Tap, 31);
        assert_eq!(book.asked.get(), 5, "one look at each permanent");
        let r = g.regions();
        let used = r.pending_free.iter().map(|w| w.count_zeros()).sum::<u32>();
        let spare = (32 * r.pending_free.len() - r.pending.len()) as u32;
        assert!(used == fires || used == fires + spare, "{used} pending at {least}");
    }
}
