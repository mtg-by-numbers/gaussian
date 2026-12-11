//! `gx-core::exec`: one test per supported op, the event batches they emit,
//! `Unsupported` for the rest, and no allocation while a routine runs
//! (docs/hld/02-ir-program-filters.md "Op catalogue"; docs/hld/03-events-journal.md
//! "Event batches"; D4, D14).

gx_alloc::install!();

use gx_core::exec::{Context, Done, Exec, ExecError, Routine, SEAT_LIMIT, Work};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Opcode, assemble};
use gx_state::event::{Event, EventKind as K, emit, tally};
use gx_state::event::{Purpose, SourceFlag};
use gx_state::journal::{Full, FullLog, FullMark};
use gx_state::rng::{ChanceError, ChanceSource, Rng, Xoshiro256};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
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
        let r = emit::<Full, Count, St>(&mut self.g, &mut self.d, &mut Count::new(), &ev, &[]);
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
        let r = ex.run::<Full, Count, St, C>(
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

/// CR 119.5: a set life total is one loss, or one gain, of the difference.
#[test]
fn set_life_emits_exactly_one_loss_or_gain() {
    let mut t = Game::new();
    t.g.seats[0].life = 14;
    t.run("SET_LIFE ctx.controller, #10\nRET", &[]).unwrap();
    assert_eq!(t.g.seats[0].life, 10);
    assert_eq!((t.log.of(K::LoseLife), t.log.of(K::GainLife)), (1, 0));
    t.run("SET_LIFE ctx.controller, #15\nRET", &[]).unwrap();
    assert_eq!(t.g.seats[0].life, 15);
    assert_eq!((t.log.of(K::LoseLife), t.log.of(K::GainLife)), (1, 1));
    assert_eq!(t.g.history[0][tally::LIFE_LOST], 4);
    assert_eq!(t.g.history[0][tally::LIFE_GAINED], 5);
    t.run("SET_LIFE ctx.controller, #15\nRET", &[]).unwrap();
    assert_eq!(t.log.rows, 2, "no change, no event");
}

/// CR 119.3: gaining and losing adjust the total.
#[test]
fn gain_and_lose_life() {
    let mut t = Game::new();
    t.run(
        "GAIN_LIFE ctx.controller, #3\nLOSE_LIFE r1, #5\nRET",
        &[0, 1],
    )
    .unwrap();
    assert_eq!((t.g.seats[0].life, t.g.seats[1].life), (23, 15));
    assert_eq!(t.log.rows, 2);
    assert_ne!(t.log.batches[0], t.log.batches[1], "one batch per op");
}

/// CR 119.4, 119.4b: paying needs that much life; 0 is always payable.
#[test]
fn pay_life() {
    let mut t = Game::new();
    t.run("PAY_LIFE ctx.controller, #20\nRET", &[]).unwrap();
    assert_eq!(t.g.seats[0].life, 0);
    assert_eq!(
        t.run("PAY_LIFE ctx.controller, #1\nRET", &[]),
        Err(ExecError::CannotPay(0))
    );
    t.run("PAY_LIFE ctx.controller, #0\nRET", &[]).unwrap();
    assert_eq!(t.log.of(K::LoseLife), 1);
}

/// CR 701.12a, 119.5: exchanging totals is one gain and one loss in one batch.
#[test]
fn exchange_life() {
    let mut t = Game::new();
    t.g.seats[1].life = 7;
    t.run("EXCHANGE_LIFE r0, r1\nRET", &[0, 1]).unwrap();
    assert_eq!((t.g.seats[0].life, t.g.seats[1].life), (7, 20));
    assert_eq!((t.log.of(K::GainLife), t.log.of(K::LoseLife)), (1, 1));
    assert_eq!(t.log.batches[0], t.log.batches[1]);
}

/// CR 121.1, 121.2: draws are one at a time, each its own batch; 121.4: from
/// an empty library the seat's flag is set.
#[test]
fn draw() {
    let mut t = Game::new();
    t.library(0, 2);
    let (done, _) = t.run("DRAW ctx.controller, #3\nRET", &[]).unwrap();
    assert_eq!(done.batches, 3);
    assert_eq!(t.g.zone_slots(zone::hand(0)).len(), 2);
    assert_eq!(t.g.zone_slots(zone::library(0)).len(), 0);
    assert_eq!(t.log.of(K::Draw), 3);
    assert_eq!(t.g.seats[0].flags & zone::DREW_EMPTY, zone::DREW_EMPTY);
    assert_eq!(t.g.history[0][tally::DRAWS], 2);
}

/// CR 701.17a, b: mill the top N in one batch; a short library mills what it has.
#[test]
fn mill() {
    let mut t = Game::new();
    t.library(1, 2);
    let (done, _) = t.run("MILL r0, #3\nRET", &[1]).unwrap();
    assert_eq!(done.batches, 1);
    assert_eq!(t.log.of(K::ZoneMove), 2);
    assert_eq!(t.g.zone_slots(zone::graveyard(1)).len(), 2);
}

/// CR 701.8a, 400.7: destroy moves a permanent to its owner's graveyard as a new object.
#[test]
fn destroy() {
    let mut t = Game::new();
    let b = t.bf(1);
    t.run("DESTROY r0\nRET", &[b.to_u32()]).unwrap();
    assert_eq!(t.zone(b), zone::graveyard(1));
    assert!(!t.live(b), "the old reference is stale (CR 400.7)");
    t.run("DESTROY r0\nRET", &[b.to_u32()]).unwrap();
    assert_eq!(t.log.of(K::ZoneMove), 1, "a stale operand is skipped");
}

/// CR 701.21a: sacrifice moves a permanent to its owner's graveyard.
#[test]
fn sacrifice() {
    let mut t = Game::new();
    let b = t.bf(0);
    let h = t.card(0, zone::hand(0));
    t.run("SACRIFICE r0\nSACRIFICE r1\nRET", &[b.to_u32(), h.to_u32()])
        .unwrap();
    assert_eq!(t.zone(b), zone::graveyard(0));
    assert_eq!(t.zone(h), zone::hand(0), "only a permanent is sacrificed");
    assert_eq!(t.log.of(K::ZoneMove), 1);
}

/// CR 701.13a: exile.
#[test]
fn exile() {
    let mut t = Game::new();
    let b = t.bf(0);
    t.run("EXILE r0\nRET", &[b.to_u32()]).unwrap();
    assert_eq!(t.zone(b), zone::exile(4));
}

/// CR 701.9a: discard moves a card from its owner's hand to the graveyard.
#[test]
fn discard() {
    let mut t = Game::new();
    let h = t.card(1, zone::hand(1));
    t.run("DISCARD r0, #0, #0\nRET", &[h.to_u32()]).unwrap();
    assert_eq!(t.zone(h), zone::graveyard(1));
}

/// CR 400.3, 400.7: MOVE goes to the owner's zone; shuffled-in adds a `Shuffle`.
#[test]
fn move_to_owners_zone() {
    let mut t = Game::new();
    let b = t.bf(1);
    // zone code 0 library, position 1 bottom; cause 0 effect.
    t.run("MOVE r0, #256, #0\nRET", &[b.to_u32()]).unwrap();
    assert_eq!(t.zone(b), zone::library(1));
    t.library(1, 2);
    let c = t.now(b);
    let mut q = Queue {
        values: [0; 8],
        order: [2, 0, 1, 0, 0, 0, 0, 0],
        at: 0,
    };
    // Hand (1), then into the library shuffled (position 2).
    t.run("MOVE r0, #1, #0\nRET", &[c.to_u32()]).unwrap();
    let c = t.now(c);
    t.run_with("MOVE r0, #512, #0\nRET", &[c.to_u32()], &mut q)
        .unwrap();
    assert_eq!(t.zone(c), zone::library(1));
    assert_eq!(t.log.of(K::Shuffle), 1);
    assert_eq!(
        t.run("MOVE r0, #3, #12\nRET", &[t.now(c).to_u32()])
            .unwrap_err(),
        ExecError::Operand {
            pc: 0,
            op: Opcode::Move
        }
    );
}

/// CR 701.26a: tap an untapped permanent, untap a tapped one; else no event.
#[test]
fn tap_and_untap() {
    let mut t = Game::new();
    let b = t.bf(0);
    t.run("TAP r0\nTAP r0\nRET", &[b.to_u32()]).unwrap();
    assert_ne!(t.g.slots[b.slot as usize].status & status::TAPPED, 0);
    assert_eq!(t.log.of(K::Tap), 1);
    t.run("UNTAP r0\nUNTAP r0\nRET", &[b.to_u32()]).unwrap();
    assert_eq!(t.g.slots[b.slot as usize].status & status::TAPPED, 0);
    assert_eq!(t.log.of(K::Untap), 1);
}

/// CR 120.3a, 120.3e: damage to a player is life loss; to a creature it is marked.
#[test]
fn deal_damage_marks_or_loses() {
    let mut t = Game::new();
    let src = t.bf(0);
    let bear = t.bf(1);
    t.run(
        "DEAL_DAMAGE r0, r1, #2\nDEAL_DAMAGE r0, r2, #3\nDEAL_DAMAGE r0, r2, #0\nRET",
        &[src.to_u32(), bear.to_u32(), 1],
    )
    .unwrap();
    assert_eq!(t.g.slots[bear.slot as usize].damage, 2);
    assert_eq!(t.g.seats[1].life, 17);
    assert_eq!((t.log.of(K::MarkDamage), t.log.of(K::LoseLife)), (1, 1));
    // Each dealing is also its `DamageDealt` occurrence (CR 120.9); 0 is none (120.8).
    assert_eq!(t.log.of(K::DamageDealt), 2);
    // 07 "Damage": occurrence, result, and turn-history designations share one batch.
    assert!(t.log.of(K::Designate) == 2 && t.log.batches[..4].iter().all(|&b| b == t.log.batches[0]));
    assert!(t.log.batches[4] != t.log.batches[0] && t.log.batches[4] == t.log.batches[5]);
}

/// CR 701.69a: removing marked damage is a `ClearDamage` with its amount;
/// a partial removal leaves the rest (F18).
#[test]
fn remove_damage() {
    let mut t = Game::new();
    let bear = t.bf(1);
    t.run(
        "DEAL_DAMAGE r0, r0, #3\nREMOVE_DAMAGE r0, #1\nRET",
        &[bear.to_u32()],
    )
    .unwrap();
    assert_eq!(t.g.slots[bear.slot as usize].damage, 2);
    t.run("REMOVE_DAMAGE r0, #9\nRET", &[bear.to_u32()])
        .unwrap();
    assert_eq!(t.g.slots[bear.slot as usize].damage, 0);
    assert_eq!(t.log.of(K::ClearDamage), 2);
}

/// CR 122.1: counters on an object and on a seat; counting reads them back.
#[test]
fn add_remove_and_count_counters() {
    let mut t = Game::new();
    let b = t.bf(0);
    let text = "ADD_COUNTERS r0, #9, #3\nREMOVE_COUNTERS r0, #9, #1\nCOUNT_COUNTERS r2, r0, #9\nADD_COUNTERS r1, #1, #2\nCOUNT_COUNTERS r3, r1, #1\nRET";
    let (_, r) = t.run(text, &[b.to_u32(), 1]).unwrap();
    assert_eq!((r[2], r[3]), (2, 2));
    assert_eq!(t.g.seats[1].poison, 2);
    assert_eq!(
        (t.log.of(K::AddCounters), t.log.of(K::RemoveCounters)),
        (2, 1)
    );
}

/// CR 122.5: moving counters is a removal and an addition in one batch.
#[test]
fn move_counters() {
    let mut t = Game::new();
    let (x, y) = (t.bf(0), t.bf(0));
    let (_, r) = t.run("ADD_COUNTERS r0, #4, #2\nMOVE_COUNTERS r0, r1, #4\nCOUNT_COUNTERS r2, r1, #4\nCOUNT_COUNTERS r3, r0, #4\nRET", &[x.to_u32(), y.to_u32()]).unwrap();
    assert_eq!((r[2], r[3]), (2, 0));
    assert_eq!(t.log.batches[1], t.log.batches[2]);
}

/// CR 701.24a: a shuffle from the tape's order, and one from the store's generator.
#[test]
fn shuffle_from_tape_and_rng() {
    let mut t = Game::new();
    t.library(0, 3);
    let top = t.g.zone_slots(zone::library(0))[0];
    let card_bottom = t.g.slots[t.g.zone_slots(zone::library(0))[2] as usize].card;
    t.g.slots[t.g.zone_slots(zone::library(0))[2] as usize].card = 99;
    let mut q = Queue {
        values: [0; 8],
        order: [2, 0, 1, 0, 0, 0, 0, 0],
        at: 0,
    };
    t.run_with("SHUFFLE ctx.controller\nRET", &[], &mut q)
        .unwrap();
    assert_eq!(
        t.g.slots[top as usize].card, 99,
        "position 0 holds the old third card"
    );
    let _ = card_bottom;
    let mut live = Rng::new(Xoshiro256::from_seed(1));
    assert_eq!(
        t.run_with("SHUFFLE ctx.controller\nRET", &[], &mut live)
            .map(|_| ()),
        Err(ExecError::Unseeded(0))
    );
    t.g.set_rng(&Xoshiro256::from_seed(5));
    t.run_with(
        "SHUFFLE ctx.controller\nSHUFFLE ctx.controller\nRET",
        &[],
        &mut Rng::new(Xoshiro256::from_seed(1)),
    )
    .unwrap();
    assert_eq!(t.log.of(K::Shuffle), 3);
}

/// CR 705.1, 706.1: a coin and a die from the chance source.
#[test]
fn flip_and_roll() {
    let mut t = Game::new();
    let mut q = Queue {
        values: [1, 4, 0, 0, 0, 0, 0, 0],
        order: [0; 8],
        at: 0,
    };
    let (_, r) = t
        .run_with(
            "FLIP r0, ctx.controller\nROLL r1, #6, ctx.controller\nRET",
            &[],
            &mut q,
        )
        .unwrap();
    assert_eq!((r[0], r[1]), (1, 5));
    assert_eq!(t.log.of(K::Chance), 2);
    t.g.set_rng(&Xoshiro256::from_seed(9));
    let (_, r) = t
        .run_with(
            "ROLL r1, #20, ctx.controller\nRET",
            &[],
            &mut Rng::new(Xoshiro256::from_seed(1)),
        )
        .unwrap();
    assert!((1..=20).contains(&r[1]));
}

/// A seat's tallies read back (03 "tally ids").
#[test]
fn get_tally() {
    let mut t = Game::new();
    let (_, r) = t
        .run(
            "LOSE_LIFE ctx.controller, #4\nGET_TALLY r1, ctx.controller, #1\nRET",
            &[],
        )
        .unwrap();
    assert_eq!(r[1], 4);
}

/// CR 107.1: register arithmetic, comparisons, jumps and RETURN (02 "Evaluation model").
#[test]
fn registers_amounts_and_control() {
    let mut t = Game::new();
    let text = "LOAD r0, #7\nADD r1, r0, k0\nSUB r2, r1, #12\nMUL r3, r0, #2\nDIV r4, r0, #2\nDIV_UP r5, r0, #2\nMIN r6, r2, r0\nMAX r7, r2, r0\nRET";
    let (_, r) = t.run(text, &[]).unwrap();
    assert_eq!(r, [7, 10, (-2i32) as u32, 14, 3, 4, (-2i32) as u32, 7]);
    let text = "EQ r0, #3, k0\nNE r1, #3, k0\nLT r2, r5, #0\nLE r3, #4, #4\nJUMP_IF_NOT r3, #6\nJUMP #7\nRET\nRETURN k1";
    let (done, r) = t.run(text, &[0, 0, 0, 0, 0, (-1i32) as u32]).unwrap();
    assert_eq!((r[0], r[1], r[2], r[3]), (1, 0, 1, 1));
    assert_eq!(done.result, 40);
    assert_eq!(
        t.run("DIV r0, #1, #0\nRET", &[]),
        Err(ExecError::DivideByZero(0))
    );
    assert_eq!(t.run("JUMP #0", &[]), Err(ExecError::Budget));
}

/// 03 "Event batches", D4: ops between BATCH_OPEN and BATCH_CLOSE share one batch id.
#[test]
fn batch_open_and_close() {
    let mut t = Game::new();
    let (x, y) = (t.bf(0), t.bf(1));
    let (done, _) = t
        .run(
            "BATCH_OPEN\nDESTROY r0\nDESTROY r1\nLOSE_LIFE r2, #1\nBATCH_CLOSE\nRET",
            &[x.to_u32(), y.to_u32(), 1],
        )
        .unwrap();
    assert_eq!(done.batches, 1);
    // Two moves and a loss, then one left-the-battlefield tally row per seat
    // whose permanent left (CR 400.7), in the same batch.
    assert_eq!(t.log.rows, 5);
    assert!(t.log.batches[..5].iter().all(|&b| b == t.log.batches[0]));
    assert_eq!(
        t.run("BATCH_OPEN\nBATCH_OPEN\nRET", &[]),
        Err(ExecError::BatchNested(1))
    );
    assert_eq!(
        t.run("BATCH_CLOSE\nRET", &[]),
        Err(ExecError::BatchNotOpen(0))
    );
    assert_eq!(
        t.run("BATCH_OPEN\nRET", &[]),
        Err(ExecError::BatchOpenAtEnd)
    );
    assert_eq!(
        t.run("BATCH_OPEN\nDRAW ctx.controller, #1\nBATCH_CLOSE\nRET", &[]),
        Err(ExecError::NeedsFlush(1))
    );
}

/// CR 608.2b: an op that reads a dead register skips.
#[test]
fn dead_registers_skip() {
    let mut t = Game::new();
    let b = t.bf(0);
    let mut ops = [Op::ZERO; 4];
    let n = assemble("DESTROY r0\nRET", &mut ops).unwrap();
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
    ex.regs.r[0] = b.to_u32();
    ex.regs.dead = 1;
    let routine = Routine {
        ops: &ops[..n],
        consts: &[],
    };
    ex.run::<Full, Count, St, Queue>(&mut t.g, &mut t.d, &mut t.log, &mut tape(), &routine, 10)
        .unwrap();
    assert!(t.live(b));
}

/// CR 608.2b, 705.1, 706.1: a coin or die with a dead operand is not
/// determined: nothing is staged and the register it fills goes dead, so
/// the `LOSE_LIFE` that reads it does nothing (#1623).
#[test]
fn flip_and_roll_with_a_dead_operand_kill_the_result() {
    for text in [
        "FLIP r0, r1",
        "ROLL r0, #6, r1",
        "ROLL r0, r1, ctx.controller",
    ] {
        let mut t = Game::new();
        let text = format!("GET r1, r2, #1\n{text}\nLOSE_LIFE ctx.controller, r0\nRET");
        let before = t.g.seats[0].life;
        t.run_with(&text, &[3, 0, 1 << 30], &mut tape()).unwrap();
        assert_eq!(t.g.seats[0].life, before, "{text}: r0 stayed alive");
        assert_eq!(t.log.of(K::Chance), 0, "{text}: a chance row was staged");
    }
}

/// Ops whose events emit does not fold yet, and control ops that need
/// routines or frames, are `Unsupported` (`COUNT` and the loops read their
/// filter from the constant pool now: `real_gaps`, the scenarios).
#[test]
fn other_ops_are_unsupported() {
    let mut t = Game::new();
    let b = t.bf(0);
    assert_eq!(
        t.run("RESTART", &[b.to_u32()]),
        Err(ExecError::Unsupported(Opcode::Restart))
    );
    // CHOOSE_MAY is built (CR 608.2d): it stops the run with its choice,
    // the controller's yes or no into its register (`tests/flow.rs`).
    assert!(matches!(
        t.run("CHOOSE_MAY r0, ctx.controller", &[b.to_u32()]),
        Err(ExecError::Choose {
            pc: 1,
            reg: 0,
            min: 1,
            max: 1,
            ..
        })
    ));
    // ADD_MANA is built (CR 106.4): a word with no count adds nothing (106.5).
    assert!(t.run("ADD_MANA ctx.controller, #1", &[b.to_u32()]).is_ok());
    const { assert!(SEAT_LIMIT > 8) };
}

/// CR 701.40a, 708.2a, 708.3: `MANIFEST` puts the top card of the library
/// onto the battlefield face down in one batch, known to its controller
/// alone (708.5), and leaves it in the register; an empty library
/// manifests nothing; cloak is not built.
#[test]
fn manifest_turns_the_top_card_face_down() {
    let mut t = Game::new();
    t.library(1, 3);
    let top = t.g.zone_slots(zone::library(1))[0];
    let (_, regs) = t
        .run("MANIFEST r0, ctx.controller, #0\nRET", &[0, 1])
        .unwrap();
    // `ctx.controller` is seat 0 with an empty library: nothing happens.
    assert_eq!(regs[0], 0);
    assert_eq!(t.g.zone_slots(zone::library(1)).len(), 3);
    let (_, regs) = t.run("MANIFEST r0, r1, #0\nRET", &[0, 1]).unwrap();
    let m = ObjRef::from_u32(regs[0]);
    assert_eq!(m.slot, top, "the top card");
    assert!(t.live(m));
    let s = t.g.slots[m.slot as usize];
    assert_eq!(s.zone, zone::battlefield(4));
    assert_ne!(s.status & status::FACE_DOWN, 0);
    assert_eq!(s.known, 1 << 1, "only its controller may look (708.5)");
    assert_eq!(t.g.zone_slots(zone::library(1)).len(), 2);
    assert_eq!(t.log.of(K::TurnFaceDown), 1);
    assert_eq!(s.down, gx_view::ce::part::face_down::PLAIN);
    // Cloak (kind 1, CR 701.58a) puts the next card face down with the cloak profile.
    let next = t.g.zone_slots(zone::library(1))[0];
    let (_, regs) = t.run("MANIFEST r0, r1, #1\nRET", &[0, 1]).unwrap();
    let c = ObjRef::from_u32(regs[0]);
    assert_eq!(c.slot, next);
    let cs = t.g.slots[c.slot as usize];
    assert_ne!(cs.status & status::FACE_DOWN, 0);
    assert_eq!(cs.down, gx_view::ce::part::face_down::CLOAK);
    assert_eq!(cs.known, 1 << 1);
    // Manifest dread (kind 2, CR 701.62b) on an empty library emits Act(MANIFEST_DREAD).
    let _ = t
        .run("MANIFEST r0, ctx.controller, #2\nRET", &[0, 1])
        .unwrap();
    assert_eq!(t.log.of(K::Act), 1);
    // Unknown kind returns Unsupported.
    assert_eq!(
        t.run("MANIFEST r0, r1, #3\nRET", &[0, 1]),
        Err(ExecError::Unsupported(Opcode::Manifest))
    );
}

/// CR 701.40f: when a rule or effect prohibits the face-down object from
/// entering the battlefield, `MANIFEST` drops both the move and its paired
/// `TurnFaceDown`; the card stays in the library, face up and unmodified.
#[test]
fn manifest_stops_when_entering_is_prohibited() {
    let mut t = Game::new();
    let slot = t.next;
    t.next += 1;
    let put = Event::zone_move(
        0,
        slot as u32,
        pack_dest(zone::battlefield(4), Pos::Bottom),
        Cause::Create,
    )
    .with_b(u32::from(gx_view::repl_index::stub::CANT_ENTER));
    emit::<Full, Count, St>(&mut t.g, &mut t.d, &mut Count::new(), &put, &[]).unwrap();
    t.library(1, 2);
    let top = t.g.zone_slots(zone::library(1))[0];
    let inc = t.g.slots[top as usize].incarnation;
    let (_, regs) = t.run("MANIFEST r0, r1, #0\nRET", &[0, 1]).unwrap();
    assert_eq!(regs[0], 0, "register unchanged when move dropped");
    assert_eq!(t.g.zone_slots(zone::library(1)).len(), 2);
    let s = t.g.slots[top as usize];
    assert_eq!(s.zone, zone::library(1));
    assert_eq!(s.incarnation, inc);
    assert_eq!(s.status & status::FACE_DOWN, 0);
    assert_eq!(t.log.of(K::ZoneMove), 0);
    assert_eq!(t.log.of(K::TurnFaceDown), 0);
}

/// CR 114.1, 114.2: `CREATE_EMBLEM` puts a new object of the named face
/// into the command zone under the named seat; it is no token.
#[test]
fn create_emblem_puts_an_object_in_the_command_zone() {
    let mut t = Game::new();
    t.run("CREATE_EMBLEM #9, r1\nRET", &[0, 1]).unwrap();
    let cmd = t.g.zone_slots(zone::command(4));
    assert_eq!(cmd.len(), 1);
    let s = t.g.slots[cmd[0] as usize];
    assert_eq!((s.card, s.owner()), (9, 1));
    assert_eq!(s.status & status::TOKEN, 0, "an emblem is not a token");
    assert!(t.g.zone_slots(zone::battlefield(4)).is_empty());
}

/// W3-2, CR 107.1b: a negative amount is 0. Damage -1 changes no life, a
/// draw of -1 draws nothing, and SET_LIFE i32::MIN loses life rather than
/// wrapping to a gain. W3-7: SET_LIFE acts on its operand seat.
#[test]
fn negative_amounts_are_zero() {
    let mut t = Game::new();
    let src = t.bf(0);
    let neg = u32::MAX;
    t.run("DEAL_DAMAGE r0, r1, r2\nRET", &[src.to_u32(), 1, neg])
        .unwrap();
    assert_eq!(t.g.seats[1].life, 20);
    let hand = t.g.zone_slots(gx_state::zone::hand(1)).len();
    t.run("DRAW r0, r1\nRET", &[1, neg]).unwrap();
    assert_eq!(t.g.zone_slots(gx_state::zone::hand(1)).len(), hand);
    t.run("SET_LIFE r0, r1\nRET", &[1, 0x8000_0000]).unwrap();
    assert!(t.g.seats[1].life < 0, "life {}", t.g.seats[1].life);
    assert_eq!(t.g.seats[0].life, 20, "SET_LIFE acts on its operand seat");
    t.run("SET_LIFE r0, r1\nRET", &[0, 7]).unwrap();
    assert_eq!(t.g.seats[0].life, 7);
    assert!(
        t.g.seats[1].life < 0,
        "seat 1 untouched by a SET_LIFE on seat 0"
    );
}
