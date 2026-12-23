//! `gx-core::exec` fixes from the reviews of #219, #220 and #229: the chance
//! source and its generator, batches and shuffles, zone ops that return the
//! new object, damage only where it can be dealt and its `DamageDealt` after
//! prevention, and LOSE_GAME (docs/hld/02-ir-program-filters.md "Op
//! catalogue"; 03 "Randomness", "Event batches"; D4, D14).

gx_alloc::install!();

use gx_core::exec::{Context, Done, Exec, ExecError, Routine, Work};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::event::{Purpose, SourceFlag};
use gx_state::journal::{Full, FullLog, FullMark};
use gx_state::rng::{ChanceError, ChanceSource, Rng, Xoshiro256};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{NoProgram, PullCx};

type St = n4::Store;
type Dv = n4::Derived;

/// Counts emitted rows by kind and remembers each row's batch id.
struct Count {
    kinds: [u32; 128],
    batches: [u16; 64],
    rows: usize,
}

impl Count {
    fn new() -> Self {
        Self {
            kinds: [0; 128],
            batches: [0; 64],
            rows: 0,
        }
    }
    fn of(&self, k: K) -> u32 {
        self.kinds[k as usize]
    }
}

impl FullLog for Count {
    fn append(&mut self, ev: &Event) {
        self.kinds[(ev.kind & 0x7f) as usize] += 1;
        if self.rows < 64 {
            self.batches[self.rows] = ev.batch;
        }
        self.rows += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _mark: FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _mark: FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
}

/// A tape of queued `Chance` values and shuffle orders.
struct Queue {
    values: [u32; 8],
    order: [u16; 8],
    at: usize,
}

impl ChanceSource for Queue {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(&mut self, _purpose: Purpose, bound: u32) -> Result<u32, ChanceError> {
        let v = self.values[self.at];
        self.at += 1;
        if v < bound {
            Ok(v)
        } else {
            Err(ChanceError::BadResult { draw: 0 })
        }
    }
    fn shuffle(&mut self, order: &mut [u16]) -> Result<(), ChanceError> {
        order.copy_from_slice(&self.order[..order.len()]);
        Ok(())
    }
}

fn tape() -> Queue {
    Queue {
        values: [0; 8],
        order: [0; 8],
        at: 0,
    }
}

struct Game {
    g: Box<St>,
    d: Box<Dv>,
    /// The derive walk's `Scratch` (D2).
    x: Box<gx_state::scratch::n4::Scratch>,
    log: Count,
    next: u16,
}

impl Game {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 2;
        for s in 0..2 {
            g.seats[s].life = 20;
        }
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
            log: Count::new(),
            next: 0,
        }
    }

    /// Brings card `card` owned by `owner` into zone `to`; returns its ObjRef.
    fn card(&mut self, owner: u8, to: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(to, Pos::Bottom), Cause::Create)
            .with_b(7 | (owner as u32) << 24);
        let r = emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut Count::new(), &ev, &[]);
        r.unwrap()
    }

    fn bf(&mut self, owner: u8) -> ObjRef {
        self.card(owner, zone::battlefield(4))
    }

    fn library(&mut self, owner: u8, n: usize) {
        for _ in 0..n {
            self.card(owner, zone::library(owner as usize));
        }
    }

    /// Runs `text` with `regs` preloaded, armed: asserts zero allocations.
    fn run_with<C: ChanceSource>(
        &mut self,
        text: &str,
        regs: &[u32],
        chance: &mut C,
    ) -> Result<(Done, [u32; 8]), ExecError> {
        let mut ops = [Op::ZERO; 32];
        let n = assemble(text, &mut ops).expect("assembles");
        let routine = Routine {
            ops: &ops[..n + 1],
            consts: &[3, 40],
        };
        let mut staged = [Event::ZERO; 64];
        let mut payload = [0u16; 128];
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(
            Context::seats(0, 0),
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&NoProgram, &mut *self.x),
            },
        );
        ex.regs.r[..regs.len()].copy_from_slice(regs);
        let r = ex.run::<Full, dyn FullLog, St, C>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            chance,
            &routine,
            1000,
        );
        let out = ex.regs.r;
        assert_eq!(armed.disarm(), 0, "exec allocated");
        r.map(|d| (d, out))
    }

    fn run(&mut self, text: &str, regs: &[u32]) -> Result<(Done, [u32; 8]), ExecError> {
        self.run_with(text, regs, &mut tape())
    }

    fn zone(&self, r: ObjRef) -> u8 {
        self.g.slots[r.slot as usize].zone
    }

    fn live(&self, r: ObjRef) -> bool {
        self.g.resolve(r).is_some()
    }

    /// The object now in `r`'s slot (the card it named, after a move).
    fn now(&self, r: ObjRef) -> ObjRef {
        self.g.obj(r.slot).unwrap()
    }
}

/// A `Recording<Rng>` sees every draw. Its generator is set to
/// the store's before the draw, so the fold agrees and the recorder fills.
#[test]
fn recording_rng_records_every_draw() {
    use gx_state::rng::{Recorder, Recording};
    let mut t = Game::new();
    t.library(0, 3);
    t.g.set_rng(&Xoshiro256::from_seed(11));
    let mut words = [0u32; 32];
    let mut src = Recording {
        inner: Rng::new(Xoshiro256::from_seed(1)),
        rec: Recorder::new(&mut words),
    };
    let (_, r) = t
        .run_with(
            "FLIP r0, ctx.controller\nSHUFFLE ctx.controller\nRET",
            &[],
            &mut src,
        )
        .unwrap();
    // A chance record is 3 words; a shuffle of 3 is 2 + 3.
    assert_eq!(src.rec.words().len(), 3 + 5);
    assert_eq!(src.rec.words()[2], r[0], "the recorded coin is the result");
    assert_eq!(
        src.inner.state,
        t.g.rng().unwrap(),
        "source and store agree"
    );
}

/// After a flush the run draws from the store again, so a
/// rollback between runs of one `Exec` does not leave it a stale generator.
#[test]
fn rng_follows_the_store_across_a_rollback() {
    use gx_state::event::{open_mark, rollback};
    let mut t = Game::new();
    t.g.set_rng(&Xoshiro256::from_seed(3));
    let mut ops = [Op::ZERO; 8];
    let n = assemble("FLIP r0, ctx.controller\nRET", &mut ops).unwrap();
    let routine = Routine {
        ops: &ops[..n + 1],
        consts: &[],
    };
    let mut staged = [Event::ZERO; 8];
    let mut payload = [0u16; 8];
    let mut ex = Exec::new(
        Context::seats(0, 0),
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&NoProgram, &mut *t.x),
        },
    );
    let mut src = Rng::new(Xoshiro256::from_seed(1));
    let m = open_mark::<Full, dyn FullLog, St>(&mut t.g, &t.log).unwrap();
    ex.run::<Full, dyn FullLog, St, Rng>(&mut t.g, &mut t.d, &mut t.log, &mut src, &routine, 10)
        .unwrap();
    let first = ex.regs.r[0];
    rollback::<Full, dyn FullLog, St>(&mut t.g, &mut t.d, &mut t.log, m, &mut [], &[]).unwrap();
    ex.pc = 0;
    ex.run::<Full, dyn FullLog, St, Rng>(&mut t.g, &mut t.d, &mut t.log, &mut src, &routine, 10)
        .unwrap();
    assert_eq!(
        ex.regs.r[0], first,
        "the same draw from the restored generator"
    );
}

/// A shuffle inside an open batch would be drawn against a
/// library the batch has not changed yet; it is refused.
#[test]
fn shuffle_in_an_open_batch_needs_a_flush() {
    let mut t = Game::new();
    t.library(0, 2);
    assert_eq!(
        t.run("BATCH_OPEN\nSHUFFLE ctx.controller\nBATCH_CLOSE\nRET", &[])
            .map(|_| ()),
        Err(ExecError::NeedsFlush(1))
    );
}

/// W3-11 (CR 400.7): a zone op leaves the new object in its register;
/// CR 107.2: counting on the stale ObjRef writes 0.
#[test]
fn zone_ops_return_the_new_object_and_stale_counts_are_zero() {
    let mut t = Game::new();
    let b = t.bf(0);
    let (_, r) = t
        .run(
            "DESTROY r0\nCOUNT_COUNTERS r2, r1, #9\nRET",
            &[b.to_u32(), b.to_u32(), 7],
        )
        .unwrap();
    assert_eq!(
        r[0],
        t.now(b).to_u32(),
        "r0 names the card in the graveyard"
    );
    assert_eq!(t.zone(t.now(b)), zone::graveyard(0));
    assert_eq!(r[2], 0, "a stale ObjRef has no counters");
    let (_, r) = t.run("MOVE r0, #2, #0\nRET", &[t.now(b).to_u32()]).unwrap();
    assert_eq!(t.zone(ObjRef::from_u32(r[0])), zone::battlefield(4));
    assert!(t.live(ObjRef::from_u32(r[0])));
}

/// CR 122.5: moving counters onto the same object is nothing.
#[test]
fn move_counters_onto_itself_is_nothing() {
    let mut t = Game::new();
    let b = t.bf(0);
    let (_, r) = t
        .run(
            "ADD_COUNTERS r0, #4, #2\nMOVE_COUNTERS r0, r0, #4\nCOUNT_COUNTERS r1, r0, #4\nRET",
            &[b.to_u32()],
        )
        .unwrap();
    assert_eq!(r[1], 2);
    assert_eq!(
        (t.log.of(K::AddCounters), t.log.of(K::RemoveCounters)),
        (1, 0)
    );
}

/// CR 122.5, 702.58a: high byte of operand c caps how many counters move (0 = all).
#[test]
fn move_counters_capped() {
    let mut t = Game::new();
    let (x, y) = (t.bf(0), t.bf(0));
    // #257 = (1 << 8) | 1: move up to 1 +1/+1 counter from r0 to r1.
    let (_, r) = t
        .run(
            "ADD_COUNTERS r0, #1, #3\n\
             MOVE_COUNTERS r0, r1, #257\n\
             COUNT_COUNTERS r2, r0, #1\n\
             COUNT_COUNTERS r3, r1, #1\nRET",
            &[x.to_u32(), y.to_u32()],
        )
        .unwrap();
    assert_eq!((r[2], r[3]), (2, 1));
    assert_eq!(t.log.batches[1], t.log.batches[2]);

    // Capped above what is present moves only what is there; 0 present moves none.
    let (a, b) = (t.bf(0), t.bf(0));
    // #513 = (2 << 8) | 1: move up to 2 +1/+1 counters when only 1 is present.
    let (_, r2) = t
        .run(
            "ADD_COUNTERS r0, #1, #1\n\
             MOVE_COUNTERS r0, r1, #513\n\
             MOVE_COUNTERS r0, r1, #257\n\
             COUNT_COUNTERS r2, r0, #1\n\
             COUNT_COUNTERS r3, r1, #1\nRET",
            &[a.to_u32(), b.to_u32()],
        )
        .unwrap();
    assert_eq!((r2[2], r2[3]), (0, 1));
}

/// CR 122.5: moving counters onto an object that left the battlefield (either
/// via its stale reference after a zone change or via its live reference in a
/// non-battlefield zone) moves nothing and logs no counter events.
#[test]
fn move_counters_onto_non_battlefield_or_departed_object_is_nothing() {
    let mut t = Game::new();
    let (x, y, z) = (t.bf(0), t.bf(0), t.bf(0));
    let hand = t.card(0, zone::hand(0));
    let exile = t.card(0, zone::exile(4));
    t.run("ADD_COUNTERS r0, #1, #3\nDESTROY r1\nRET", &[x.to_u32(), y.to_u32()])
        .unwrap();
    let y_yard = t.now(y);
    assert_eq!(t.zone(y_yard), zone::graveyard(0));
    assert_eq!((t.log.of(K::AddCounters), t.log.of(K::RemoveCounters)), (1, 0));

    // Stale reference (pre-zone-change), live graveyard reference, hand, and exile.
    for dest in [y, y_yard, hand, exile] {
        let (_, r) = t
            .run(
                "MOVE_COUNTERS r0, r1, #1\nCOUNT_COUNTERS r2, r0, #1\nCOUNT_COUNTERS r3, r1, #1\nRET",
                &[x.to_u32(), dest.to_u32()],
            )
            .unwrap();
        assert_eq!(r[2], 3, "source keeps its counters for dest {dest:?}");
        assert_eq!(r[3], 0, "destination gets no counters for dest {dest:?}");
        assert_eq!(
            (t.log.of(K::AddCounters), t.log.of(K::RemoveCounters)),
            (1, 0),
            "no AddCounters/RemoveCounters events logged for dest {dest:?}"
        );
    }

    // Destination returns to the battlefield as a new object (CR 400.7): old ref still moves nothing.
    t.run("MOVE r0, #2, #0\nRET", &[y_yard.to_u32()]).unwrap();
    assert_eq!(t.zone(t.now(y)), zone::battlefield(4));
    let (_, r) = t
        .run(
            "MOVE_COUNTERS r0, r1, #1\nCOUNT_COUNTERS r2, r0, #1\nCOUNT_COUNTERS r3, r4, #1\nRET",
            &[x.to_u32(), y.to_u32(), 0, 0, t.now(y).to_u32()],
        )
        .unwrap();
    assert_eq!((r[2], r[3]), (3, 0));
    assert_eq!((t.log.of(K::AddCounters), t.log.of(K::RemoveCounters)), (1, 0));

    // Positive control: a live battlefield permanent receives all three counters.
    let (_, r) = t
        .run(
            "MOVE_COUNTERS r0, r1, #1\nCOUNT_COUNTERS r2, r0, #1\nCOUNT_COUNTERS r3, r1, #1\nRET",
            &[x.to_u32(), z.to_u32()],
        )
        .unwrap();
    assert_eq!((r[2], r[3]), (0, 3));
    assert_eq!((t.log.of(K::AddCounters), t.log.of(K::RemoveCounters)), (2, 1));
}

/// CR 701.21a: a seat sacrifices only what it controls.
#[test]
fn sacrifice_checks_the_controller() {
    let mut t = Game::new();
    let theirs = t.bf(1);
    let mine = t.bf(0);
    t.run(
        "SACRIFICE r0\nSACRIFICE r1\nRET",
        &[theirs.to_u32(), mine.to_u32()],
    )
    .unwrap();
    assert!(
        t.live(theirs),
        "ctx.controller 0 cannot sacrifice seat 1's permanent"
    );
    assert_eq!(t.zone(t.now(mine)), zone::graveyard(0));
}

/// CR 107.1a: DIV rounds down, DIV_UP up, negatives too.
#[test]
fn division_rounds_down_and_up() {
    let mut t = Game::new();
    let m7 = (-7i32) as u32;
    let (_, r) = t
        .run("DIV r2, r0, r1\nDIV_UP r3, r0, r1\nRET", &[m7, 2])
        .unwrap();
    assert_eq!((r[2] as i32, r[3] as i32), (-4, -3));
    let (_, r) = t
        .run("DIV r2, r0, r1\nDIV_UP r3, r0, r1\nRET", &[7, 2])
        .unwrap();
    assert_eq!((r[2], r[3]), (3, 4));
}

/// CR 107.1b: removing a negative amount of damage removes none.
#[test]
fn remove_negative_damage_is_nothing() {
    let mut t = Game::new();
    let b = t.bf(0);
    t.run(
        "DEAL_DAMAGE r0, r0, #3\nREMOVE_DAMAGE r0, r1\nREMOVE_DAMAGE r0, #0\nRET",
        &[b.to_u32(), u32::MAX],
    )
    .unwrap();
    assert_eq!(t.g.slots[b.slot as usize].damage, 3);
    assert_eq!(t.log.of(K::ClearDamage), 0);
}

/// A program whose every card is a land (02-signature `types` bit 8).
struct Lands;

impl gx_view::derive::Program for Lands {
    fn face(&self, _: u16, _: u8) -> gx_view::ce::part::Face {
        gx_view::ce::part::Face {
            types: 1 << 8,
            ..Default::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[gx_view::ce::part::Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<gx_view::ce::part::Part> {
        None
    }
}

/// CR 120.1a: a land is not dealt damage, so nothing is
/// marked and there is no `DamageDealt`.
#[test]
fn damage_to_a_land_is_not_dealt() {
    let mut t = Game::new();
    let land = t.bf(0);
    let mut ops = [Op::ZERO; 4];
    let n = assemble("DEAL_DAMAGE r0, r0, #3\nRET", &mut ops).unwrap();
    let routine = Routine {
        ops: &ops[..n + 1],
        consts: &[],
    };
    let mut staged = [Event::ZERO; 8];
    let mut payload = [0u16; 8];
    let armed = gx_alloc::check::arm();
    let mut ex = Exec::new(
        Context::seats(0, 0),
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&Lands, &mut *t.x),
        },
    );
    ex.regs.r[0] = land.to_u32();
    ex.run::<Full, dyn FullLog, St, Queue>(&mut t.g, &mut t.d, &mut t.log, &mut tape(), &routine, 10)
        .unwrap();
    assert_eq!(armed.disarm(), 0, "exec allocated");
    assert_eq!(t.g.slots[land.slot as usize].damage, 0);
    assert_eq!((t.log.of(K::MarkDamage), t.log.of(K::DamageDealt)), (0, 0));
}

/// LOSE_GAME (CR 104.3, 800.4a; #423): the op stages the seat's
/// `SeatLeaves` and the tail-owed bit only; the departure and, with one
/// seat left, `GameOver` (CR 104.2a) follow from `control::step` once the
/// op's batch is done (`leave_rest`), so this bare run ends with the bit
/// set and no `GameOver`. A second loss of a seat that left is nothing.
#[test]
fn lose_game_leaves_and_owes_the_departure() {
    let mut t = Game::new();
    t.run("LOSE_GAME ctx.controller\nRET", &[]).unwrap();
    assert_eq!(t.g.header.seat_fields[4], 0b01, "seat 0 has left");
    assert_eq!(
        t.g.header.seat_fields[7] & gx_state::event::verify::TAIL_OWED,
        gx_state::event::verify::TAIL_OWED,
        "the departure is owed"
    );
    let rows = (t.log.of(K::SeatLeaves), t.log.of(K::TailOwed));
    assert_eq!(
        (rows, t.log.of(K::GameOver), t.log.of(K::ZoneMove)),
        ((1, 1), 0, 0)
    );
    t.run("LOSE_GAME r0\nRET", &[0]).unwrap();
    assert_eq!((t.log.of(K::SeatLeaves), t.log.of(K::TailOwed)), (1, 1));
}

/// Four seats: one loss leaves three playing, so the game goes on (CR 800.4a).
#[test]
fn lose_game_in_a_four_seat_game_goes_on() {
    let mut t = Game::new();
    t.g.header.seat_fields[0] = 4;
    t.run("LOSE_GAME r0\nRET", &[2]).unwrap();
    assert_eq!(t.g.header.seat_fields[4], 0b0100);
    assert_eq!(
        t.g.header.seat_fields[7] & gx_state::event::verify::GAME_OVER,
        0
    );
    assert_eq!(t.log.of(K::GameOver), 0);
}
