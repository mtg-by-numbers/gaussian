//! `COPY_STACK_OBJECT` and `MANIFEST` / `MANIFEST_DREAD` destination register
//! liveness (issue #1212 item 7; CR 101.3, 111.12, 609.3, 701.40, 701.58,
//! 701.62, 707.10): when nothing is created on the stack or manifested onto
//! the battlefield, destination register `a` is killed so a following op that
//! reads it skips rather than acting on a stale prior value. Every engine call
//! uses the `Full` journal, is armed, and allocates nothing.

gx_alloc::install!();

use gx_core::act::Acted;
use gx_core::control::replace as rframe;
use gx_core::control::{Ctx, Env, FrameKind, StoreRng};
use gx_core::exec::{Context, Done, Exec, ExecError, Regs, Routine, Work};
use gx_core::replace::DECLINE;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_state::event::emit::{self, set_tail};
use gx_state::event::{Event, EventKind as K, Purpose, SourceFlag};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;

struct Faces;

impl Program for Faces {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: 1 << 3,
            power: 2,
            toughness: 2,
            name: u32::from(card) + 1,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
}

struct Count {
    kinds: [u32; 128],
}

impl Count {
    fn new() -> Self {
        Self { kinds: [0; 128] }
    }
    fn of(&self, k: K) -> u32 {
        self.kinds[k as usize]
    }
}

impl FullLog for Count {
    fn append(&mut self, ev: &Event) {
        self.kinds[(ev.kind & 0x7f) as usize] += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _mark: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _mark: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct Tape;

impl ChanceSource for Tape {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(&mut self, _: Purpose, _: u32) -> Result<u32, ChanceError> {
        Ok(0)
    }
    fn shuffle(&mut self, order: &mut [u16]) -> Result<(), ChanceError> {
        for (i, slot) in order.iter_mut().enumerate() {
            *slot = i as u16;
        }
        Ok(())
    }
}

struct Game {
    g: Box<St>,
    d: Box<Dv>,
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
        let mut game = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
            log: Count::new(),
            next: 0,
        };
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Faces, &mut *game.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
            &mut game.g,
            &mut game.d,
            &mut game.log,
            &mut env,
        );
        cx.push(FrameKind::Melee, 0, &[]).unwrap();
        game
    }

    fn put(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(to, Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        emit::emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut Count::new(), &ev, &[])
            .unwrap()
    }

    fn cease(&mut self, o: ObjRef) {
        let ev = Event::zone_move(0, o.to_u32(), pack_dest(zone::NONE, Pos::Top), Cause::Cease);
        emit::emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut Count::new(), &ev, &[])
            .unwrap();
    }

    /// Places a 1-set-register tail in `g.frames` (for `MANIFEST #2` dread).
    fn alloc_sets(&mut self) -> u16 {
        let at = 512usize;
        let bytes = set_tail::SETS + self.g.slots.len().div_ceil(8);
        assert!(at + bytes <= self.g.frames.len());
        self.g.frames[at + set_tail::K] = 1;
        at as u16
    }

    fn run_regs(
        &mut self,
        text: &str,
        init: Regs,
        sets: Option<u16>,
    ) -> (Result<Done, ExecError>, u16, u16, u32, Regs) {
        let mut ops = [Op::ZERO; 16];
        let n = assemble(text, &mut ops).expect("assembles");
        let routine = Routine {
            ops: &ops[..n + 1],
            consts: &[],
        };
        self.run_from(&routine, 0, 0, 0, init, sets)
    }

    fn run_from(
        &mut self,
        routine: &Routine<'_>,
        pc: u16,
        iter: u16,
        aux: u32,
        regs: Regs,
        sets: Option<u16>,
    ) -> (Result<Done, ExecError>, u16, u16, u32, Regs) {
        let mut staged = [Event::ZERO; 16];
        let mut payload = [0u16; 16];
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(
            Context::seats(0, 0),
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&Faces, &mut *self.x),
            },
        );
        ex.pc = pc;
        ex.iter = iter;
        ex.aux = aux;
        ex.regs = regs;
        ex.sets = sets;
        let res = ex.run::<Full, dyn FullLog, St, _>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut Tape,
            routine,
            100,
        );
        let out = (ex.pc, ex.iter, ex.aux, ex.regs);
        assert_eq!(armed.disarm(), 0, "exec allocated");
        (res, out.0, out.1, out.2, out.3)
    }

    fn answer_replace(&mut self, answer: u16) {
        *self.x = gx_state::scratch::n4::Scratch::ZERO;
        let armed = gx_alloc::check::arm();
        let ans = rframe::answer::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, &Faces, &mut *self.x),
            answer,
        );
        assert_eq!(armed.disarm(), 0, "answer allocated");
        assert!(matches!(ans, Ok(Acted::Done { .. })), "got {ans:?}");
    }
}

/// Case 1 (CR 101.3, 609.3, 707.10): `COPY_STACK_OBJECT` with a source that
/// already left the stack kills destination register `r0` so `GAIN_LIFE` skips
/// instead of using the pre-loaded `#5`.
#[test]
fn copy_stack_object_departed_src_kills_dest_reg() {
    let mut g = Game::new();
    let spell = g.put(7, 0, zone::stack(4));
    g.cease(spell);

    let mut init = Regs::ZERO;
    init.r[1] = spell.to_u32();
    let (res, _, _, _, regs) = g.run_regs(
        "LOAD r0, #5\nCOPY_STACK_OBJECT r0, r1, ctx.controller\nGAIN_LIFE ctx.controller, r0\nRET",
        init,
        None,
    );
    assert!(res.is_ok(), "unexpected error: {res:?}");
    assert_ne!(
        regs.dead & (1 << 0),
        0,
        "r0 must be dead after departed-src COPY_STACK_OBJECT"
    );
    assert_eq!(
        g.g.seats[0].life, 20,
        "controller must gain 0 life when r0 is dead"
    );
}

/// Case 2 (CR 101.3, 609.3, 707.10): `COPY_STACK_OBJECT` with a dead `who`
/// register kills destination register `r0` so `GAIN_LIFE` skips.
#[test]
fn copy_stack_object_dead_who_kills_dest_reg() {
    let mut g = Game::new();
    let spell = g.put(7, 0, zone::stack(4));

    let mut init = Regs::ZERO;
    init.r[1] = spell.to_u32();
    init.dead = 1 << 2;
    let (res, _, _, _, regs) = g.run_regs(
        "LOAD r0, #5\nCOPY_STACK_OBJECT r0, r1, r2\nGAIN_LIFE ctx.controller, r0\nRET",
        init,
        None,
    );
    assert!(res.is_ok(), "unexpected error: {res:?}");
    assert_ne!(
        regs.dead & (1 << 0),
        0,
        "r0 must be dead after dead-who COPY_STACK_OBJECT"
    );
    assert_eq!(
        g.g.zone_slots(zone::stack(4)),
        &[spell.slot],
        "no copy created on the stack"
    );
    assert_eq!(
        g.g.seats[0].life, 20,
        "controller must gain 0 life when r0 is dead"
    );
}

/// Case 3 (CR 101.3, 609.3, 707.10, 616.1): `COPY_STACK_OBJECT` replaced away
/// via `MAY_SKIP_COPY` leaves the slot free in `finish_copy` and kills `r0` so
/// `GAIN_LIFE` skips.
#[test]
fn copy_stack_object_replaced_away_kills_dest_reg() {
    let mut g = Game::new();
    g.put(stub::MAY_SKIP_COPY, 0, zone::battlefield(4));
    let spell = g.put(7, 0, zone::stack(4));

    let mut ops = [Op::ZERO; 16];
    let n = assemble(
        "LOAD r0, #5\nCOPY_STACK_OBJECT r0, r1, ctx.controller\nGAIN_LIFE ctx.controller, r0\nRET",
        &mut ops,
    )
    .unwrap();
    let routine = Routine {
        ops: &ops[..n + 1],
        consts: &[],
    };
    let mut init = Regs::ZERO;
    init.r[1] = spell.to_u32();

    let (res, pc, iter, aux, regs) = g.run_from(&routine, 0, 0, 0, init, None);
    assert!(
        matches!(res, Err(ExecError::Suspended { pc: 1, .. })),
        "expected Replace suspension, got {res:?}"
    );
    // Apply the skip replacement so no stack copy is made.
    g.answer_replace(0);
    let (res, _, _, _, regs) = g.run_from(&routine, pc, iter, aux, regs, None);
    assert!(res.is_ok(), "resumed routine failed: {res:?}");
    assert_eq!(g.log.of(K::CopyStack), 0, "copy was dropped");
    assert_ne!(
        regs.dead & (1 << 0),
        0,
        "r0 must be dead when finish_copy finds slot free"
    );
    assert_eq!(
        g.g.seats[0].life, 20,
        "controller must gain 0 life when r0 is dead"
    );
}

/// Guard (CR 707.10, 616.1): declining `MAY_SKIP_COPY` creates the copy and
/// revives `r0` with the copy's live `ObjRef`.
#[test]
fn copy_stack_object_declined_drop_fills_dest_reg() {
    let mut g = Game::new();
    g.put(stub::MAY_SKIP_COPY, 0, zone::battlefield(4));
    let spell = g.put(7, 0, zone::stack(4));

    let mut ops = [Op::ZERO; 16];
    let n = assemble("COPY_STACK_OBJECT r0, r1, ctx.controller\nRET", &mut ops).unwrap();
    let routine = Routine {
        ops: &ops[..n + 1],
        consts: &[],
    };
    let mut init = Regs::ZERO;
    init.r[1] = spell.to_u32();
    init.dead = 1 << 0;

    let (res, pc, iter, aux, regs) = g.run_from(&routine, 0, 0, 0, init, None);
    assert!(matches!(res, Err(ExecError::Suspended { pc: 0, .. })));
    g.answer_replace(DECLINE);
    let (res, _, _, _, regs) = g.run_from(&routine, pc, iter, aux, regs, None);
    assert!(res.is_ok(), "resumed routine failed: {res:?}");
    assert_eq!(regs.dead & (1 << 0), 0, "r0 must be live after copy");
    let copy = ObjRef::from_u32(regs.r[0]);
    assert_ne!(copy.slot, spell.slot);
    assert_eq!(g.g.resolve(copy), Some(copy.slot));
}

/// Case 4a (CR 101.3, 609.3, 701.40a, 701.58a, 701.62b): `MANIFEST` `#0`, `#1`,
/// and `#2` on an empty library kill destination register `r0` so `GAIN_LIFE`
/// skips instead of gaining 5 life.
#[test]
fn manifest_empty_library_kills_dest_reg() {
    for (kind, text) in [
        (
            0,
            "LOAD r0, #5\nMANIFEST r0, ctx.controller, #0\nGAIN_LIFE ctx.controller, r0\nRET",
        ),
        (
            1,
            "LOAD r0, #5\nMANIFEST r0, ctx.controller, #1\nGAIN_LIFE ctx.controller, r0\nRET",
        ),
        (
            2,
            "LOAD r0, #5\nMANIFEST r0, ctx.controller, #2\nGAIN_LIFE ctx.controller, r0\nRET",
        ),
    ] {
        let mut g = Game::new();
        let (res, _, _, _, regs) = g.run_regs(text, Regs::ZERO, None);
        assert!(res.is_ok(), "kind {kind}: unexpected error {res:?}");
        assert_ne!(
            regs.dead & (1 << 0),
            0,
            "kind {kind}: r0 must be dead on empty library"
        );
        assert_eq!(
            g.g.seats[0].life, 20,
            "kind {kind}: controller must gain 0 life when r0 is dead"
        );
        if kind == 2 {
            assert_eq!(
                g.log.of(K::Act),
                1,
                "kind 2: empty-library manifest dread still emits Act(MANIFEST_DREAD)"
            );
        }
    }
}

/// Case 4b (CR 101.3, 609.3, 701.40a, 701.58a, 701.62a): `MANIFEST` `#0`, `#1`,
/// and `#2` with a dead `who` register kill `r0` so `GAIN_LIFE` skips.
#[test]
fn manifest_dead_who_kills_dest_reg() {
    for (kind, text) in [
        (
            0,
            "LOAD r0, #5\nMANIFEST r0, r1, #0\nGAIN_LIFE ctx.controller, r0\nRET",
        ),
        (
            1,
            "LOAD r0, #5\nMANIFEST r0, r1, #1\nGAIN_LIFE ctx.controller, r0\nRET",
        ),
        (
            2,
            "LOAD r0, #5\nMANIFEST r0, r1, #2\nGAIN_LIFE ctx.controller, r0\nRET",
        ),
    ] {
        let mut g = Game::new();
        g.put(7, 0, zone::library(0));
        let mut init = Regs::ZERO;
        init.dead = 1 << 1;
        let (res, _, _, _, regs) = g.run_regs(text, init, None);
        assert!(res.is_ok(), "kind {kind}: unexpected error {res:?}");
        assert_ne!(
            regs.dead & (1 << 0),
            0,
            "kind {kind}: r0 must be dead when who is dead"
        );
        assert_eq!(
            g.g.zone_slots(zone::library(0)).len(),
            1,
            "kind {kind}: library card untouched"
        );
        assert_eq!(
            g.g.seats[0].life, 20,
            "kind {kind}: controller must gain 0 life when r0 is dead"
        );
    }
}

/// Case 4c (CR 101.3, 609.3, 701.62a, 701.62b): if the library is empty when
/// `MANIFEST #2` resumes in `dread_chosen`, `r0` is killed so `GAIN_LIFE`
/// skips, and `Act(MANIFEST_DREAD)` still emits.
#[test]
fn manifest_dread_chosen_empty_library_kills_dest_reg() {
    let mut g = Game::new();
    let sets = g.alloc_sets();
    let c1 = g.put(7, 0, zone::library(0));
    let c2 = g.put(8, 0, zone::library(0));

    let mut ops = [Op::ZERO; 16];
    let n = assemble(
        "LOAD r0, #5\nMANIFEST r0, ctx.controller, #2\nGAIN_LIFE ctx.controller, r0\nRET",
        &mut ops,
    )
    .unwrap();
    let routine = Routine {
        ops: &ops[..n + 1],
        consts: &[],
    };
    let (res, _, iter, aux, regs) = g.run_from(&routine, 0, 0, 0, Regs::ZERO, Some(sets));
    let choose_pc = match res {
        Err(ExecError::Choose { pc, .. }) => pc,
        other => panic!("expected Choose suspension, got {other:?}"),
    };
    assert_eq!(choose_pc, 1);
    // Empty the library before dread_chosen runs.
    g.cease(c1);
    g.cease(c2);
    let (res, _, _, _, regs) = g.run_from(&routine, choose_pc, iter, aux, regs, Some(sets));
    assert!(res.is_ok(), "resumed dread_chosen failed: {res:?}");
    assert_ne!(
        regs.dead & (1 << 0),
        0,
        "r0 must be dead when dread_chosen sees empty library"
    );
    assert_eq!(
        g.g.seats[0].life, 20,
        "controller must gain 0 life when r0 is dead"
    );
    assert_eq!(
        g.log.of(K::Act),
        1,
        "Act(MANIFEST_DREAD) still emits when dread_chosen sees empty library"
    );
}

/// Case 5a (CR 101.3, 111.12, 609.3, 701.40f, 701.58a, 701.62a): `MANIFEST`
/// `#0`, `#1`, and `#2` (1-card library) dropped synchronously by `CANT_ENTER`
/// kill `r0` so `GAIN_LIFE` skips. The card stays in the library, but one that
/// `#2` looked at and did not manifest goes to the graveyard (CR 701.62a).
#[test]
fn manifest_dropped_by_cant_enter_kills_dest_reg() {
    for (kind, text) in [
        (
            0,
            "LOAD r0, #5\nMANIFEST r0, ctx.controller, #0\nGAIN_LIFE ctx.controller, r0\nRET",
        ),
        (
            1,
            "LOAD r0, #5\nMANIFEST r0, ctx.controller, #1\nGAIN_LIFE ctx.controller, r0\nRET",
        ),
        (
            2,
            "LOAD r0, #5\nMANIFEST r0, ctx.controller, #2\nGAIN_LIFE ctx.controller, r0\nRET",
        ),
    ] {
        let mut g = Game::new();
        g.put(stub::CANT_ENTER, 0, zone::battlefield(4));
        let card = g.put(7, 0, zone::library(0));

        let (res, _, _, _, regs) = g.run_regs(text, Regs::ZERO, None);
        assert!(res.is_ok(), "kind {kind}: unexpected error {res:?}");
        assert_eq!(
            g.g.slots[usize::from(card.slot)].zone,
            if kind == 2 {
                zone::graveyard(0)
            } else {
                zone::library(0)
            },
            "kind {kind}: where a card that can't be manifested is"
        );
        assert_ne!(
            regs.dead & (1 << 0),
            0,
            "kind {kind}: r0 must be dead when CANT_ENTER drops manifest"
        );
        assert_eq!(
            g.g.seats[0].life, 20,
            "kind {kind}: controller must gain 0 life when r0 is dead"
        );
    }
}

/// Case 5b (CR 101.3, 609.3, 614.1a, 701.40a, 701.58a, 701.62a): when
/// `MAY_EXILE_ENTERING` is accepted on `MANIFEST` `#0`, `#1`, or `#2`, the
/// card goes to exile instead of the battlefield, so `r0` stays dead after
/// resuming and `GAIN_LIFE` skips.
#[test]
fn manifest_redirected_to_exile_kills_dest_reg() {
    for (kind, text) in [
        (
            0,
            "LOAD r0, #5\nMANIFEST r0, ctx.controller, #0\nGAIN_LIFE ctx.controller, r0\nRET",
        ),
        (
            1,
            "LOAD r0, #5\nMANIFEST r0, ctx.controller, #1\nGAIN_LIFE ctx.controller, r0\nRET",
        ),
        (
            2,
            "LOAD r0, #5\nMANIFEST r0, ctx.controller, #2\nGAIN_LIFE ctx.controller, r0\nRET",
        ),
    ] {
        let mut g = Game::new();
        g.put(stub::MAY_EXILE_ENTERING, 0, zone::battlefield(4));
        let card = g.put(7, 0, zone::library(0));

        let mut ops = [Op::ZERO; 16];
        let n = assemble(text, &mut ops).unwrap();
        let routine = Routine {
            ops: &ops[..n + 1],
            consts: &[],
        };
        let (res, pc, iter, aux, regs) = g.run_from(&routine, 0, 0, 0, Regs::ZERO, None);
        assert!(
            matches!(res, Err(ExecError::Suspended { pc: 1, .. })),
            "kind {kind}: expected Replace suspension, got {res:?}"
        );
        // Accept exile replacement (option 0).
        g.answer_replace(0);
        let (res, _, _, _, regs) = g.run_from(&routine, pc, iter, aux, regs, None);
        assert!(res.is_ok(), "kind {kind}: resumed routine failed: {res:?}");
        assert_eq!(
            g.g.slots[usize::from(card.slot)].zone,
            zone::exile(4),
            "kind {kind}: card was exiled"
        );
        assert_ne!(
            regs.dead & (1 << 0),
            0,
            "kind {kind}: r0 must stay dead when manifest redirected off battlefield"
        );
        assert_eq!(
            g.g.seats[0].life, 20,
            "kind {kind}: controller must gain 0 life when r0 is dead"
        );
    }
}

/// Guard (CR 701.40a, 701.58a, 701.62a): when `MANIFEST` `#0`, `#1`, or `#2`
/// succeeds (including after declining `MAY_EXILE_ENTERING`), `r0` is revived
/// and holds the manifested battlefield permanent.
#[test]
fn manifest_succeeded_revives_dest_reg() {
    for (kind, text) in [
        (0, "MANIFEST r0, ctx.controller, #0\nRET"),
        (1, "MANIFEST r0, ctx.controller, #1\nRET"),
        (2, "MANIFEST r0, ctx.controller, #2\nRET"),
    ] {
        let mut g = Game::new();
        g.put(stub::MAY_EXILE_ENTERING, 0, zone::battlefield(4));
        let card = g.put(7, 0, zone::library(0));

        let mut ops = [Op::ZERO; 16];
        let n = assemble(text, &mut ops).unwrap();
        let routine = Routine {
            ops: &ops[..n + 1],
            consts: &[],
        };
        let mut init = Regs::ZERO;
        init.dead = 1 << 0;
        let (res, pc, iter, aux, regs) = g.run_from(&routine, 0, 0, 0, init, None);
        assert!(matches!(res, Err(ExecError::Suspended { pc: 0, .. })));
        g.answer_replace(DECLINE);
        let (res, _, _, _, regs) = g.run_from(&routine, pc, iter, aux, regs, None);
        assert!(res.is_ok(), "kind {kind}: resumed routine failed: {res:?}");
        assert_eq!(
            regs.dead & (1 << 0),
            0,
            "kind {kind}: r0 must be live after manifest entered battlefield"
        );
        let m = ObjRef::from_u32(regs.r[0]);
        assert_eq!(m.slot, card.slot);
        let s = g.g.slots[usize::from(m.slot)];
        assert_eq!(s.zone, zone::battlefield(4));
        assert_ne!(s.status & status::FACE_DOWN, 0);
    }
}

/// Review #1313 item 4 (CR 707.10, 608.2b): `COPY_STACK_OBJECT` of a live
/// object that is not on the stack (here a battlefield permanent) has nothing
/// to copy: the routine continues, `r0` is dead so `GAIN_LIFE` skips, and no
/// `CopyStack` row is staged.
#[test]
fn copy_stack_object_live_non_stack_src_kills_dest_reg() {
    let mut g = Game::new();
    let perm = g.put(7, 0, zone::battlefield(4));

    let mut init = Regs::ZERO;
    init.r[1] = perm.to_u32();
    let (res, _, _, _, regs) = g.run_regs(
        "LOAD r0, #5\nCOPY_STACK_OBJECT r0, r1, ctx.controller\nGAIN_LIFE ctx.controller, r0\nRET",
        init,
        None,
    );
    assert!(res.is_ok(), "unexpected error: {res:?}");
    assert_ne!(
        regs.dead & (1 << 0),
        0,
        "r0 must be dead after a non-stack COPY_STACK_OBJECT"
    );
    assert_eq!(g.log.of(K::CopyStack), 0, "nothing was copied");
    assert_eq!(
        g.g.seats[0].life, 20,
        "controller must gain 0 life when r0 is dead"
    );
}

/// Review #1313 item 3 (CR 701.40e, 701.58e, 608.2b): several manifested
/// cards are manifested one at a time, so `MANIFEST` inside an open batch is
/// refused with `BatchNested`, as `MANIFEST #2` (dread) is, and stages no
/// `ZoneMove`.
#[test]
fn manifest_in_an_open_batch_is_refused() {
    for kind in 0..2 {
        let mut g = Game::new();
        let card = g.put(7, 0, zone::library(0));
        let text = format!("BATCH_OPEN\nMANIFEST r0, ctx.controller, #{kind}\nBATCH_CLOSE\nRET");
        let (res, _, _, _, _) = g.run_regs(&text, Regs::ZERO, None);
        assert!(
            matches!(res, Err(ExecError::BatchNested(1))),
            "kind {kind}: got {res:?}"
        );
        assert_eq!(g.log.of(K::ZoneMove), 0, "kind {kind}: no move staged");
        assert_eq!(
            g.g.slots[usize::from(card.slot)].zone,
            zone::library(0),
            "kind {kind}: card stayed in the library"
        );
    }
}

/// Issue #1425 item 7 (CR 701.40e, 701.58e): `MANIFEST #0/#1` inside an open
/// batch must refuse with `BatchNested` even when the library is empty or every
/// library card is already staged as a `ZoneMove` in the open batch.
#[test]
fn manifest_in_open_batch_with_empty_library_is_refused() {
    for kind in 0..2 {
        // Case A: empty library.
        let mut g = Game::new();
        let text = format!("BATCH_OPEN\nMANIFEST r0, ctx.controller, #{kind}\nBATCH_CLOSE\nRET");
        let (res, _, _, _, _) = g.run_regs(&text, Regs::ZERO, None);
        assert!(
            matches!(res, Err(ExecError::BatchNested(1))),
            "empty library kind {kind}: got {res:?}"
        );

        // Case B: sole library card already staged as a ZoneMove in the open batch.
        let mut g = Game::new();
        let card = g.put(7, 0, zone::library(0));
        let mut init = Regs::ZERO;
        init.r[1] = card.to_u32();
        let text =
            format!("BATCH_OPEN\nEXILE r1\nMANIFEST r0, ctx.controller, #{kind}\nBATCH_CLOSE\nRET");
        let (res, _, _, _, _) = g.run_regs(&text, init, None);
        assert!(
            matches!(res, Err(ExecError::BatchNested(2))),
            "all-staged library kind {kind}: got {res:?}"
        );
        assert_eq!(
            g.g.slots[usize::from(card.slot)].zone,
            zone::library(0),
            "all-staged kind {kind}: card stayed in library"
        );
    }
}
