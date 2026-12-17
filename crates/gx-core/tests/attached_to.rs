//! Engine evaluation of live `ObjRef::AttachedToSource` (CR 301.5, 303.4,
//! 400.7): trigger subject filters (`atom::ATTACHED`, damage `SRC_ATTACHED`),
//! routine `GET` (`prop::ATTACHED`, live-only with dead propagation and no LKI
//! fallback), target legality, `COUNT`, and intervening-if `cond::ATTACHED`.
//! Every run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_core::act::act;
use gx_core::control::{Ctx, Env, StoreRng};
use gx_core::exec::{Context, Exec, Routine, Work as ExecWork};
use gx_core::target;
use gx_prog::filter::{Atom, Clause, Filter, MAX_WORDS, atom, cmp, prop, sig};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx as OpCtx, assemble};
use gx_prog::spell::{Cond, On, Spell, Target, Trigger, cond, seat, this};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{self, ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::{PullCx, Work};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

const CARD_CREATURE: u16 = 1;
const CARD_ATTACH: u16 = 2;
const TRIG_ROUTINE: u16 = 42;

struct NullLog;
impl FullLog for NullLog {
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

struct Prog {
    trig: Option<Trigger<'static>>,
    cond: Cond,
}

impl Prog {
    fn with_trigger(on: On, seat_bits: u8, filter: Filter, cond: Cond) -> Self {
        Self {
            trig: Some(Trigger {
                on,
                seat: seat_bits,
                this: this::ANY,
                filter,
                effect: Spell {
                    routine: TRIG_ROUTINE,
                    ..Spell::EMPTY
                },
            }),
            cond,
        }
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        if card == CARD_CREATURE {
            Face {
                types: types::CREATURE,
                power: 2,
                toughness: 2,
                ..Face::default()
            }
        } else {
            Face {
                types: types::ENCHANTMENT,
                ..Face::default()
            }
        }
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn features(&self) -> Features {
        Features {
            triggers: self.trig.is_some(),
            ..Features::NONE
        }
    }
    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        (card == CARD_ATTACH && i == 0).then_some(self.trig?)
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        (routine == TRIG_ROUTINE).then_some(self.trig?)
    }
    fn trigger_cond(&self, routine: u16) -> Cond {
        if routine == TRIG_ROUTINE {
            self.cond
        } else {
            Cond::NONE
        }
    }
}

fn filter_attached(c: u8) -> Filter {
    let mut f = Filter::ANY;
    f.clauses[0] = Clause::default();
    f.n = 1;
    f.atoms[0] = Atom {
        kind: atom::ATTACHED,
        cmp: c,
        value: 1,
        clauses: 1,
    };
    f.atoms_n = 1;
    f.with_reads()
}

fn setup_battlefield() -> (Box<St>, Box<Dv>, Box<Scratch>, ObjRef, ObjRef, ObjRef) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let scratch = Box::new(Scratch::ZERO);
    let mut log = NullLog;
    let setup = Event::new(K::GameSetup, 1)
        .with_c(2)
        .with_b(20)
        .with_seat(0);
    emit::<J, _, _>(&mut *g, &mut *d, &mut log, &setup, &[]).unwrap();

    let bf = zone::battlefield(4);
    let place =
        |g: &mut St, d: &mut Dv, log: &mut NullLog, slot: u16, owner: u8, card: u16| -> ObjRef {
            {
                let mut r = g.regions();
                r.slots[usize::from(slot)].card = card;
                r.slots[usize::from(slot)].set_owner(owner);
                r.slots[usize::from(slot)].set_controller(owner);
                r.slots[usize::from(slot)].incarnation = 1;
                r.parts()
                    .move_slot(slot, zone::NONE, zone::hand(usize::from(owner)), Pos::Top)
                    .unwrap();
            }
            let in_hand = ObjRef {
                slot,
                incarnation: g.regions().slots[usize::from(slot)].incarnation,
            };
            let enter = Event::new(K::ZoneMove, 1)
                .with_a(in_hand.to_u32())
                .with_c(pack_dest(bf, Pos::Top))
                .with_cause(Cause::Effect as u8);
            emit::<J, _, _>(g, d, log, &enter, &[]).unwrap();
            ObjRef {
                slot,
                incarnation: g.regions().slots[usize::from(slot)].incarnation,
            }
        };
    let host = place(&mut g, &mut d, &mut log, 0, 1, CARD_CREATURE);
    let other = place(&mut g, &mut d, &mut log, 1, 1, CARD_CREATURE);
    let attach = place(&mut g, &mut d, &mut log, 2, 0, CARD_ATTACH);
    let ev = Event::new(K::Attach, 2)
        .with_a(attach.to_u32())
        .with_b(host.to_u32());
    emit::<J, _, _>(&mut *g, &mut *d, &mut log, &ev, &[]).unwrap();
    (g, d, scratch, host, other, attach)
}

fn pending_count(g: &mut St) -> usize {
    let r = g.regions();
    r.pending
        .iter()
        .enumerate()
        .filter(|(i, _)| r.pending_free[i / 32] & (1 << (i % 32)) == 0)
        .count()
}

fn run_act(g: &mut St, d: &mut Dv, scratch: &mut Scratch, prog: &Prog, rows: &[Event]) {
    let mut log = NullLog;
    let mut pcx = PullCx {
        prog,
        work: Work::work(scratch),
    };
    act::<J, _, _>(g, d, &mut log, &mut pcx, rows, &[], &[]).unwrap();
}

#[test]
fn trigger_subject_filter_fires_only_for_live_attached_host() {
    let (mut g, mut d, mut scratch, host, other, _attach) = setup_battlefield();
    let prog = Prog::with_trigger(On::Die, seat::ANY, filter_attached(cmp::EQ), Cond::NONE);

    let armed = gx_alloc::check::arm();
    let gy1 = zone::graveyard(1);

    // Dying non-attached creature does not trigger.
    let kill_other = Event::new(K::ZoneMove, 3)
        .with_a(other.to_u32())
        .with_c(pack_dest(gy1, Pos::Top))
        .with_cause(Cause::Destroy as u8);
    run_act(&mut g, &mut d, &mut scratch, &prog, &[kill_other]);
    assert_eq!(pending_count(&mut g), 0);

    // Dying attached host DOES trigger (Phase 2 look-back sees live link).
    let kill_host = Event::new(K::ZoneMove, 4)
        .with_a(host.to_u32())
        .with_c(pack_dest(gy1, Pos::Top))
        .with_cause(Cause::Destroy as u8);
    run_act(&mut g, &mut d, &mut scratch, &prog, &[kill_host]);
    assert_eq!(pending_count(&mut g), 1);
    assert_eq!(armed.disarm(), 0);

    // After UNATTACH, dying former host does NOT trigger.
    let (mut g, mut d, mut scratch, host, _, attach) = setup_battlefield();
    let mut log = NullLog;
    let armed = gx_alloc::check::arm();
    let unattach = Event::new(K::Unattach, 3).with_a(attach.to_u32());
    emit::<J, _, _>(&mut *g, &mut *d, &mut log, &unattach, &[]).unwrap();
    let kill_former = Event::new(K::ZoneMove, 4)
        .with_a(host.to_u32())
        .with_c(pack_dest(gy1, Pos::Top))
        .with_cause(Cause::Destroy as u8);
    run_act(&mut g, &mut d, &mut scratch, &prog, &[kill_former]);
    assert_eq!(pending_count(&mut g), 0);
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn damage_trigger_with_attached_source_and_creature_recipient() {
    use gx_compile::dmgtrig::bits;
    let (mut g, mut d, mut scratch, host, other, attach) = setup_battlefield();
    let mut creature_f = Filter::ANY;
    creature_f.clauses[0] = Clause {
        mask: u128::from(types::CREATURE) << sig::TYPES,
        want: u128::from(types::CREATURE) << sig::TYPES,
        patch: 0,
    };
    creature_f.n = 1;
    let prog = Prog::with_trigger(
        On::Damage,
        bits::OBJECT | bits::COMBAT | bits::ON_RECIPIENT | bits::SRC_ATTACHED,
        creature_f.with_reads(),
        Cond::NONE,
    );
    let mut log = NullLog;

    let armed = gx_alloc::check::arm();
    // Non-attached creature deals combat damage to creature -> 0 triggers.
    let dmg_other = Event::new(K::DamageDealt, 3)
        .with_a(other.to_u32())
        .with_b(host.to_u32())
        .with_c(2)
        .with_flags(1);
    run_act(&mut g, &mut d, &mut scratch, &prog, &[dmg_other]);
    assert_eq!(pending_count(&mut g), 0);

    // Attached creature deals combat damage to a creature -> 1 trigger.
    let dmg_attached = Event::new(K::DamageDealt, 4)
        .with_a(host.to_u32())
        .with_b(other.to_u32())
        .with_c(2)
        .with_flags(1);
    run_act(&mut g, &mut d, &mut scratch, &prog, &[dmg_attached]);
    assert_eq!(pending_count(&mut g), 1);

    // After UNATTACH, former host dealing combat damage to creature -> still 1 (no new trigger).
    let unattach = Event::new(K::Unattach, 5).with_a(attach.to_u32());
    emit::<J, _, _>(&mut *g, &mut *d, &mut log, &unattach, &[]).unwrap();
    let dmg_after = Event::new(K::DamageDealt, 6)
        .with_a(host.to_u32())
        .with_b(other.to_u32())
        .with_c(2)
        .with_flags(1);
    run_act(&mut g, &mut d, &mut scratch, &prog, &[dmg_after]);
    assert_eq!(pending_count(&mut g), 1);
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn get_attached_reads_live_host_and_leaves_dst_dead_with_no_lki_fallback() {
    let text = format!(
        "GET r0, ctx.self, #{}\nGET r1, r0, #{}\nGAIN_LIFE r1, #3\nDESTROY r0\nRET",
        prop::ATTACHED,
        prop::CONTROLLER,
    );
    let mut ops = [Op::ZERO; 8];
    let n = assemble(&text, &mut ops).unwrap() + 1;
    let routine = Routine {
        ops: &ops[..n],
        consts: &[],
    };
    let prog = Prog {
        trig: None,
        cond: Cond::NONE,
    };

    // 1. Live and attached: r0 = host, r1 = seat 1 (host's controller), seat 1 gains 3 life, host destroyed.
    let (mut g, mut d, mut scratch, host, _, attach) = setup_battlefield();
    let mut log = NullLog;
    let mut rng = StoreRng;
    let mut srng = StoreRng;

    let armed = gx_alloc::check::arm();
    let mut ctx = Context::seats(0, 0);
    ctx.slots[OpCtx::Source as usize] = attach.to_u32();
    let mut env = Env::new(&mut srng, &prog, &mut *scratch);
    let mut ex = Exec::new(ctx, ExecWork::from_env(&mut env));
    ex.run::<J, _, _, _>(&mut *g, &mut *d, &mut log, &mut rng, &routine, 64)
        .unwrap();
    assert_eq!(ex.regs.dead, 0);
    assert_eq!(ObjRef::from_u32(ex.regs.r[0]).slot, host.slot);
    assert_eq!(ex.regs.r[1], 1);
    assert_eq!(g.regions().seats[0].life, 20);
    assert_eq!(g.regions().seats[1].life, 23);
    assert!(store::resolve(g.regions().slots, host).is_none());
    assert_eq!(
        g.regions().slots[usize::from(host.slot)].zone,
        zone::graveyard(1)
    );
    assert_eq!(armed.disarm(), 0);

    // 2. Unattached: GET #ATTACHED leaves r0 dead, chained GET #CONTROLLER leaves r1 dead,
    // neither player gains life and host is untouched.
    let (mut g, mut d, mut scratch, host, _, attach) = setup_battlefield();
    let unattach = Event::new(K::Unattach, 3).with_a(attach.to_u32());
    emit::<J, _, _>(&mut *g, &mut *d, &mut log, &unattach, &[]).unwrap();
    let armed = gx_alloc::check::arm();
    let mut ctx = Context::seats(0, 0);
    ctx.slots[OpCtx::Source as usize] = attach.to_u32();
    let mut env = Env::new(&mut srng, &prog, &mut *scratch);
    let mut ex = Exec::new(ctx, ExecWork::from_env(&mut env));
    ex.run::<J, _, _, _>(&mut *g, &mut *d, &mut log, &mut rng, &routine, 64)
        .unwrap();
    assert_eq!(ex.regs.dead & 0b11, 0b11);
    assert_eq!(g.regions().seats[0].life, 20);
    assert_eq!(g.regions().seats[1].life, 20);
    assert!(store::resolve(g.regions().slots, host).is_some());
    assert_eq!(armed.disarm(), 0);

    // 3. Source departed to graveyard (CR 400.7, no LKI fallback): r0 and r1 both dead,
    // no life gained and host untouched.
    let (mut g, mut d, mut scratch, host, _, attach) = setup_battlefield();
    let move_src = Event::new(K::ZoneMove, 3)
        .with_a(attach.to_u32())
        .with_c(pack_dest(zone::graveyard(0), Pos::Top))
        .with_cause(Cause::Destroy as u8);
    emit::<J, _, _>(&mut *g, &mut *d, &mut log, &move_src, &[]).unwrap();
    let armed = gx_alloc::check::arm();
    let mut ctx = Context::seats(0, 0);
    ctx.slots[OpCtx::Source as usize] = attach.to_u32();
    let mut env = Env::new(&mut srng, &prog, &mut *scratch);
    let mut ex = Exec::new(ctx, ExecWork::from_env(&mut env));
    ex.run::<J, _, _, _>(&mut *g, &mut *d, &mut log, &mut rng, &routine, 64)
        .unwrap();
    assert_eq!(ex.regs.dead & 0b11, 0b11);
    assert_eq!(g.regions().seats[0].life, 20);
    assert_eq!(g.regions().seats[1].life, 20);
    assert!(store::resolve(g.regions().slots, host).is_some());
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn target_filter_and_count_exclude_attached_host_only_while_attached() {
    let (mut g, mut d, mut scratch, host, other, attach) = setup_battlefield();
    let prog = Prog {
        trig: None,
        cond: Cond::NONE,
    };
    let mut f_ne = filter_attached(cmp::NE);
    f_ne.clauses[0] = Clause {
        mask: u128::from(types::CREATURE) << sig::TYPES,
        want: u128::from(types::CREATURE) << sig::TYPES,
        patch: 0,
    };
    let f_ne = f_ne.with_reads();
    let spec = Target {
        zones: 1 << gx_core::exec::zone_code::BATTLEFIELD,
        types: types::CREATURE,
        players: false,
        filter: f_ne,
        gift_only: false,
        kicked_only: false,
        unkicked_only: false,
    };

    let mut consts = [0u32; MAX_WORDS];
    let _ = f_ne.encode(&mut consts);
    let mut ops = [Op::ZERO; 4];
    let n = assemble("COUNT r0, #0\nRET", &mut ops).unwrap() + 1;
    let routine = Routine {
        ops: &ops[..n],
        consts: &consts,
    };

    let mut log = NullLog;
    let mut srng = StoreRng;
    let mut xr = StoreRng;

    let armed = gx_alloc::check::arm();
    // While attached: host is NOT a legal target, other IS.
    {
        let mut env = Env::new(&mut srng, &prog, &mut *scratch);
        let mut cx = Ctx::<J, _, _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
        assert!(!target::legal(&mut cx, &spec, host.to_u32(), (0, attach.to_u32()), 0).unwrap());
        assert!(target::legal(&mut cx, &spec, other.to_u32(), (0, attach.to_u32()), 0).unwrap());
    }
    // COUNT of creatures other than attached host = 1.
    let mut ctx = Context::seats(0, 0);
    ctx.slots[OpCtx::Source as usize] = attach.to_u32();
    {
        let mut env = Env::new(&mut srng, &prog, &mut *scratch);
        let mut ex = Exec::new(ctx, ExecWork::from_env(&mut env));
        ex.run::<J, _, _, _>(&mut *g, &mut *d, &mut log, &mut xr, &routine, 64)
            .unwrap();
        assert_eq!(ex.regs.r[0], 1);
    }

    // After UNATTACH: former host IS legal and COUNT becomes 2.
    let unattach = Event::new(K::Unattach, 3).with_a(attach.to_u32());
    emit::<J, _, _>(&mut *g, &mut *d, &mut log, &unattach, &[]).unwrap();
    {
        let mut env = Env::new(&mut srng, &prog, &mut *scratch);
        let mut cx = Ctx::<J, _, _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
        assert!(target::legal(&mut cx, &spec, host.to_u32(), (0, attach.to_u32()), 0).unwrap());
    }
    {
        let mut env = Env::new(&mut srng, &prog, &mut *scratch);
        let mut ex = Exec::new(ctx, ExecWork::from_env(&mut env));
        ex.run::<J, _, _, _>(&mut *g, &mut *d, &mut log, &mut xr, &routine, 64)
            .unwrap();
        assert_eq!(ex.regs.r[0], 2);
    }
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn intervening_if_cond_attached_checks_live_host() {
    let (mut g, mut d, mut scratch, host, _, attach) = setup_battlefield();
    // The three draws below each take a card (CR 121.4: an empty library
    // draws none, and nothing triggers).
    for slot in 10..13u16 {
        let mut r = g.regions();
        r.slots[usize::from(slot)].set_owner(0);
        r.slots[usize::from(slot)].incarnation = 1;
        r.parts()
            .move_slot(slot, zone::NONE, zone::library(0), Pos::Top)
            .unwrap();
    }
    let mut tapped_f = Filter::ANY;
    let bit = 1u128 << (sig::STATUS + gx_prog::filter::status::TAPPED);
    tapped_f.clauses[0] = Clause {
        mask: bit,
        want: bit,
        patch: 0,
    };
    tapped_f.n = 1;
    let prog = Prog::with_trigger(
        On::Draw,
        seat::YOU,
        Filter::ANY,
        Cond {
            kind: cond::ATTACHED,
            filter: tapped_f.with_reads(),
            cmp: 0,
            value: 0,
        },
    );
    let mut log = NullLog;

    let armed = gx_alloc::check::arm();
    // Host is untapped -> draw does not trigger.
    let draw1 = Event::new(K::Draw, 3).with_seat(0);
    run_act(&mut g, &mut d, &mut scratch, &prog, &[draw1]);
    assert_eq!(pending_count(&mut g), 0);

    // Tap host -> draw triggers.
    let tap = Event::new(K::Tap, 4).with_a(host.to_u32());
    emit::<J, _, _>(&mut *g, &mut *d, &mut log, &tap, &[]).unwrap();
    let draw2 = Event::new(K::Draw, 5).with_seat(0);
    run_act(&mut g, &mut d, &mut scratch, &prog, &[draw2]);
    assert_eq!(pending_count(&mut g), 1);

    // Unattach -> draw does not trigger even though former host is still tapped.
    let unattach = Event::new(K::Unattach, 6).with_a(attach.to_u32());
    emit::<J, _, _>(&mut *g, &mut *d, &mut log, &unattach, &[]).unwrap();
    let draw3 = Event::new(K::Draw, 7).with_seat(0);
    run_act(&mut g, &mut d, &mut scratch, &prog, &[draw3]);
    assert_eq!(pending_count(&mut g), 1);
    assert_eq!(armed.disarm(), 0);
}

/// CR 603.4: a compiled intervening-if `Not(Is(AttachedToSource, Tapped))`
/// runs its effect while attached to an untapped creature, skips it while
/// attached to a tapped creature, and returns before its effect once
/// unattached.
#[test]
fn negated_attached_condition_fails_once_unattached() {
    use gx_compile::filter::Subtypes;
    use gx_compile::routine;
    use gx_ir::effect::{Body, Effect};
    use gx_ir::filter::{Filter as IrFilter, ObjRef as IrObjRef, PlayerRef, PlayerSet};
    use gx_ir::flow::Cond as IrCond;
    use gx_ir::value::Value;

    let body = Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Intervening(IrCond::Not(Box::new(IrCond::Is(
                IrObjRef::AttachedToSource,
                IrFilter::Tapped,
            )))),
            Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(3)),
        ],
        ..Default::default()
    };
    let compiled = routine::compile(&body, &Subtypes::default()).expect("routine compiles");
    assert!(compiled.adds.is_empty());
    let routine = Routine {
        ops: &compiled.ops,
        consts: &compiled.words,
    };
    let prog = Prog {
        trig: None,
        cond: Cond::NONE,
    };

    // 1. Attached to an untapped creature: condition holds and controller gains 3 life.
    let (mut g, mut d, mut scratch, _host, _, attach) = setup_battlefield();
    let mut log = NullLog;
    let mut rng = StoreRng;
    let mut srng = StoreRng;
    let armed = gx_alloc::check::arm();
    let mut ctx = Context::seats(0, 0);
    ctx.slots[OpCtx::Source as usize] = attach.to_u32();
    let mut env = Env::new(&mut srng, &prog, &mut *scratch);
    let mut ex = Exec::new(ctx, ExecWork::from_env(&mut env));
    ex.run::<J, _, _, _>(&mut *g, &mut *d, &mut log, &mut rng, &routine, 64)
        .unwrap();
    assert_eq!(g.regions().seats[0].life, 23);
    assert_eq!(armed.disarm(), 0);

    // 2. Attached to a tapped creature: condition fails and routine returns before gaining life.
    let (mut g, mut d, mut scratch, host, _, attach) = setup_battlefield();
    let tap = Event::new(K::Tap, 3).with_a(host.to_u32());
    emit::<J, _, _>(&mut *g, &mut *d, &mut log, &tap, &[]).unwrap();
    let armed = gx_alloc::check::arm();
    let mut ctx = Context::seats(0, 0);
    ctx.slots[OpCtx::Source as usize] = attach.to_u32();
    let mut env = Env::new(&mut srng, &prog, &mut *scratch);
    let mut ex = Exec::new(ctx, ExecWork::from_env(&mut env));
    ex.run::<J, _, _, _>(&mut *g, &mut *d, &mut log, &mut rng, &routine, 64)
        .unwrap();
    assert_eq!(g.regions().seats[0].life, 20);
    assert_eq!(armed.disarm(), 0);

    // 3. Unattached: condition fails (CR 603.4) and routine returns before gaining life.
    let (mut g, mut d, mut scratch, _host, _, attach) = setup_battlefield();
    let unattach = Event::new(K::Unattach, 3).with_a(attach.to_u32());
    emit::<J, _, _>(&mut *g, &mut *d, &mut log, &unattach, &[]).unwrap();
    let armed = gx_alloc::check::arm();
    let mut ctx = Context::seats(0, 0);
    ctx.slots[OpCtx::Source as usize] = attach.to_u32();
    let mut env = Env::new(&mut srng, &prog, &mut *scratch);
    let mut ex = Exec::new(ctx, ExecWork::from_env(&mut env));
    ex.run::<J, _, _, _>(&mut *g, &mut *d, &mut log, &mut rng, &routine, 64)
        .unwrap();
    assert_eq!(g.regions().seats[0].life, 20);
    assert_eq!(armed.disarm(), 0);
}
