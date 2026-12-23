//! `CopyStack` and the spell-copy op (CR 707.10, 707.10b, 707.10f; 11
//! "Built decisions (second build)"), and a permanent entering with a
//! chosen face (CR 712.9, 712.11a; the `ZoneMove` `b` of events.toml).
//! Every routine and fold here runs with the checking allocator armed and
//! asserts zero allocations (14).
//!
//! The new-targets `Cast` frame (707.10c) is driven end to end by
//! scenarios/707/a-spell-copy-may-take-new-targets.scn; here the op's half:
//! a copy whose original has no targets finishes in the op.

// The harness is copy_faces.rs's; this file uses part of it.
#![allow(dead_code)]

gx_alloc::install!();

use gx_core::exec::{Context, Done, Exec, ExecError, Routine, Work};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::event::{Purpose, SourceFlag};
use gx_state::journal::{Full, FullLog, FullMark};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

/// Card 7: a 1/1 whose back face (1) is a 3/3. Card 8: a 4/5 with no back.
/// Card 9: a 2/2 whose back face is a sorcery.
struct Faces;

impl Program for Faces {
    fn face(&self, card: u16, face: u8) -> Face {
        let c = |p: i16, t: i16, types: u16| Face {
            types,
            power: p,
            toughness: t,
            name: u32::from(card) * 16 + u32::from(face) + 1,
            ..Face::default()
        };
        match (card, face) {
            (7, 0) => c(1, 1, 1 << 3),
            (7, 1) => c(3, 3, 1 << 3),
            (8, 0) => c(4, 5, 1 << 3),
            (9, 0) => c(2, 2, 1 << 3),
            (9, 1) => c(0, 0, 1 << 9),
            _ => Face::default(),
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
}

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
    card_id: u16,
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
            card_id: 7,
        }
    }

    /// Brings card `card` owned by `owner` into zone `to`; returns its ObjRef.
    fn card(&mut self, owner: u8, to: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(to, Pos::Bottom), Cause::Create)
            .with_b(u32::from(self.card_id) | (owner as u32) << 24);
        let r = emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut Count::new(), &ev, &[]);
        r.unwrap()
    }

    fn bf(&mut self, owner: u8) -> ObjRef {
        self.card(owner, zone::battlefield(4))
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
                derive: PullCx::new(&Faces, &mut *self.x),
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

    fn live(&self, r: ObjRef) -> bool {
        self.g.resolve(r).is_some()
    }
}

impl Game {
    fn chars(&mut self, r: ObjRef) -> (i16, i16, u32) {
        gx_view::chars::pull(&*self.g, &mut *self.d, &Faces, &mut *self.x).unwrap();
        let e =
            gx_view::chars::get(&gx_view::derive::Buffer::view(&*self.d), r.slot as usize).unwrap();
        (e.power, e.toughness, e.copy)
    }
}

fn stack(g: &mut Game, owner: u8) -> ObjRef {
    g.card(owner, zone::stack(4))
}

/// Emits `ev` armed: zero allocations.
fn emit_armed(g: &mut Game, ev: &Event) -> ObjRef {
    let armed = gx_alloc::check::arm();
    let r = emit::<Full, dyn FullLog, St>(&mut g.g, &mut g.d, &mut g.log, ev, &[]);
    assert_eq!(armed.disarm(), 0, "emit allocated");
    r.expect("emits")
}

/// CR 707.10, 707.10b: `COPY_STACK_OBJECT` puts a copy of a spell on the
/// stack under the named seat: a new object with the spell's card and face,
/// the `COPY` status and the original's copiable values as its base; the
/// original stays where it is. No targets: the op finishes itself.
#[test]
fn a_spell_copy_is_a_new_object_on_the_stack() {
    let mut g = Game::new();
    let spell = stack(&mut g, 0);
    let (_, regs) = g
        .run_with(
            "COPY_STACK_OBJECT r1, r0, r2; RET",
            &[spell.to_u32(), 0, 1],
            &mut tape(),
        )
        .expect("copies");
    assert_eq!(g.log.of(K::CopyStack), 1);
    let copy = ObjRef::from_u32(regs[1]);
    assert_ne!(copy.slot, spell.slot);
    let (c, o) = (
        g.g.slots[copy.slot as usize],
        g.g.slots[spell.slot as usize],
    );
    assert_eq!(c.zone, zone::stack(4));
    assert_eq!(o.zone, zone::stack(4), "the original stays");
    assert_eq!((c.card, c.face), (o.card, o.face));
    assert_ne!(c.status & status::COPY, 0);
    assert_eq!(c.status & status::TOKEN, 0, "a token only as it resolves");
    assert_eq!(c.controller(), 1, "controlled by the copying seat");
}

/// The copy of a spell that left the stack is never made: the op finds no
/// live source and emits nothing (707.10 copies a spell, an object on the
/// stack).
#[test]
fn a_gone_spell_is_not_copied() {
    let mut g = Game::new();
    let spell = stack(&mut g, 0);
    let to = pack_dest(zone::graveyard(0), Pos::Top);
    emit_armed(
        &mut g,
        &Event::zone_move(0, spell.to_u32(), to, Cause::Resolve),
    );
    g.run_with(
        "COPY_STACK_OBJECT r1, r0, r2; RET",
        &[spell.to_u32(), 0, 0],
        &mut tape(),
    )
    .expect("runs");
    assert_eq!(g.log.of(K::CopyStack), 0);
}

/// CR 707.10f, 608.3f: a copy of a permanent spell becomes a token as it
/// resolves onto the battlefield.
#[test]
fn a_permanent_spell_copy_resolves_as_a_token() {
    let mut g = Game::new();
    let spell = stack(&mut g, 0);
    let (_, regs) = g
        .run_with(
            "COPY_STACK_OBJECT r1, r0, r2; RET",
            &[spell.to_u32(), 0, 0],
            &mut tape(),
        )
        .expect("copies");
    let copy = ObjRef::from_u32(regs[1]);
    let to = pack_dest(zone::battlefield(4), Pos::Bottom);
    emit_armed(
        &mut g,
        &Event::zone_move(0, copy.to_u32(), to, Cause::Resolve),
    );
    let s = g.g.slots[copy.slot as usize];
    assert_eq!(s.zone, zone::battlefield(4));
    assert_ne!(s.status & status::TOKEN, 0);
}

/// CR 712.9: a modal double-faced card played with its back face up enters
/// with that face; the same move with `b` 0 enters with the main face.
#[test]
fn a_move_onto_the_battlefield_names_the_face_it_enters_with() {
    use gx_state::event::emit::enter_face;
    let mut g = Game::new();
    let back = g.card(0, zone::hand(0));
    let front = g.card(0, zone::hand(0));
    let to = pack_dest(zone::battlefield(4), Pos::Bottom);
    emit_armed(
        &mut g,
        &Event::zone_move(0, back.to_u32(), to, Cause::Play).with_b(1),
    );
    emit_armed(
        &mut g,
        &Event::zone_move(0, front.to_u32(), to, Cause::Play),
    );
    assert_eq!(g.g.slots[back.slot as usize].face, 1);
    assert_eq!(
        g.g.slots[back.slot as usize].status & status::TRANSFORMED,
        0
    );
    assert_eq!(g.g.slots[front.slot as usize].face, 0);
    // 712.11a: put onto the battlefield transformed.
    let t = g.card(0, zone::graveyard(0));
    let b = 1 | enter_face::TRANSFORMED;
    emit_armed(
        &mut g,
        &Event::zone_move(0, t.to_u32(), to, Cause::Effect).with_b(b),
    );
    let s = g.g.slots[t.slot as usize];
    assert_eq!(s.face, 1);
    assert_ne!(s.status & status::TRANSFORMED, 0);
}

/// The face named on a move anywhere but the battlefield is ignored: a card
/// in a graveyard shows its main face (CR 712.6a, 400.7).
#[test]
fn a_face_named_off_the_battlefield_is_ignored() {
    let mut g = Game::new();
    let c = g.card(0, zone::hand(0));
    let to = pack_dest(zone::graveyard(0), Pos::Top);
    emit_armed(
        &mut g,
        &Event::zone_move(0, c.to_u32(), to, Cause::Discard).with_b(1),
    );
    assert_eq!(g.g.slots[c.slot as usize].face, 0);
}

/// Runs `PUT_ONTO_BATTLEFIELD r0, r1, #<flag>` against a custom `Program`,
/// asserting zero allocations.
fn run_put_with_prog(g: &mut Game, prog: &dyn Program, obj: ObjRef, flag: u16) {
    let mut ops = [Op::ZERO; 8];
    let text = format!("PUT_ONTO_BATTLEFIELD r0, r1, #{flag}; RET");
    let n = assemble(&text, &mut ops).expect("assembles");
    let routine = Routine {
        ops: &ops[..n + 1],
        consts: &[],
    };
    let mut staged = [Event::ZERO; 16];
    let mut payload = [0u16; 16];
    let armed = gx_alloc::check::arm();
    let mut ex = Exec::new(
        Context::seats(0, 0),
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(prog, &mut *g.x),
        },
    );
    ex.regs.r[0] = obj.to_u32();
    ex.regs.r[1] = 0;
    let r =
        ex.run::<Full, dyn FullLog, St, _>(&mut g.g, &mut g.d, &mut g.log, &mut tape(), &routine, 100);
    assert_eq!(armed.disarm(), 0, "exec allocated");
    r.expect("put runs");
}

/// Program assigning every layout byte (`0..=13`) a permanent face 1, and
/// `100 + layout` an instant/sorcery face 1 (CR 712.11a, 712.1).
struct AllLayouts;

impl Program for AllLayouts {
    fn face(&self, card: u16, face: u8) -> Face {
        use gx_compile::layout::types::{CREATURE, ENCHANTMENT, INSTANT, SORCERY};
        use gx_view::ce::part::layout;
        let lay = (card % 100) as u8;
        let spell_back = card >= 100;
        let ty = match (face, spell_back, lay) {
            (0, _, layout::ROOM) => ENCHANTMENT,
            (0, _, _) => CREATURE,
            (1, true, layout::OMEN) => INSTANT,
            (1, true, _) => SORCERY,
            (1, false, layout::ROOM) => ENCHANTMENT,
            (1, false, _) => CREATURE,
            _ => return Face::default(),
        };
        Face {
            types: ty,
            power: if ty == CREATURE { 2 } else { 0 },
            toughness: if ty == CREATURE { 2 } else { 0 },
            name: u32::from(card) * 4 + u32::from(face) + 1,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn layout(&self, card: u16) -> u8 {
        (card % 100) as u8
    }
}

/// CR 712.11a, 712.1: only double-faced cards (`TRANSFORMING` or `MODAL`) may
/// enter transformed or converted; flip, prototype, Room and meld cards with
/// a permanent face 1 stay in hand, and split, adventure and omen cards with
/// an instant/sorcery face 1 stay on the stack rather than going to the
/// graveyard.
#[test]
fn put_onto_battlefield_transformed_checks_layout() {
    use gx_view::ce::part::layout;

    let mut g = Game::new();
    let (hand, bf, st, gy) = (
        zone::hand(0),
        zone::battlefield(4),
        zone::stack(4),
        zone::graveyard(0),
    );

    // Non-DFC layouts with a permanent face 1 stay in hand (never enter with face 1 up).
    for lay in [
        layout::NORMAL,
        layout::FLIP,
        layout::PROTOTYPE,
        layout::ROOM,
        layout::MELD,
    ] {
        g.card_id = u16::from(lay);
        let o = g.card(0, hand);
        run_put_with_prog(&mut g, &AllLayouts, o, 2);
        assert_eq!(
            g.g.slots[o.slot as usize].zone, hand,
            "layout {lay} stays in hand"
        );
        run_put_with_prog(&mut g, &AllLayouts, o, 4);
        assert_eq!(
            g.g.slots[o.slot as usize].zone, hand,
            "layout {lay} stays in hand (convert)"
        );
    }

    // Non-DFC layouts with a spell face 1 on the stack stay on the stack (not graveyard).
    for lay in [layout::SPLIT, layout::ADVENTURE, layout::OMEN] {
        g.card_id = 100 + u16::from(lay);
        let o = g.card(0, st);
        run_put_with_prog(&mut g, &AllLayouts, o, 2);
        assert_eq!(
            g.g.slots[o.slot as usize].zone, st,
            "layout {lay} stays on stack"
        );
        run_put_with_prog(&mut g, &AllLayouts, o, 4);
        assert_eq!(
            g.g.slots[o.slot as usize].zone, st,
            "layout {lay} stays on stack (convert)"
        );
    }

    // Double-faced layouts (TRANSFORMING and MODAL) enter back face up, and from
    // the stack with a spell back face go to their owner's graveyard (CR 712.11b).
    for lay in [layout::TRANSFORMING, layout::MODAL] {
        for flag in [2u16, 4u16] {
            g.card_id = u16::from(lay);
            let o = g.card(0, hand);
            run_put_with_prog(&mut g, &AllLayouts, o, flag);
            let s = g.g.slots[o.slot as usize];
            assert_eq!(s.zone, bf, "DFC layout {lay} flag {flag} enters");
            assert_eq!(s.face, 1, "DFC layout {lay} flag {flag} back face");
            assert_ne!(s.status & status::TRANSFORMED, 0);

            g.card_id = 100 + u16::from(lay);
            let sp = g.card(0, st);
            run_put_with_prog(&mut g, &AllLayouts, sp, flag);
            assert_eq!(
                g.g.slots[sp.slot as usize].zone, gy,
                "DFC layout {lay} spell back goes to graveyard"
            );
        }
    }
}

struct SuspendedCopy {
    g: Game,
    spell: ObjRef,
    ops: [Op; 8],
    n: usize,
    res: Result<Done, ExecError>,
    pc: u16,
    iter: u16,
    aux: u32,
    regs: gx_core::exec::Regs,
}

/// Runs `COPY_STACK_OBJECT r1, r0, ctx.controller; RET` on a targeted stack
/// spell with `stub::MAY_SKIP_COPY` on the battlefield so the `CopyStack`
/// batch suspends in a `Replace` frame; answers that choice with `answer`,
/// then resumes the routine from its saved `(pc, iter, aux, regs)`.
fn run_suspended_copy(answer: u16) -> SuspendedCopy {
    use gx_core::act::Acted;
    use gx_core::control::replace as rframe;
    use gx_core::control::{Ctx, Env, FrameKind, StoreRng};
    use gx_state::event::stack_word;
    use gx_view::repl_index::stub;

    const SENTINEL: u32 = 0xDEAD_BEEF;

    let mut g = Game::new();
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Faces, &mut *g.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut g.g, &mut g.d, &mut g.log, &mut env);
        cx.push(FrameKind::Melee, 0, &[]).unwrap();
    }
    g.card_id = stub::MAY_SKIP_COPY;
    g.bf(0);
    g.card_id = 7;
    let spell = stack(&mut g, 0);
    emit_armed(
        &mut g,
        &Event::new(K::StackWord, 0)
            .with_a(spell.to_u32())
            .with_b(1)
            .with_c(stack_word::c(stack_word::TARGETS, 0, 1)),
    );
    assert_ne!(g.g.slots[spell.slot as usize].targets_at, 0);

    let mut ops = [Op::ZERO; 8];
    let n = assemble("COPY_STACK_OBJECT r1, r0, ctx.controller; RET", &mut ops).expect("assembles");
    let routine = Routine {
        ops: &ops[..n + 1],
        consts: &[],
    };
    let mut staged = [Event::ZERO; 16];
    let mut payload = [0u16; 16];

    // First run: CopyStack suspends in a Replace frame.
    let (pc, iter, aux, regs) = {
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(
            Context::seats(0, 0),
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&Faces, &mut *g.x),
            },
        );
        ex.regs.r[0] = spell.to_u32();
        ex.regs.r[1] = SENTINEL;
        let res = ex.run::<Full, dyn FullLog, St, _>(
            &mut g.g,
            &mut g.d,
            &mut g.log,
            &mut tape(),
            &routine,
            100,
        );
        assert_eq!(armed.disarm(), 0, "exec allocated");
        assert!(matches!(res, Err(ExecError::Suspended { pc: 0, .. })));
        (ex.pc, ex.iter, ex.aux, ex.regs)
    };
    assert_eq!(g.log.of(K::CopyStack), 0, "suspended before emit");

    // Answer the optional replacement choice on a fresh Scratch (D2).
    *g.x = gx_state::scratch::n4::Scratch::ZERO;
    let armed = gx_alloc::check::arm();
    let ans = rframe::answer::<Full, dyn FullLog, St, StoreRng>(
        &mut g.g,
        &mut g.d,
        &mut g.log,
        &mut Env::new(&mut StoreRng, &Faces, &mut *g.x),
        answer,
    );
    assert_eq!(armed.disarm(), 0, "answer allocated");
    assert!(matches!(ans, Ok(Acted::Done { .. })));

    // Resume the routine from the saved state after the Replace frame pops.
    let (res, pc, iter, aux, regs) = {
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(
            Context::seats(0, 0),
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&Faces, &mut *g.x),
            },
        );
        ex.pc = pc;
        ex.iter = iter;
        ex.aux = aux;
        ex.regs = regs;
        let r = ex.run::<Full, dyn FullLog, St, _>(
            &mut g.g,
            &mut g.d,
            &mut g.log,
            &mut tape(),
            &routine,
            100,
        );
        let next = (ex.pc, ex.iter, ex.aux, ex.regs);
        assert_eq!(armed.disarm(), 0, "resume allocated");
        (r, next.0, next.1, next.2, next.3)
    };

    SuspendedCopy {
        g,
        spell,
        ops,
        n,
        res,
        pc,
        iter,
        aux,
        regs,
    }
}

/// CR 707.10, 707.10c, 616.1: when `COPY_STACK_OBJECT` suspends in a `Replace`
/// frame and the choice lets the copy happen, resuming sets `dst` to the copy's
/// current `ObjRef` and requests `NEW_TARGETS` exactly once.
#[test]
fn suspended_spell_copy_resumes_with_register_and_new_targets() {
    use gx_core::exec::cast_flag;
    use gx_core::replace::DECLINE;

    let mut s = run_suspended_copy(DECLINE);
    assert_eq!(
        s.g.log.of(K::CopyStack),
        1,
        "declining drop emits CopyStack"
    );
    let (card, flags) = match s.res {
        Err(ExecError::Cast {
            pc: 0, card, flags, ..
        }) => (card, flags),
        other => panic!("expected NEW_TARGETS Cast error, got {other:?}"),
    };
    assert_eq!(flags, cast_flag::NEW_TARGETS);
    let copy = ObjRef::from_u32(card);
    assert_ne!(copy.slot, s.spell.slot);
    assert_eq!(
        s.regs.r[1],
        copy.to_u32(),
        "r1 holds the copy's current ObjRef"
    );
    assert_eq!(s.g.g.resolve(copy), Some(copy.slot), "copy is live");
    let slot = s.g.g.slots[copy.slot as usize];
    assert_eq!(slot.zone, zone::stack(4));
    assert_ne!(slot.status & status::COPY, 0);
    assert_eq!(s.aux, 0, "aux cleared after restart");

    // Resuming again after the Cast (NEW_TARGETS) frame pops must finish at
    // RET without asking for new targets a second time.
    let routine = Routine {
        ops: &s.ops[..s.n + 1],
        consts: &[],
    };
    let mut staged = [Event::ZERO; 16];
    let mut payload = [0u16; 16];
    let armed = gx_alloc::check::arm();
    let mut ex = Exec::new(
        Context::seats(0, 0),
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&Faces, &mut *s.g.x),
        },
    );
    ex.pc = s.pc;
    ex.iter = s.iter;
    ex.aux = s.aux;
    ex.regs = s.regs;
    let fin = ex.run::<Full, dyn FullLog, St, _>(
        &mut s.g.g,
        &mut s.g.d,
        &mut s.g.log,
        &mut tape(),
        &routine,
        100,
    );
    let out = ex.regs.r;
    assert_eq!(armed.disarm(), 0, "second resume allocated");
    assert!(fin.is_ok(), "second resume finishes at RET, got {fin:?}");
    assert_eq!(out[1], copy.to_u32());
}

/// CR 707.10, 707.10c, 616.1: when a replacement choice drops the `CopyStack`
/// event (leaving the target slot free), resuming leaves `dst` unset and asks
/// for no new targets.
#[test]
fn suspended_spell_copy_dropped_leaves_register_unset_and_skips_new_targets() {
    let s = run_suspended_copy(0);
    assert_eq!(s.g.log.of(K::CopyStack), 0, "applying drop suppresses copy");
    assert!(
        s.res.is_ok(),
        "dropped copy finishes without NEW_TARGETS: {:?}",
        s.res
    );
    assert_eq!(s.regs.r[1], 0xDEAD_BEEF, "r1 left unset");
    assert_eq!(s.aux, 0, "aux cleared after restart");
    assert_eq!(
        s.g.g.zone_slots(zone::stack(4)),
        &[s.spell.slot],
        "only the original spell sits on the stack"
    );
}
