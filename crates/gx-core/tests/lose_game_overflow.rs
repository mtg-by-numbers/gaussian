//! `LOSE_GAME` whose departure overflows exec's staged rows (CR 104.3,
//! 800.4a; docs/hld/13-multiplayer.md "Split departure"; REVIEW F4). The op
//! stages `SeatLeaves`, as many own-zone cards as the staged buffer holds
//! and `TailOwed` 1, so the owed rest is read from the header's tail-owed
//! bit, never scanned for; `control::step` finishes the departure (the
//! rest of the ceases, then the other 800.4a steps) before any seat gets
//! priority, in the same `apply` that resolved the spell (#584).
//! Every run armed: zero allocations.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;

const ROUTINE: u16 = 7;
const PLAYER: [Target; 1] = [Target::plain(0, 0, true)];

/// Every card: "target player loses the game", costing nothing.
struct Book {
    ops: [Op; 4],
    n: usize,
}

impl Book {
    fn spell(&self) -> Spell<'_> {
        Spell {
            targets: &PLAYER,
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            regs: 1,
            routine: ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> {
        Some(self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.spell())
    }
}

/// Keeps every row's kind, cause and batch id.
struct Log {
    rows: Vec<(u8, u8, u16)>,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        // Reserved up front, so the armed runs never grow it.
        if self.rows.len() < self.rows.capacity() {
            self.rows.push((ev.kind, ev.cause, ev.batch));
        }
    }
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
    log: Log,
    book: Book,
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl World {
    fn new() -> Self {
        let mut ops = [Op::ZERO; 4];
        let n = assemble("LOSE_GAME r0\nRET", &mut ops).unwrap() + 1;
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log {
                rows: Vec::with_capacity(4096),
            },
            book: Book { ops, n },
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let deck = [1u16; 12];
        let decks: [&[u16]; 4] = [&deck; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let mut cx = Ctx::<Full, Log, St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        w
    }
    fn step(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        decision(
            step::<Full, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env)
                .unwrap(),
        )
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<Full, Log, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }
    /// Adds `n` more cards to seat `s`'s library.
    fn pad_library(&mut self, s: u8, n: u32, first: u32) {
        for k in 0..n {
            let to = pack_dest(zone::library(usize::from(s)), Pos::Bottom);
            let ev =
                Event::zone_move(0, first + k, to, Cause::Create).with_b(1 | u32::from(s) << 24);
            emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap();
        }
    }
    fn owned_by(&self, s: u8) -> usize {
        (0..self.g.slots.len())
            .filter(|&i| self.g.slots[i].zone != zone::NONE && self.g.slots[i].owner() == s)
            .count()
    }
}

/// CR 800.4a, 104.3: seat 0 casts "target player loses the game" at seat 2,
/// who owns 400 cards in its library, more than one staged batch holds. The
/// resolution stages the first batch; the SBA hook lands the rest before a
/// seat gets priority. Seat 2 owns nothing afterwards, it is the one that
/// left, the other three play on, and the departure took more than one
/// batch.
#[test]
fn a_lose_game_that_overflows_the_staged_rows_is_finished_by_the_sba_hook() {
    let mut w = World::new();
    w.pad_library(2, 400, 200);
    let mut d = w.step();
    // Find a priority decision for seat 0 that offers a cast.
    for _ in 0..200 {
        if d.kind == DecisionKind::Priority && d.seat == 0 && d.count > 1 {
            break;
        }
        d = decision(w.apply(&d, 0));
    }
    assert_eq!((d.kind, d.seat), (DecisionKind::Priority, 0));
    let t = decision(w.apply(&d, 1));
    assert_eq!(t.kind, DecisionKind::Choose);
    let mut d = decision(w.apply(&t, 2));
    assert!(w.owned_by(2) > 400);
    let from = w.log.rows.len();
    // Everyone passes; the spell resolves; the departure lands inside the
    // one `apply` that resolves it.
    let armed = gx_alloc::check::arm();
    for _ in 0..8 {
        let before = w.g.regions().seat_fields[4];
        let o = w.apply(&d, 0);
        d = decision(o);
        if w.g.regions().seat_fields[4] != before {
            break;
        }
    }
    assert_eq!(armed.disarm(), 0, "no allocation in the departure");
    assert_eq!(w.g.regions().seat_fields[4], 1 << 2, "seat 2 left");
    assert_eq!(
        w.owned_by(2),
        0,
        "13 Invariants: nothing a leaver owns is left"
    );
    assert_eq!(
        w.g.regions().seat_fields[7] & gx_state::event::verify::GAME_OVER,
        0,
        "three seats play on"
    );
    assert_eq!(d.kind, DecisionKind::Priority, "a seat has priority again");
    assert_ne!(d.seat, 2);
    let rows = &w.log.rows[from..];
    let leaves = rows.iter().filter(|r| r.0 == K::SeatLeaves as u8).count();
    assert_eq!(leaves, 1);
    let ceases: Vec<u16> = rows
        .iter()
        .filter(|r| r.0 == K::ZoneMove as u8 && r.1 == Cause::Cease as u8)
        .map(|r| r.2)
        .collect();
    assert!(ceases.len() > 400);
    let (first, last) = (ceases[0], *ceases.last().unwrap());
    assert!(last > first, "the departure took more than one batch");
    let _ = (d, zone::NONE);
}
