//! `gx-core::exec` `DESIGNATE obj, DESIGNATE_PAIR, partner` (CR 702.95b to 702.95d): the operation
//! asks itself what the two are as it pairs them, whatever the routine asked before.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_core::control::StoreRng;
use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_state::event::emit::link_tag;
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::Full;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};
use gx_view::chars::pairs;
use gx_view::derive::PullCx;

/// Card 1 is a creature, card 2 an artifact.
struct Book;
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let types = if c == 1 { CREATURE } else { ARTIFACT };
        Face { types, power: 2, toughness: 2, name: u32::from(c), ..Face::default() }
    }
}

struct Game { g: Box<St>, d: Box<Dv>, x: Box<Scratch>, next: u32 }

impl Game {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 4;
        Self { g, d: Box::new(Dv::ZERO), x: Box::new(Scratch::ZERO), next: 0 }
    }

    fn emit(&mut self, ev: Event) -> Option<u32> {
        emit::<Full, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).ok().map(|o| o.to_u32())
    }

    /// Card `c` of seat `owner` on the battlefield.
    fn put(&mut self, c: u32, owner: u8) -> u32 {
        let at = pack_dest(zone::battlefield(4), Pos::Bottom);
        let ev = Event::zone_move(0, self.next, at, Cause::Create).with_b(c | u32::from(owner) << 24);
        self.next += 1;
        self.emit(ev).unwrap()
    }

    /// Seat 0's ability tries to pair `a` with `b`; whether it runs, and who is `a`'s partner then.
    fn pair(&mut self, a: u32, b: u32) -> Result<u32, ExecError> {
        let mut ops = [Op::ZERO; 8];
        let n = assemble("DESIGNATE r0, #32, r1\nRET", &mut ops).expect("assembles");
        let routine = Routine { ops: &ops[..n], consts: &[] };
        let (mut staged, mut payload) = ([Event::ZERO; 8], [0u16; 8]);
        let work = Work { staged: &mut staged, payload: &mut payload, derive: PullCx::new(&Book, &mut *self.x) };
        let mut ex = Exec::new(Context::seats(0, 0), work);
        ex.regs.r[..2].copy_from_slice(&[a, b]);
        ex.run::<Full, (), St, _>(&mut self.g, &mut self.d, &mut (), &mut StoreRng, &routine, 100)?;
        let g = &self.g;
        Ok(pairs::partner((&g.slots[..], &g.links[..], &g.links_free[..], 4), a))
    }
}

#[test]
fn only_two_unpaired_creatures_of_the_controller_are_paired() {
    let mut x = Game::new();
    let [a, b, c, relic] = [1, 1, 1, 2].map(|k| x.put(k, 0));
    let theirs = x.put(1, 1);
    assert_eq!(x.pair(a, relic), Ok(0), "no creature");
    assert_eq!(x.pair(a, theirs), Ok(0), "another player's");
    assert_eq!(x.pair(theirs, a), Ok(0), "another player's");
    assert_eq!(x.pair(a, a), Ok(0), "itself");
    assert_eq!(x.pair(a, b), Ok(b));
    assert_eq!(x.pair(c, a), Ok(0), "one of a pair");
    assert_eq!(x.pair(b, c), Ok(a), "one of a pair");
    let gone = pack_dest(zone::graveyard(0), Pos::Bottom);
    x.emit(Event::zone_move(0, c, gone, Cause::Destroy));
    let d = x.put(1, 0);
    assert_eq!(x.pair(d, c), Ok(0), "gone");
}

/// The rows of other links around it, the whole table but one full, change nothing (CR 702.95b); with
/// no row left the operation fails and pairs nobody.
#[test]
fn a_pair_is_found_in_a_crowded_link_table() {
    let mut x = Game::new();
    let [a, b, c, d] = [1; 4].map(|k| x.put(k, 0));
    let room = x.g.links.len();
    for i in 0..room - 1 {
        let w = (1 + i as u32) | u32::from(link_tag(b)) << 16;
        x.emit(Event::new(K::LinkSet, 0).with_a(a).with_b(w));
    }
    assert_eq!(x.pair(a, b), Ok(b));
    let held = x.pair(c, d);
    assert!(!matches!(held, Ok(p) if p != 0), "no row was left: {held:?}");
}
