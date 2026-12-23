//! Unearth op, leave-battlefield exile redirect, end-step delayed trigger,
//! phasing interaction, and link-mark sweep (CR 702.84a, 603.7, 614.1a, 702.26b,
//! 400.7). Every engine call runs armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_core::act;
use gx_core::control::activate::{self, clear_turn_marks};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::{Context, Exec, ExecError, Routine, Work as ExecWork};
use gx_core::legal::{self, class, code};
use gx_core::marks::link::MODES_GAME;
use gx_core::replace;
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, next_batch};
use gx_state::facts;
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const BRUTE: u16 = 1;
const RELIC: u16 = 2;
const FILLER: u16 = 3;

const R_ONCE: u16 = 100;
const DECK: [u16; 20] = [FILLER; 20];

const LEG_ONCE: [Leg; 1] = [Leg {
    kind: leg::ONCE_PER_TURN,
    n: 1,
    filter: Filter::ANY,
}];

struct Book {
    gain1: [Op; 3],
}

impl Book {
    fn new() -> Self {
        let mut gain1 = [Op::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut gain1).unwrap();
        Self { gain1 }
    }

    fn by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        (routine == R_ONCE).then_some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops: &self.gain1,
                consts: &[],
                timing: Timing::Instant,
                routine,
                regs: 1,
                ..Spell::EMPTY
            },
            costs: &LEG_ONCE,
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let mut f = Face {
            name: u32::from(card),
            ..Face::default()
        };
        match card {
            BRUTE => {
                f.types = CREATURE;
                (f.power, f.toughness) = (3, 3);
            }
            RELIC => f.types = ARTIFACT,
            _ => {}
        }
        f
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        if face == 0 && card == RELIC && i == 0 {
            self.by_routine(R_ONCE)
        } else {
            None
        }
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        self.by_routine(routine)
    }
}

struct NoLog;
impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {}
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
    book: Book,
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(0x554E_4541_5254_4801));
        let decks: [&[u16]; 2] = [&DECK; 2];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn put(&mut self, seat: u8, z: u8, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap() as u16;
        let ev = Event::new(K::ZoneMove, 0)
            .with_a(u32::from(slot))
            .with_b(u32::from(card) | (u32::from(seat) << 24))
            .with_c(pack_dest(z, Pos::Top))
            .with_cause(Cause::Create as u8);
        emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut NoLog, &ev, &[]).unwrap()
    }

    fn step(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env)
            .unwrap()
        {
            Outcome::Decision(dec) => dec,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn apply_idx(&mut self, dec: &Decision, idx: u16) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match apply::<J, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut NoLog,
            &mut env,
            dec.tag,
            idx,
        )
        .unwrap()
        {
            Outcome::Decision(next) => next,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn code_of(&mut self, dec: &Decision, idx: u16) -> u32 {
        let posing = dec.frame;
        let kind = dec.kind;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            legal::nth(cx, f, kind, u32::from(idx)).unwrap()
        })
    }

    fn apply_code(&mut self, dec: &Decision, want: u32) -> Decision {
        let idx = (0..dec.count)
            .find(|&i| self.code_of(dec, i) == want)
            .unwrap_or_else(|| panic!("action {want:#x} not offered"));
        self.apply_idx(dec, idx)
    }

    fn pass_to(&mut self, mut dec: Decision, seat: u8, want_step: u8) -> Decision {
        for _ in 0..400 {
            let stack_empty = zone::segment(
                &self.g.order,
                &self.g.zones,
                &n4::ZONE_HEADER_IDX,
                zone::stack(4),
            )
            .is_empty();
            if dec.kind == DecisionKind::Priority
                && dec.seat == seat
                && self.g.turn_plan.active == seat
                && self.g.turn_plan.cursor == want_step
                && stack_empty
            {
                return dec;
            }
            dec = self.apply_idx(&dec, 0);
        }
        panic!("never reached seat {seat} step {want_step}");
    }

    fn pass_next_turn(&mut self, mut dec: Decision, seat: u8, want_step: u8) -> Decision {
        let t0 = self.g.turn_plan.turn_no;
        for _ in 0..800 {
            let stack_empty = zone::segment(
                &self.g.order,
                &self.g.zones,
                &n4::ZONE_HEADER_IDX,
                zone::stack(4),
            )
            .is_empty();
            if dec.kind == DecisionKind::Priority
                && dec.seat == seat
                && self.g.turn_plan.active == seat
                && self.g.turn_plan.cursor == want_step
                && self.g.turn_plan.turn_no > t0
                && stack_empty
            {
                return dec;
            }
            dec = self.apply_idx(&dec, 0);
        }
        panic!("never reached next turn seat {seat} step {want_step}");
    }

    fn run_ops(
        &mut self,
        controller: u8,
        regs: [u32; 8],
        dead: u8,
        ops: &[Op],
    ) -> Result<[u32; 8], ExecError> {
        let active = self.g.turn_plan.active;
        let mut ctx = Context::seats(controller, active);
        ctx.slots[gx_prog::op::Ctx::Source as usize] = 0;
        let mut staged = [Event::ZERO; 16];
        let mut payload = [0u16; 64];
        let mut ex = Exec::new(
            ctx,
            ExecWork {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&self.book, &mut *self.x),
            },
        );
        ex.regs.r = regs;
        ex.regs.dead = dead;
        let mut rng = StoreRng;
        ex.run::<J, _, _, _>(
            &mut *self.g,
            &mut *self.d,
            &mut NoLog,
            &mut rng,
            &Routine { ops, consts: &[] },
            100,
        )?;
        Ok(ex.regs.r)
    }

    fn unearth(&mut self, controller: u8, obj: ObjRef) {
        let mut ops = [Op::ZERO; 3];
        assemble("UNEARTH r0\nRET", &mut ops).unwrap();
        let mut regs = [0u32; 8];
        regs[0] = obj.to_u32();
        self.run_ops(controller, regs, 0, &ops).unwrap();
    }

    fn live_links(&mut self) -> Vec<(u32, u16, u16)> {
        let r = self.g.regions();
        let mut out = Vec::new();
        for (i, rec) in r.links.iter().enumerate() {
            let used = r
                .links_free
                .get(i / 32)
                .is_some_and(|w| w & (1 << (i % 32)) == 0);
            if used {
                out.push((rec.owner, rec.link, rec.value));
            }
        }
        out
    }

    /// Whether `obj`'s facts word holds the unearthed fact (D-ARCH1).
    fn unearthed(&mut self, obj: ObjRef) -> bool {
        self.g
            .regions()
            .facts
            .get(usize::from(obj.slot))
            .is_some_and(|&w| facts::get(w, facts::UNEARTHED) != 0)
    }

    fn live_delayed_count(&mut self) -> usize {
        let r = self.g.regions();
        (0..r.delayed.len())
            .filter(|&i| {
                r.delayed_free
                    .get(i / 32)
                    .is_some_and(|w| w & (1 << (i % 32)) == 0)
            })
            .count()
    }
}

/// Fast path: with no live link row, `none_used` short-circuits and a normal
/// battlefield departure goes straight to the graveyard with zero allocations.
#[test]
fn fast_path_no_live_links_skips_scan() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let gy0 = zone::graveyard(0);
    let obj = w.put(0, bf, BRUTE);

    let guard = gx_alloc::check::arm();
    let r = w.g.regions();
    assert!(
        gx_core::control::step::none_used(r.links_free, r.links.len()),
        "fast path precondition: no link rows live"
    );

    let destroy = Event::zone_move(0, obj.to_u32(), pack_dest(gy0, Pos::Top), Cause::Destroy);
    let mut pcx = PullCx::new(&w.book, &mut *w.x);
    let acted = act::act::<J, _, _>(
        &mut *w.g,
        &mut *w.d,
        &mut NoLog,
        &mut pcx,
        &[destroy],
        &[],
        &[],
    )
    .unwrap();
    match acted {
        act::Acted::Done {
            emitted, result, ..
        } => {
            assert_eq!(emitted, 1);
            assert_eq!(result, 0, "no replacement ran on the fast path");
        }
        act::Acted::Suspended { .. } => panic!("unexpected suspension"),
    }
    assert_eq!(w.g.slots[usize::from(obj.slot)].zone, gy0);
    drop(guard);
}

/// Two unearthed objects (and one ordinary permanent) departing in a single
/// event batch: both unearthed objects are redirected to exile while the
/// ordinary permanent goes to its owner's graveyard (CR 702.84a, 614.1a).
#[test]
fn two_unearthed_objects_in_one_batch_both_exiled() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let gy0 = zone::graveyard(0);
    let ex = zone::exile(4);
    let u1 = w.put(0, bf, BRUTE);
    let u2 = w.put(0, bf, BRUTE);
    let plain = w.put(0, bf, BRUTE);

    let guard = gx_alloc::check::arm();
    w.unearth(0, u1);
    w.unearth(0, u2);

    let batch = [
        Event::zone_move(0, u1.to_u32(), pack_dest(gy0, Pos::Top), Cause::Destroy),
        Event::zone_move(0, plain.to_u32(), pack_dest(gy0, Pos::Top), Cause::Destroy),
        Event::zone_move(
            0,
            u2.to_u32(),
            pack_dest(zone::hand(0), Pos::Top),
            Cause::Effect,
        ),
    ];
    let mut pcx = PullCx::new(&w.book, &mut *w.x);
    let acted =
        act::act::<J, _, _>(&mut *w.g, &mut *w.d, &mut NoLog, &mut pcx, &batch, &[], &[]).unwrap();
    match acted {
        act::Acted::Done {
            emitted, result, ..
        } => {
            assert_eq!(emitted, 3);
            assert_ne!(result & replace::result::MODIFIED, 0);
        }
        act::Acted::Suspended { .. } => panic!("unexpected suspension"),
    }
    assert_eq!(w.g.slots[usize::from(u1.slot)].zone, ex);
    assert_eq!(w.g.slots[usize::from(u2.slot)].zone, ex);
    assert_eq!(w.g.slots[usize::from(plain.slot)].zone, gy0);
    drop(guard);
}

/// CR 702.26b, 702.84a: a phased-out unearthed permanent at the end step is not
/// exiled by the delayed trigger (treated as though it does not exist), the
/// once-only delayed record is consumed, and the permanent keeps its unearthed
/// mark so leaving after phasing back in still exiles it.
#[test]
fn phased_out_unearthed_survives_end_step_and_stays_marked() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let gy0 = zone::graveyard(0);
    let ex = zone::exile(4);
    let obj = w.put(0, bf, BRUTE);

    let mut dec = w.step();
    dec = w.pass_to(dec, 0, gx_core::control::step::id::MAIN1);

    let guard = gx_alloc::check::arm();
    w.unearth(0, obj);
    assert_eq!(w.live_delayed_count(), 1);

    // Phase the unearthed creature out before the end step.
    let mut phase_ops = [Op::ZERO; 3];
    assemble("PHASE_OUT r0\nRET", &mut phase_ops).unwrap();
    let mut regs = [0u32; 8];
    regs[0] = obj.to_u32();
    w.run_ops(0, regs, 0, &phase_ops).unwrap();
    assert_ne!(
        w.g.slots[usize::from(obj.slot)].status & status::PHASED_OUT,
        0
    );

    // Advance past turn 1's end step to seat 1's main1: the delayed trigger
    // fired and resolved at turn 1's end step without exiling the phased-out
    // permanent.
    dec = w.pass_next_turn(dec, 1, gx_core::control::step::id::MAIN1);
    assert_eq!(
        w.live_delayed_count(),
        0,
        "once-only delayed trigger consumed"
    );
    assert_eq!(w.g.slots[usize::from(obj.slot)].zone, bf);
    assert_ne!(
        w.g.slots[usize::from(obj.slot)].status & status::PHASED_OUT,
        0
    );
    assert_eq!(
        w.g.slots[usize::from(obj.slot)].incarnation,
        obj.incarnation
    );

    // Advance to seat 0's next main1: the permanent phased back in during
    // seat 0's untap step and is STILL marked unearthed (its ObjRef stayed live
    // across turns, so nothing cleared the unearthed fact).
    let _dec = w.pass_next_turn(dec, 0, gx_core::control::step::id::MAIN1);
    assert_eq!(w.g.slots[usize::from(obj.slot)].zone, bf);
    assert_eq!(
        w.g.slots[usize::from(obj.slot)].status & status::PHASED_OUT,
        0
    );

    // Destroying it now still redirects to exile.
    let destroy = Event::zone_move(0, obj.to_u32(), pack_dest(gy0, Pos::Top), Cause::Destroy);
    let mut pcx = PullCx::new(&w.book, &mut *w.x);
    act::act::<J, _, _>(
        &mut *w.g,
        &mut *w.d,
        &mut NoLog,
        &mut pcx,
        &[destroy],
        &[],
        &[],
    )
    .unwrap();
    assert_eq!(w.g.slots[usize::from(obj.slot)].zone, ex);
    drop(guard);
}

/// Turn sweep reclaims a dead object-lifetime link row (whose owner `ObjRef`
/// no longer resolves, CR 400.7) while keeping a live once-each-turn
/// activation mark from the current turn; the unearthed fact (facts word, no
/// row) stays with its live object.
#[test]
fn turn_sweep_reclaims_dead_object_marks_and_keeps_live_once_mark() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let gy0 = zone::graveyard(0);
    let ex = zone::exile(4);
    let doomed = w.put(0, bf, BRUTE);
    let survivor = w.put(0, bf, BRUTE);
    let echo_dead = w.put(0, bf, BRUTE);
    let relic = w.put(0, bf, RELIC);

    let mut dec = w.step();
    dec = w.pass_to(dec, 0, gx_core::control::step::id::MAIN1);

    // Unearth `doomed` and `survivor`; mark `echo_dead` with an object link.
    w.unearth(0, doomed);
    w.unearth(0, survivor);
    let b = next_batch(&mut *w.g).unwrap();
    let echo_ev = Event::new(K::LinkSet, b)
        .with_a(echo_dead.to_u32())
        .with_b(u32::from(MODES_GAME));
    emit::<J, _, _>(&mut *w.g, &mut *w.d, &mut NoLog, &echo_ev, &[]).unwrap();

    // Exile `doomed` (redirected from destroy) and move `echo_dead` to graveyard.
    // The dead object's link row remains in `links` until the next sweep.
    {
        let guard = gx_alloc::check::arm();
        let batch = [
            Event::zone_move(0, doomed.to_u32(), pack_dest(gy0, Pos::Top), Cause::Destroy),
            Event::zone_move(
                0,
                echo_dead.to_u32(),
                pack_dest(gy0, Pos::Top),
                Cause::Destroy,
            ),
        ];
        let mut pcx = PullCx::new(&w.book, &mut *w.x);
        act::act::<J, _, _>(&mut *w.g, &mut *w.d, &mut NoLog, &mut pcx, &batch, &[], &[]).unwrap();
        assert_eq!(w.g.slots[usize::from(doomed.slot)].zone, ex);
        assert_eq!(w.g.slots[usize::from(echo_dead.slot)].zone, gy0);
        drop(guard);
    }
    assert_eq!(w.live_links().len(), 1, "dead row stays until sweep");
    assert!(w.unearthed(survivor));

    // Activate `relic`'s once-each-turn ability on turn 1 so a live current-turn
    // activation mark (`ACT_LIMIT_BIT | R_ONCE`, value = turn_no) exists.
    dec = w.apply_code(
        &dec,
        code(class::ACTIVATE, activate::operand(relic.slot, 0)),
    );
    dec = w.apply_code(&dec, code(class::PASS, 0));
    dec = w.apply_code(&dec, code(class::PASS, 0));
    assert_eq!(w.live_links().len(), 2);

    // Run the turn sweep while still on turn 1: the dead object's row is
    // freed, while `relic`'s live once-each-turn mark from this turn stays
    // untouched.
    {
        let guard = gx_alloc::check::arm();
        w.with(clear_turn_marks).unwrap();
        drop(guard);
    }
    let after_same_turn = w.live_links();
    assert_eq!(after_same_turn.len(), 1);
    assert!(w.unearthed(survivor), "live unearthed fact kept");
    assert!(
        after_same_turn
            .iter()
            .any(|&(o, l, _)| o == relic.to_u32() && l >= 0x8000),
        "live current-turn once-each-turn mark kept"
    );

    // Phase `survivor` out so the end-step trigger does not exile it, then
    // advance to turn 2: turn 2's sweep frees turn 1's once-each-turn mark
    // while `survivor` keeps its unearthed fact.
    let mut phase_ops = [Op::ZERO; 3];
    assemble("PHASE_OUT r0\nRET", &mut phase_ops).unwrap();
    let mut regs = [0u32; 8];
    regs[0] = survivor.to_u32();
    w.run_ops(0, regs, 0, &phase_ops).unwrap();

    let _dec = w.pass_next_turn(dec, 1, gx_core::control::step::id::MAIN1);
    let after_next_turn = w.live_links();
    assert!(after_next_turn.is_empty());
    assert!(w.unearthed(survivor));
}

/// `UNEARTH` ignores a dead register, a stale ObjRef, or a non-battlefield
/// card; `MOVE r0, #2, #0; UNEARTH r0` follows the new battlefield incarnation
/// left in `r0` (`exec/follow.rs`, CR 400.7) and marks the returned permanent.
#[test]
fn unearth_ignores_dead_and_non_battlefield_and_follows_move_register() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let gy0 = zone::graveyard(0);
    let ex = zone::exile(4);
    let in_gy = w.put(0, gy0, BRUTE);

    let mut unearth_ops = [Op::ZERO; 3];
    assemble("UNEARTH r0\nRET", &mut unearth_ops).unwrap();
    let mut move_unearth_ops = [Op::ZERO; 4];
    assemble("MOVE r0, #2, #0\nUNEARTH r0\nRET", &mut move_unearth_ops).unwrap();

    // Dead register: no-op.
    {
        let guard = gx_alloc::check::arm();
        let mut regs = [0u32; 8];
        regs[0] = in_gy.to_u32();
        w.run_ops(0, regs, 1, &unearth_ops).unwrap();
        // Non-battlefield operand (in graveyard): no-op.
        w.run_ops(0, regs, 0, &unearth_ops).unwrap();
        // Stale ObjRef: no-op.
        regs[0] = ObjRef {
            slot: in_gy.slot,
            incarnation: in_gy.incarnation + 5,
        }
        .to_u32();
        w.run_ops(0, regs, 0, &unearth_ops).unwrap();
        drop(guard);
    }
    assert!(w.live_links().is_empty());
    assert_eq!(w.live_delayed_count(), 0);

    // `MOVE r0, battlefield; UNEARTH r0`: `MOVE` updates `r0` to the new
    // battlefield incarnation and `UNEARTH` marks that permanent.
    let returned = {
        let guard = gx_alloc::check::arm();
        let mut regs = [0u32; 8];
        regs[0] = in_gy.to_u32();
        let out = w.run_ops(0, regs, 0, &move_unearth_ops).unwrap();
        drop(guard);
        ObjRef::from_u32(out[0])
    };
    assert_ne!(returned.incarnation, in_gy.incarnation);
    assert_eq!(w.g.slots[usize::from(returned.slot)].zone, bf);
    assert!(w.unearthed(returned));
    assert!(
        w.live_links().is_empty(),
        "the mark is a fact, not a link row"
    );
    assert_eq!(w.live_delayed_count(), 1);

    // Destroying the returned permanent exiles it instead.
    let guard = gx_alloc::check::arm();
    let destroy = Event::zone_move(
        0,
        returned.to_u32(),
        pack_dest(gy0, Pos::Top),
        Cause::Destroy,
    );
    let mut pcx = PullCx::new(&w.book, &mut *w.x);
    act::act::<J, _, _>(
        &mut *w.g,
        &mut *w.d,
        &mut NoLog,
        &mut pcx,
        &[destroy],
        &[],
        &[],
    )
    .unwrap();
    assert_eq!(w.g.slots[usize::from(returned.slot)].zone, ex);
    drop(guard);
}
