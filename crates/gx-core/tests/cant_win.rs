//! A "would win the game" replacement row (qualifier `WON`, class can't)
//! drops a `GameOver` whose winner mask names a seat its affected filter
//! names, and only then (CR 104.2b, 101.2): the source's controller wins
//! past an "opponents can't win" row, a draw names no seat, and a "you
//! can't win" row drops its own controller's win alone. Every engine call
//! runs armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_core::replace::{self, Phase1, Rows, result};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;
use gx_view::repl_index::{self, ReplDef, class, filter, qual, routine};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const BANNER_OPP: u16 = 1;
const BANNER_YOU: u16 = 2;

/// "Your opponents can't win the game" (CR 101.2, 104.2b).
const CANT_WIN_OPP: [ReplDef; 1] = [ReplDef {
    kind: K::GameOver,
    zq: 0,
    qualifier: qual::WON,
    class: class::CANT,
    flags: 0,
    routine: routine::code(routine::DROP, 0),
    affected: filter::OPPONENT,
    source: filter::ANY,
}];

/// "You can't win the game" (CR 101.2, 104.2b).
const CANT_WIN_YOU: [ReplDef; 1] = [ReplDef {
    kind: K::GameOver,
    zq: 0,
    qualifier: qual::WON,
    class: class::CANT,
    flags: 0,
    routine: routine::code(routine::DROP, 0),
    affected: filter::YOU,
    source: filter::ANY,
}];

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: types::ARTIFACT,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn has_repl_defs(&self) -> bool {
        true
    }
    fn repl_defs(&self, card: u16, _: u8) -> &[ReplDef] {
        match card {
            BANNER_OPP => &CANT_WIN_OPP,
            BANNER_YOU => &CANT_WIN_YOU,
            _ => &[],
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    next_slot: u32,
}

impl World {
    fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            next_slot: 0,
        }
    }

    fn em(&mut self, ev: Event) {
        emit::<J, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("emit");
    }

    /// `card` on the battlefield under `seat`, on a new slot.
    fn create(&mut self, seat: u8, card: u16) {
        let slot = self.next_slot;
        self.next_slot += 1;
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let b = u32::from(card) | u32::from(seat) << 24;
        self.em(Event::zone_move(0, slot, to, Cause::Create).with_b(b));
    }

    /// Probes a `GameOver` whose winner mask is `winners` and runs phase 1:
    /// the phase, the rows left, and the result bits.
    fn win(&mut self, winners: u32) -> (Phase1, usize, u8) {
        let mut repl_ev = [Event::ZERO; replace::MAX_ROWS];
        let mut repl_app = [repl_index::EMPTY; replace::MAX_ROWS];
        let mut rows = Rows {
            ev: &mut repl_ev,
            applied: &mut repl_app,
            n: 0,
            result: 0,
        };
        rows.push(Event::new(K::GameOver, 0).with_b(winners))
            .expect("push");
        let mut pcx = PullCx::new(&Prog, &mut *self.x);
        let out = replace::phase1(&mut *self.g, &mut *self.d, &mut pcx, &mut rows, 0, None)
            .expect("phase1");
        (out, rows.n, rows.result)
    }
}

/// The event survives: it is the row phase 1 kept.
fn survives(n: usize, result: u8) {
    assert_eq!(n, 1, "the GameOver is kept");
    assert_eq!(result & result::SKIPPED, 0, "nothing dropped it");
}

#[test]
fn opponents_cannot_win_drops_their_win() {
    let mut w = World::new();
    w.create(0, BANNER_OPP);
    let (out, n, res) = w.win(1 << 1);
    assert_eq!(out, Phase1::Done);
    assert_eq!(n, 0, "the opponents' win is dropped");
    assert_eq!(res & result::SKIPPED, result::SKIPPED);
}

#[test]
fn opponents_cannot_win_leaves_its_controller_win() {
    let mut w = World::new();
    w.create(0, BANNER_OPP);
    let (_, n, res) = w.win(1 << 0);
    survives(n, res);
}

#[test]
fn opponents_cannot_win_leaves_a_draw() {
    let mut w = World::new();
    w.create(0, BANNER_OPP);
    let (_, n, res) = w.win(0);
    survives(n, res);
}

#[test]
fn you_cannot_win_drops_your_own_win() {
    let mut w = World::new();
    w.create(0, BANNER_YOU);
    let (_, n, res) = w.win(1 << 0);
    assert_eq!(n, 0, "the controller's win is dropped");
    assert_eq!(res & result::SKIPPED, result::SKIPPED);
}

#[test]
fn you_cannot_win_leaves_another_seats_win() {
    let mut w = World::new();
    w.create(0, BANNER_YOU);
    let (_, n, res) = w.win(1 << 1);
    survives(n, res);
}

/// A win with no permanent on the battlefield has no row to drop it.
#[test]
fn no_permanent_drops_nothing() {
    let mut w = World::new();
    let (_, n, res) = w.win(1 << 1);
    survives(n, res);
}
