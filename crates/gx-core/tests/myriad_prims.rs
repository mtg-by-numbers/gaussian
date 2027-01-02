//! `CREATE_TOKEN_COPY_TAPPED` (0x5A): a token copy entering tapped without a
//! `Tap` event (CR 111.1, 111.12, 608.2b, 608.2h, 614.1d, 707.2, 707.2b, 400.7).
//! Every engine call runs with the allocation guard armed.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, INSTANT};
use gx_core::exec::{Context, Exec, ExecError, Regs, Routine, Work};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_state::event::{Event, EventKind as K, Purpose, SourceFlag, emit, stack_word};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static, copy_val};
use gx_view::derive::{Buffer, PullCx};
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;

/// Stand-in card ids (invented, no card text):
/// 7 = 1/1 creature with 3/3 back face; 8 = 4/5 creature; 11 = instant.
const DFC: u16 = 7;
const BEAST: u16 = 8;
const SPELL: u16 = 11;

struct Book;

impl Program for Book {
    fn face(&self, card: u16, face: u8) -> Face {
        let mk = |p: i16, t: i16, types: u16| Face {
            types,
            power: p,
            toughness: t,
            name: u32::from(card) * 16 + u32::from(face) + 1,
            ..Face::default()
        };
        match (card, face) {
            (DFC, 0) => mk(1, 1, CREATURE),
            (DFC, 1) => mk(3, 3, CREATURE),
            (BEAST, 0) => mk(4, 5, CREATURE),
            (SPELL, 0) => mk(0, 0, INSTANT),
            _ => Face::default(),
        }
    }
    fn layout(&self, card: u16) -> u8 {
        use gx_view::ce::part::layout;
        if card == DFC {
            layout::TRANSFORMING
        } else {
            layout::NORMAL
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
}

struct CountLog {
    kinds: [u32; 128],
}

impl CountLog {
    fn new() -> Self {
        Self { kinds: [0; 128] }
    }
    fn of(&self, k: K) -> u32 {
        self.kinds[k as usize]
    }
}

impl FullLog for CountLog {
    fn append(&mut self, ev: &Event) {
        self.kinds[(ev.kind & 0x7f) as usize] += 1;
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

struct NoChance;

impl ChanceSource for NoChance {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(&mut self, _: Purpose, _: u32) -> Result<u32, ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
    fn shuffle(&mut self, _: &mut [u16]) -> Result<(), ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: CountLog,
    group: Option<u16>,
}

impl World {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 4;
        for s in 0..4 {
            g.seats[s].life = 40;
        }
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: CountLog::new(),
            group: None,
        }
    }

    fn put_in(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap() as u16;
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(to, Pos::Top), Cause::Create)
            .with_b(u32::from(card) | (u32::from(owner) << 24));
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut CountLog::new(), &ev, &[])
            .unwrap()
    }

    fn put_bf(&mut self, card: u16, owner: u8) -> ObjRef {
        self.put_in(card, owner, zone::battlefield(4))
    }

    /// Departs `obj` to its owner's graveyard and records its `chars` entry in
    /// held LKI row `row` (CR 608.2h).
    fn depart_with_lki(&mut self, obj: ObjRef, row: usize) {
        gx_view::chars::pull(&*self.g, &mut *self.d, &Book, &mut *self.x).expect("chars");
        let si = usize::from(obj.slot);
        let at = ChEntry::SIZE * si;
        let mut copy = [0u8; ChEntry::SIZE];
        copy.copy_from_slice(&self.d.view().chars[at..at + ChEntry::SIZE]);
        let gy = zone::graveyard(usize::from(self.g.slots[si].owner()));
        let mv = Event::zone_move(0, obj.to_u32(), pack_dest(gy, Pos::Top), Cause::Destroy);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut CountLog::new(), &mv, &[])
            .unwrap();
        self.g.lki[row] = Lki {
            old: obj.to_u32(),
            chars_copy: copy,
            refs: 1,
            ..Lki::ZERO
        };
        if let Some(w) = self.g.lki_free.get_mut(row / 32) {
            *w &= !(1 << (row % 32));
        }
        self.g.targets[0] = ObjRef {
            slot: row as u16,
            incarnation: 0,
        };
        self.group = Some(stack_word::at(0, 1));
    }

    fn run(&mut self, controller: u8, text: &str, regs: &[u32]) -> Result<Regs, ExecError> {
        let mut ops = [Op::ZERO; 32];
        let n = assemble(text, &mut ops).expect("assembles");
        let routine = Routine {
            ops: &ops[..n + 1],
            consts: &[],
        };
        let mut staged = [Event::ZERO; 64];
        let mut payload = [0u16; 128];
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(
            Context::seats(controller, controller),
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&Book, &mut *self.x),
            },
        );
        ex.group = self.group;
        ex.regs.r[..regs.len()].copy_from_slice(regs);
        let res = ex.run::<Full, dyn FullLog, St, NoChance>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut NoChance,
            &routine,
            1000,
        );
        let out = ex.regs;
        assert_eq!(armed.disarm(), 0, "exec allocated");
        res.map(|_| out)
    }

    fn chars(&mut self, r: ObjRef) -> (i16, i16, u32) {
        gx_view::chars::pull(&*self.g, &mut *self.d, &Book, &mut *self.x).unwrap();
        let e = gx_view::chars::get(&Buffer::view(&*self.d), usize::from(r.slot)).unwrap();
        (e.power, e.toughness, e.copy)
    }
}

/// CR 111.1, 614.1d, 707.2: `CREATE_TOKEN_COPY_TAPPED` creates a token copy on
/// the battlefield with `status::TAPPED` set and emits no `Tap` event; plain
/// `CREATE_TOKEN_COPY` in the same harness enters untapped.
#[test]
fn token_copy_tapped_enters_tapped_without_a_tap_event() {
    let mut w = World::new();
    let src = w.put_bf(DFC, 0);
    // Transform `src` to its 3/3 back face so the copy must snapshot face 1.
    w.run(0, "SET_FACE r0, #0, #0\nRET", &[src.to_u32()])
        .unwrap();
    assert_eq!(w.chars(src), (3, 3, copy_val::pack(DFC, 1, 0)));

    w.log = CountLog::new();
    let tapped_regs = w
        .run(
            1,
            "CREATE_TOKEN_COPY_TAPPED r0, r1, ctx.controller\nRET",
            &[0, src.to_u32()],
        )
        .unwrap();
    let tok_tapped = ObjRef::from_u32(tapped_regs.r[0]);
    assert_eq!(tapped_regs.dead & 1, 0, "dst register is live");
    assert!(w.g.resolve(tok_tapped).is_some(), "tapped token is live");
    let s = w.g.slots[usize::from(tok_tapped.slot)];
    assert_eq!(s.zone, zone::battlefield(4));
    assert_eq!((s.owner(), s.controller()), (1, 1));
    assert_ne!(s.status & status::TOKEN, 0, "is a token");
    assert_ne!(s.status & status::TAPPED, 0, "entered tapped (CR 614.1d)");
    assert_eq!(w.log.of(K::Tap), 0, "entering tapped emits no Tap event");
    assert_eq!(w.log.of(K::ZoneMove), 1, "one Create ZoneMove emitted");
    assert_eq!(w.chars(tok_tapped), (3, 3, copy_val::pack(DFC, 1, 0)));

    // Plain `CREATE_TOKEN_COPY` in the same harness enters untapped.
    w.log = CountLog::new();
    let plain_regs = w
        .run(
            1,
            "CREATE_TOKEN_COPY r0, r1, ctx.controller\nRET",
            &[0, src.to_u32()],
        )
        .unwrap();
    let tok_plain = ObjRef::from_u32(plain_regs.r[0]);
    assert!(w.g.resolve(tok_plain).is_some());
    let sp = w.g.slots[usize::from(tok_plain.slot)];
    assert_eq!(sp.zone, zone::battlefield(4));
    assert_ne!(sp.status & status::TOKEN, 0);
    assert_eq!(
        sp.status & status::TAPPED,
        0,
        "plain CREATE_TOKEN_COPY enters untapped"
    );
    assert_eq!(w.log.of(K::Tap), 0);
    assert_eq!(w.chars(tok_plain), (3, 3, copy_val::pack(DFC, 1, 0)));
}

/// CR 111.12, 608.2b, 608.2h, 614.1d, 707.2: `CREATE_TOKEN_COPY_TAPPED` of a
/// source that has already left the battlefield reads its held LKI and still
/// enters tapped without a `Tap` event; with no held LKI, no token is created
/// and the destination register is left dead.
#[test]
fn token_copy_tapped_of_a_gone_object_reads_its_lki() {
    let mut w = World::new();
    let src = w.put_bf(BEAST, 0);
    w.depart_with_lki(src, 0);
    assert!(w.g.resolve(src).is_none(), "source has left its zone");

    w.log = CountLog::new();
    let regs = w
        .run(
            0,
            "CREATE_TOKEN_COPY_TAPPED r0, r1, ctx.controller\nRET",
            &[0, src.to_u32()],
        )
        .unwrap();
    let tok = ObjRef::from_u32(regs.r[0]);
    assert_eq!(regs.dead & 1, 0, "dst register live via held LKI");
    assert!(w.g.resolve(tok).is_some(), "token created from LKI");
    let s = w.g.slots[usize::from(tok.slot)];
    assert_eq!(s.zone, zone::battlefield(4));
    assert_ne!(s.status & status::TOKEN, 0);
    assert_ne!(s.status & status::TAPPED, 0, "LKI copy enters tapped");
    assert_eq!(w.log.of(K::Tap), 0, "no Tap event");
    assert_eq!(w.chars(tok), (4, 5, copy_val::pack(BEAST, 0, 0)));

    // Without held LKI, a stale source creates nothing and leaves dst dead.
    w.group = None;
    w.log = CountLog::new();
    let dead_regs = w
        .run(
            0,
            "CREATE_TOKEN_COPY_TAPPED r0, r1, ctx.controller\nRET",
            &[0, src.to_u32()],
        )
        .unwrap();
    assert_ne!(
        dead_regs.dead & 1,
        0,
        "stale source with no LKI leaves dst dead"
    );
    assert_eq!(w.log.of(K::ZoneMove), 0, "no ZoneMove emitted");
    assert_eq!(w.log.of(K::Tap), 0, "no Tap emitted");
}

/// CR 111.1, 614.1d, 707.2: multiple `CREATE_TOKEN_COPY_TAPPED` ops inside
/// `BATCH_OPEN..BATCH_CLOSE` create distinct tapped token copies in one batch
/// with no `Tap` events (the myriad multi-opponent creation shape), and an
/// instant source creates nothing.
#[test]
fn token_copy_tapped_batch_and_spell_refusal() {
    let mut w = World::new();
    let src = w.put_bf(BEAST, 0);
    w.log = CountLog::new();
    let regs = w
        .run(
            0,
            "BATCH_OPEN\n\
             CREATE_TOKEN_COPY_TAPPED r0, r2, ctx.controller\n\
             CREATE_TOKEN_COPY_TAPPED r1, r2, ctx.controller\n\
             BATCH_CLOSE\n\
             RET",
            &[0, 0, src.to_u32()],
        )
        .unwrap();
    let t0 = ObjRef::from_u32(regs.r[0]);
    let t1 = ObjRef::from_u32(regs.r[1]);
    assert_ne!(t0.slot, t1.slot, "distinct token slots in one batch");
    for tok in [t0, t1] {
        assert!(w.g.resolve(tok).is_some());
        let s = w.g.slots[usize::from(tok.slot)];
        assert_eq!(s.zone, zone::battlefield(4));
        assert_ne!(s.status & status::TOKEN, 0);
        assert_ne!(s.status & status::TAPPED, 0);
        assert_eq!(w.chars(tok), (4, 5, copy_val::pack(BEAST, 0, 0)));
    }
    assert_eq!(w.log.of(K::ZoneMove), 2);
    assert_eq!(w.log.of(K::Tap), 0);

    // CR 111.5, 304.4: an instant source creates no token copy.
    let instant = w.put_in(SPELL, 0, zone::graveyard(0));
    w.log = CountLog::new();
    let refused = w
        .run(
            0,
            "CREATE_TOKEN_COPY_TAPPED r0, r1, ctx.controller\nRET",
            &[0, instant.to_u32()],
        )
        .unwrap();
    assert_ne!(refused.dead & 1, 0, "instant copy leaves dst dead");
    assert_eq!(w.log.of(K::ZoneMove), 0);
}

/// CR 111.1, 400.7, 614.1d, 616.1: when an optional entry replacement suspends
/// `CREATE_TOKEN_COPY_TAPPED`, restarting through `follow.rs` writes the new
/// tapped token's `ObjRef` into `dst` so the next op reaches it.
#[test]
fn token_copy_tapped_restarts_after_replace_suspension() {
    let mut w = World::new();
    let src = w.put_bf(BEAST, 0);
    w.put_bf(stub::MAY_ENTER, 0);

    let mut ops = [Op::ZERO; 16];
    let n = assemble(
        "CREATE_TOKEN_COPY_TAPPED r0, r1, ctx.controller\nADD_COUNTERS r0, #1, #1\nRET",
        &mut ops,
    )
    .expect("assembles");
    let routine = Routine {
        ops: &ops[..n + 1],
        consts: &[],
    };
    let mut staged = [Event::ZERO; 64];
    let mut payload = [0u16; 128];
    let armed = gx_alloc::check::arm();
    let (pc, iter, aux, regs) = {
        let mut ex = Exec::new(
            Context::seats(0, 0),
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&Book, &mut *w.x),
            },
        );
        ex.regs.r[1] = src.to_u32();
        // First run suspends on the optional replacement, holding the staged Create.
        let err = ex
            .run::<Full, dyn FullLog, St, NoChance>(
                &mut w.g,
                &mut w.d,
                &mut w.log,
                &mut NoChance,
                &routine,
                1000,
            )
            .expect_err("suspends on optional entry replacement");
        assert!(matches!(err, ExecError::Suspended { .. }), "got {err:?}");
        (ex.pc, ex.iter, ex.aux, ex.regs)
    };
    let staged_ev = staged[0];
    assert_eq!(staged_ev.kind, K::ZoneMove as u8);
    // Simulate the Replace frame finishing by emitting the staged creation.
    emit::<Full, dyn FullLog, St>(&mut w.g, &mut w.d, &mut w.log, &staged_ev, &[]).unwrap();

    // Resuming runs `follow.rs`'s restart arm, sets `r0`, and runs ADD_COUNTERS.
    let (tok, dead) = {
        let mut ex = Exec::new(
            Context::seats(0, 0),
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&Book, &mut *w.x),
            },
        );
        ex.pc = pc;
        ex.iter = iter;
        ex.aux = aux;
        ex.regs = regs;
        ex.run::<Full, dyn FullLog, St, NoChance>(
            &mut w.g,
            &mut w.d,
            &mut w.log,
            &mut NoChance,
            &routine,
            1000,
        )
        .expect("resumes cleanly");
        (ObjRef::from_u32(ex.regs.r[0]), ex.regs.dead)
    };
    assert_eq!(armed.disarm(), 0, "exec allocated");

    assert_eq!(dead & 1, 0, "restart left dst live");
    assert!(w.g.resolve(tok).is_some(), "created token is live");
    let s = w.g.slots[usize::from(tok.slot)];
    assert_ne!(s.status & status::TOKEN, 0);
    assert_ne!(s.status & status::TAPPED, 0, "restarted copy is tapped");
    assert_eq!(w.log.of(K::AddCounters), 1, "following op reached r0");
    assert_eq!(w.log.of(K::Tap), 0, "no Tap event");
}
