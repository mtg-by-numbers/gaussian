//! `atom::EXILED_WITH` (CR 607.2a): a `COUNT` of the cards the ability's source exiled under one link.
//! Every count is armed: zero allocations.

gx_alloc::install!();

use gx_core::control::StoreRng;
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_prog::filter::{Atom, Clause, Filter, MAX_WORDS, atom, cmp, patch, sig};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx, assemble};
use gx_state::event::emit::link_tag;
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::Full;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program, zone_bit};
use gx_view::derive::PullCx;

struct Book;
impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
}

struct Game {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
}

const EXILE: u8 = zone::exile(4);
const FIELD: u8 = zone::battlefield(4);

impl Game {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 4;
        Self { g, d: Box::new(Dv::ZERO), x: Box::new(Scratch::ZERO) }
    }

    fn emit(&mut self, ev: Event) -> u32 {
        emit::<Full, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).unwrap().to_u32()
    }

    /// A new card in `slot`, in zone `to`.
    fn put(&mut self, slot: u32, to: u8) -> u32 {
        self.emit(Event::zone_move(0, slot, pack_dest(to, Pos::Bottom), Cause::Create).with_b(1))
    }

    /// The object `o` becomes in zone `to`.
    fn go(&mut self, o: u32, to: u8) -> u32 {
        self.emit(Event::zone_move(0, o, pack_dest(to, Pos::Bottom), Cause::Effect))
    }

    /// `by` exiled `card` under `link`, as `LINK` writes it.
    fn link(&mut self, card: u32, link: u32, by: u32) {
        let w = link | u32::from(link_tag(by)) << 16;
        self.emit(Event::new(K::LinkSet, 0).with_a(card).with_b(w));
    }

    /// How many cards an ability of `source` counts as exiled with it under `link` (`EQ`), or as not
    /// (`NE`).
    fn count(&mut self, source: u32, link: i16, cmp: u8) -> u32 {
        let mut f = Filter::ANY;
        let exiled = u128::from(zone_bit::EXILE) << sig::ZONE;
        (f.clauses[0], f.n) = (Clause { mask: exiled, want: exiled, patch: patch::NONE }, 1);
        (f.atoms[0], f.atoms_n) = (Atom { kind: atom::EXILED_WITH, cmp, value: link, clauses: 1 }, 1);
        let mut words = [0u32; MAX_WORDS];
        let len = f.with_reads().encode(&mut words);
        let mut ops = [Op::ZERO; 4];
        let n = assemble("COUNT r0, #0\nRET", &mut ops).unwrap() + 1;
        let routine = Routine { ops: &ops[..n], consts: &words[..len] };
        let (mut staged, mut payload) = ([Event::ZERO; 8], [0u16; 8]);
        let work = Work { staged: &mut staged, payload: &mut payload, derive: PullCx::new(&Book, &mut *self.x) };
        let mut cx = Context::seats(0, 0);
        cx.slots[Ctx::Source as usize] = source;
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(cx, work);
        ex.run::<Full, (), St, _>(&mut self.g, &mut self.d, &mut (), &mut StoreRng, &routine, 100).unwrap();
        assert_eq!(armed.disarm(), 0);
        ex.regs.r[0]
    }
}

#[test]
fn a_filter_counts_the_cards_the_source_exiled_under_its_link() {
    let mut x = Game::new();
    let [me, other] = [0, 1].map(|s| x.put(s, FIELD));
    let [mine, also, theirs, elsewhere, _free] = [2, 3, 4, 5, 6].map(|s| x.put(s, EXILE));
    x.link(mine, 0, me);
    x.link(also, 0, me);
    x.link(theirs, 0, other);
    // CR 607.2a: exiled by another ability of the same source.
    x.link(elsewhere, 1, me);
    assert_eq!([x.count(me, 0, cmp::EQ), x.count(me, 1, cmp::EQ)], [2, 1]);
    assert_eq!([x.count(other, 0, cmp::EQ), x.count(other, 1, cmp::EQ)], [1, 0]);
    assert_eq!(x.count(me, 0, cmp::NE), 3);
    // CR 406.3: face down, it is exiled with the source all the same.
    x.g.slots[(also & 0xffff) as usize].status |= status::FACE_DOWN;
    assert_eq!(x.count(me, 0, cmp::EQ), 2);
    // CR 400.7: a card that left and was exiled again is a new object.
    let away = x.go(mine, zone::graveyard(0));
    x.go(away, EXILE);
    assert_eq!(x.count(me, 0, cmp::EQ), 1);
    // CR 113.7a: an ability of a source that left still finds its cards; what came back finds none.
    let dead = x.go(me, zone::graveyard(0));
    assert_eq!(x.count(me, 0, cmp::EQ), 1);
    let back = x.go(dead, FIELD);
    assert_eq!([x.count(back, 0, cmp::EQ), x.count(me, 0, cmp::EQ)], [0, 1]);
}
