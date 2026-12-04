//! Token edge-case rules in `gx-core` (CR 111.5, 111.8, 111.12, 111.13):
//!
//! - CR 111.5: a `CANT_ENTER` replacement drops `CREATE_TOKEN` without
//!   allocating a slot; `CREATE_TOKEN_COPY` of an instant or sorcery card
//!   creates no token.
//! - CR 111.8: a token that has left the battlefield cannot move to another
//!   zone or return to the battlefield; it stays put until SBA 704.5d ceases
//!   it (`Cause::Cease`).
//! - CR 111.12: `CREATE_TOKEN_COPY` of a stale or nonexistent object creates
//!   no token.
//! - CR 111.13: a copy of a permanent spell becomes a token on resolution
//!   with `Cause::Resolve` (not `Cause::Create`), so a `qual::CREATED`
//!   replacement does not apply to it.
//!
//! Every engine run is armed: zero heap allocations.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, INSTANT, SORCERY};
use gx_core::act::{self, Acted};
use gx_core::control::{self, Env, Outcome, StoreRng};
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_state::event::{Event, EventKind as K, emit, emit::CREATE_TOKEN, emit::EmitStore};
use gx_state::journal::{Full, FullLog, FullMark};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{self, ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::{Buffer, PullCx};
use gx_view::repl_index::{self, qual, stub};

const BEAR_CARD: u16 = 1;
const BOLT_CARD: u16 = 2;
const RITE_CARD: u16 = 3;

struct TestProg;

impl Program for TestProg {
    fn face(&self, card: u16, face: u8) -> Face {
        if face != 0 {
            return Face::default();
        }
        match card {
            BEAR_CARD => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name: 1,
                ..Face::default()
            },
            BOLT_CARD => Face {
                types: INSTANT,
                name: 2,
                ..Face::default()
            },
            RITE_CARD => Face {
                types: SORCERY,
                name: 3,
                ..Face::default()
            },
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

static PROG: TestProg = TestProg;

struct Log {
    moves: [Event; 32],
    n_moves: usize,
}

impl Log {
    fn new() -> Self {
        Self {
            moves: [Event::ZERO; 32],
            n_moves: 0,
        }
    }
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if ev.event_kind() == Some(K::ZoneMove) && self.n_moves < self.moves.len() {
            self.moves[self.n_moves] = *ev;
            self.n_moves += 1;
        }
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
}

struct Rig {
    g: Box<n4::Store>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    log: Log,
}

impl Rig {
    fn new() -> Self {
        let mut g = Box::new(n4::Store::EMPTY);
        g.regions().header.seat_fields[0] = 2;
        g.seats[0].life = 20;
        g.seats[1].life = 20;
        Self {
            g,
            d: Box::new(n4::Derived::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log::new(),
        }
    }

    fn put(&mut self, card: u16, owner: u8, z: u8, flags: u8) -> ObjRef {
        let slot = {
            let r = self.g.regions();
            (0..r.slots.len())
                .find(|&i| zone::bit(r.free, i))
                .expect("free slot")
        };
        let b = self.g.regions().header.batch_next;
        let ev = Event::zone_move(
            b,
            slot as u32 | u32::from(card) << 16,
            pack_dest(z, Pos::Top),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24)
        .with_flags(flags);
        let obj = emit::<Full, _, _>(&mut *self.g, &mut *self.d, &mut self.log, &ev, &[])
            .expect("setup put");
        gx_state::event::next_batch(&mut *self.g).expect("next_batch");
        obj
    }

    fn run_ops(&mut self, text: &str, regs_in: &[u32]) -> [u32; 8] {
        let mut ops = [Op::ZERO; 32];
        let n = assemble(text, &mut ops).expect("assemble");
        let ops = &ops[..n + 1];
        let mut staged = [Event::ZERO; 64];
        let mut payload = [0u16; 128];
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(
            Context::seats(0, 0),
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&PROG, &mut *self.x),
            },
        );
        for (i, &v) in regs_in.iter().enumerate() {
            ex.regs.r[i] = v;
        }
        let mut ch = StoreRng;
        ex.run::<Full, _, _, _>(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut ch,
            &Routine { ops, consts: &[] },
            1000,
        )
        .expect("exec");
        assert_eq!(armed.disarm(), 0, "exec allocated");
        ex.regs.r
    }

    fn bf_tokens(&mut self) -> usize {
        let r = self.g.regions();
        let bf = zone::battlefield(r.n);
        zone::segment(r.order, r.zones, r.index, bf)
            .iter()
            .filter(|&&sl| r.slots[usize::from(sl)].status & status::TOKEN != 0)
            .count()
    }

    fn sba_pass(&mut self) {
        let armed = gx_alloc::check::arm();
        let mut ch = StoreRng;
        let mut env = Env::new(&mut ch, &PROG, &mut *self.x);
        let mut cx =
            control::Ctx::<Full, _, _, _>::new(&mut *self.g, &mut *self.d, &mut self.log, &mut env);
        let pushed = control::sba::check(&mut cx).expect("sba check");
        assert!(pushed, "expected SBA frame");
        match control::step::<Full, _, _, _>(&mut *self.g, &mut *self.d, &mut self.log, &mut env) {
            Ok(Outcome::Over) | Err(control::StepError::NoGame) => {}
            other => panic!("unexpected SBA outcome {other:?}"),
        }
        assert_eq!(armed.disarm(), 0, "sba allocated");
    }
}

#[test]
fn cr_111_5_cant_enter_drops_token_creation() {
    let mut t = Rig::new();
    let bf = zone::battlefield(t.g.regions().n);
    t.put(stub::CANT_ENTER, 1, bf, 0);
    let regs = t.run_ops("CREATE_TOKEN r0, #1, ctx.controller\nRET", &[]);
    assert_eq!(regs[0], 0, "dropped token creation leaves dst 0");
    assert_eq!(t.bf_tokens(), 0, "no token created under CANT_ENTER");
}

#[test]
fn cr_111_5_token_copy_of_instant_or_sorcery_creates_nothing() {
    let mut t = Rig::new();
    let gy0 = zone::graveyard(0);
    let bolt = t.put(BOLT_CARD, 0, gy0, 0);
    let rite = t.put(RITE_CARD, 0, gy0, 0);
    let r1 = t.run_ops(
        "CREATE_TOKEN_COPY r1, r0, ctx.controller\nRET",
        &[bolt.to_u32()],
    );
    assert_eq!(r1[1], 0, "instant token copy leaves dst 0");
    let r2 = t.run_ops(
        "CREATE_TOKEN_COPY r1, r0, ctx.controller\nRET",
        &[rite.to_u32()],
    );
    assert_eq!(r2[1], 0, "sorcery token copy leaves dst 0");
    assert_eq!(t.bf_tokens(), 0, "no instant/sorcery token created");
}

#[test]
fn cr_111_8_flickered_token_stays_in_exile_then_ceases_while_card_returns() {
    let mut t = Rig::new();
    let bf = zone::battlefield(t.g.regions().n);
    let exile = zone::exile(t.g.regions().n);
    let tok = t.put(BEAR_CARD, 0, bf, CREATE_TOKEN);
    let card = t.put(BEAR_CARD, 0, bf, 0);

    // Exile then return to battlefield (#2 = battlefield top, #0 = Cause::Effect).
    let r_tok = t.run_ops("EXILE r0\nMOVE r0, #2, #0\nRET", &[tok.to_u32()]);
    let in_exile = ObjRef::from_u32(r_tok[0]);
    let si = store::resolve(t.g.regions().slots, in_exile).expect("token still in exile pre-SBA");
    assert_eq!(
        t.g.regions().slots[usize::from(si)].zone,
        exile,
        "token stays in exile before SBA"
    );
    assert_eq!(t.bf_tokens(), 0, "token did not return to battlefield");

    // SBA 704.5d ceases the token with Cause::Cease.
    t.sba_pass();
    assert!(
        store::resolve(t.g.regions().slots, in_exile).is_none(),
        "token ceased to exist at SBA"
    );
    assert!(zone::bit(t.g.regions().free, usize::from(si)));

    // The exact same routine returns a non-token creature card to the battlefield.
    let r_card = t.run_ops("EXILE r0\nMOVE r0, #2, #0\nRET", &[card.to_u32()]);
    let returned = ObjRef::from_u32(r_card[0]);
    let ci = store::resolve(t.g.regions().slots, returned).expect("card returned");
    assert_eq!(t.g.regions().slots[usize::from(ci)].zone, bf);
}

#[test]
fn cr_111_8_graveyard_token_cannot_be_exiled_or_returned_before_sba() {
    let mut t = Rig::new();
    let bf = zone::battlefield(t.g.regions().n);
    let gy0 = zone::graveyard(0);
    let tok = t.put(BEAR_CARD, 0, bf, CREATE_TOKEN);

    // Destroy moves the token to graveyard, then EXILE and MOVE to hand/battlefield do nothing.
    let r = t.run_ops(
        "DESTROY r0\nEXILE r0\nMOVE r0, #1, #0\nMOVE r0, #2, #0\nRET",
        &[tok.to_u32()],
    );
    let in_gy = ObjRef::from_u32(r[0]);
    let si = store::resolve(t.g.regions().slots, in_gy).expect("token in graveyard pre-SBA");
    assert_eq!(t.g.regions().slots[usize::from(si)].zone, gy0);

    // Direct `act` with Cause::Effect also drops it; Cause::Cease succeeds.
    let armed = gx_alloc::check::arm();
    let mut pcx = PullCx::new(&PROG, &mut *t.x);
    let move_ev = Event::zone_move(0, in_gy.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
    let acted = act::act::<Full, _, _>(
        &mut *t.g,
        &mut *t.d,
        &mut t.log,
        &mut pcx,
        &[move_ev],
        &[],
        &[],
    )
    .expect("act drop");
    assert!(matches!(acted, Acted::Done { emitted: 0, .. }));
    assert_eq!(t.g.regions().slots[usize::from(si)].zone, gy0);

    let cease_ev = Event::zone_move(
        0,
        in_gy.to_u32(),
        pack_dest(zone::NONE, Pos::Top),
        Cause::Cease,
    );
    let ceased = act::act::<Full, _, _>(
        &mut *t.g,
        &mut *t.d,
        &mut t.log,
        &mut pcx,
        &[cease_ev],
        &[],
        &[],
    )
    .expect("act cease");
    assert!(matches!(ceased, Acted::Done { emitted: 1, .. }));
    assert!(zone::bit(t.g.regions().free, usize::from(si)));
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn cr_111_12_token_copy_of_stale_object_creates_nothing() {
    let mut t = Rig::new();
    let bf = zone::battlefield(t.g.regions().n);
    let bear = t.put(BEAR_CARD, 0, bf, 0);
    // Exile moves the card, making `bear` stale (CR 400.7).
    t.run_ops("EXILE r0\nRET", &[bear.to_u32()]);
    let r = t.run_ops(
        "CREATE_TOKEN_COPY r1, r0, ctx.controller\nRET",
        &[bear.to_u32()],
    );
    assert_eq!(r[1], 0, "stale source leaves dst 0");
    assert_eq!(t.bf_tokens(), 0, "no token created from stale source");
}

#[test]
fn cr_111_13_resolving_permanent_spell_copy_is_not_created() {
    let mut t = Rig::new();
    let n = t.g.regions().n;
    let stack = zone::stack(n);
    let bf = zone::battlefield(n);
    // Put a creature spell on the stack and copy it with COPY_STACK_OBJECT.
    let spell = t.put(BEAR_CARD, 0, stack, 0);
    let r = t.run_ops(
        "COPY_STACK_OBJECT r1, r0, ctx.controller\nRET",
        &[spell.to_u32()],
    );
    let copy = ObjRef::from_u32(r[1]);
    assert_ne!(copy, ObjRef::NONE);

    // Put MAY_EXILE_ENTERING on the battlefield: it has two ReplDefs —
    // qual::NOT_CREATED (redirect to exile) and qual::CREATED (drop).
    // Probing the resolving permanent spell copy (`Cause::Resolve`) must match
    // ONLY qual::NOT_CREATED, never qual::CREATED (CR 111.13).
    t.put(stub::MAY_EXILE_ENTERING, 1, bf, 0);
    let armed = gx_alloc::check::arm();
    repl_index::refresh_only(&*t.g, &mut *t.d, &PROG, &mut *t.x).expect("pull repl");
    assert!(gx_core::replace::numbering_ok(&*t.g, &*t.d, &PROG));
    let idx = repl_index::read(&*t.d).expect("read repl");
    let ch = t.d.view();
    let resolve_ev = Event::zone_move(0, copy.to_u32(), pack_dest(bf, Pos::Top), Cause::Resolve);
    let cand = gx_core::replace::probe(
        &mut *t.g,
        &PROG,
        &idx,
        &ch,
        &resolve_ev,
        &repl_index::EMPTY,
        &[],
    );
    assert_eq!(repl_index::count(&cand), 1);
    let i = repl_index::first(&cand).expect("one match");
    assert_eq!(
        idx.entry(i).qualifier,
        qual::NOT_CREATED,
        "resolving spell copy must not match qual::CREATED"
    );

    // Contrast: CREATE_TOKEN (`Cause::Create`) matches ONLY qual::CREATED.
    let create_ev = Event::zone_move(
        0,
        u32::from(BEAR_CARD) << 16,
        pack_dest(bf, Pos::Top),
        Cause::Create,
    )
    .with_b(u32::from(BEAR_CARD))
    .with_flags(CREATE_TOKEN);
    let cand2 = gx_core::replace::probe(
        &mut *t.g,
        &PROG,
        &idx,
        &ch,
        &create_ev,
        &repl_index::EMPTY,
        &[],
    );
    assert_eq!(repl_index::count(&cand2), 1);
    let j = repl_index::first(&cand2).expect("one match");
    assert_eq!(idx.entry(j).qualifier, qual::CREATED);
    assert_eq!(armed.disarm(), 0);
}
