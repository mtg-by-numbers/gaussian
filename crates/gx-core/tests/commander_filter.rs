//! Engine evaluation of a filter's commander atom (`atom::COMMANDER`, CR
//! 903.3): target legality, a trigger's subject filter and `COUNT` all read
//! the slot's commander marker, and a token or a copy never passes it
//! (CR 903.3a, 707.2). Every run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_core::act::act;
use gx_core::control::{Ctx, Env, StoreRng};
use gx_core::exec::{Context, Exec, Routine, Work as ExecWork};
use gx_core::target;
use gx_prog::filter::{Atom, Clause, Filter, MAX_WORDS, atom, cmp, sig};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx as OpCtx, assemble};
use gx_prog::spell::{Cond, On, Spell, Target, Trigger, seat, this};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::{PullCx, Work};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

const CARD_CREATURE: u16 = 1;
/// The permanent that carries the trigger (an enchantment, CR 603.1).
const CARD_WATCHER: u16 = 2;
const TRIG_ROUTINE: u16 = 42;
/// The commander index a slot's marker names (0, `cmdr & 3 == 1`).
const CMDR_MARK: u8 = 1;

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
}

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        if card == CARD_WATCHER {
            Face {
                types: types::ENCHANTMENT,
                ..Face::default()
            }
        } else {
            Face {
                types: types::CREATURE,
                power: 2,
                toughness: 2,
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
        (card == CARD_WATCHER && i == 0).then_some(self.trig?)
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        (routine == TRIG_ROUTINE).then_some(self.trig?)
    }
    fn trigger_cond(&self, _: u16) -> Cond {
        Cond::NONE
    }
}

/// A creature filter holding one [`atom::COMMANDER`] atom (CR 903.3).
fn filter_commander() -> Filter {
    let mut f = Filter::ANY;
    let mask = u128::from(types::CREATURE) << sig::TYPES;
    f.clauses[0] = Clause {
        mask,
        want: mask,
        patch: 0,
    };
    f.n = 1;
    f.atoms[0] = Atom {
        kind: atom::COMMANDER,
        cmp: cmp::EQ,
        value: 1,
        clauses: 1,
    };
    f.atoms_n = 1;
    f.with_reads()
}

/// Five slots: the commander, a plain creature of the same seat, a third
/// creature marked a commander but a token, a fourth landed as a copy, and
/// the enchantment whose trigger the subject test reads.
/// Returns (store, derived, scratch, commander, other, token, copy).
#[allow(clippy::type_complexity)]
fn setup_battlefield() -> (
    Box<St>,
    Box<Dv>,
    Box<Scratch>,
    ObjRef,
    ObjRef,
    ObjRef,
    ObjRef,
) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let scratch = Box::new(Scratch::ZERO);
    let mut log = NullLog;
    let setup = Event::new(K::GameSetup, 1)
        .with_c(4)
        .with_b(20)
        .with_seat(0);
    emit::<J, _, _>(&mut *g, &mut *d, &mut log, &setup, &[]).unwrap();

    let bf = zone::battlefield(4);
    let mut place = |slot: u16, owner: u8, mark: u8, st: u16| -> ObjRef {
        {
            let mut r = g.regions();
            r.slots[usize::from(slot)].card = if slot == 4 {
                CARD_WATCHER
            } else {
                CARD_CREATURE
            };
            r.slots[usize::from(slot)].set_owner(owner);
            r.slots[usize::from(slot)].set_controller(owner);
            r.slots[usize::from(slot)].incarnation = 1;
            r.slots[usize::from(slot)].cmdr = mark;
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
        emit::<J, _, _>(&mut *g, &mut *d, &mut log, &enter, &[]).unwrap();
        if st != 0 {
            g.regions().slots[usize::from(slot)].status |= st;
        }
        ObjRef {
            slot,
            incarnation: g.regions().slots[usize::from(slot)].incarnation,
        }
    };
    // The marker travels with the card through the zone change (D20).
    let commander = place(0, 0, CMDR_MARK, 0);
    let other = place(1, 0, 0, 0);
    let token = place(2, 0, CMDR_MARK, status::TOKEN);
    let copy = place(3, 0, CMDR_MARK, status::COPY);
    let _watcher = place(4, 0, 0, 0);
    (g, d, scratch, commander, other, token, copy)
}

fn pending_count(g: &mut St) -> usize {
    let r = g.regions();
    r.pending
        .iter()
        .enumerate()
        .filter(|(i, _)| r.pending_free[i / 32] & (1 << (i % 32)) == 0)
        .count()
}

fn run_act(g: &mut St, d: &mut Dv, scratch: &mut Scratch, prog: &Prog, rows: &[Event]) -> usize {
    let mut log = NullLog;
    let mut pcx = PullCx {
        prog,
        work: Work::work(scratch),
    };
    act::<J, _, _>(g, d, &mut log, &mut pcx, rows, &[], &[]).unwrap();
    pending_count(g)
}

#[test]
fn target_filter_takes_the_commander_and_no_other_creature() {
    let (mut g, mut d, mut scratch, commander, other, token, copy) = setup_battlefield();
    let prog = Prog { trig: None };
    let f = filter_commander();
    let spec = Target {
        zones: 1 << gx_core::exec::zone_code::BATTLEFIELD,
        types: types::CREATURE,
        players: false,
        filter: f,
        gift_only: false,
        kicked_only: false,
        unkicked_only: false,
    };

    let armed = gx_alloc::check::arm();
    let mut log = NullLog;
    let mut srng = StoreRng;
    let mut env = Env::new(&mut srng, &prog, &mut *scratch);
    let mut cx = Ctx::<J, _, _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
    // CR 903.3: the designated creature is the target; a plain creature of
    // the same seat, a token and a copy never are (903.3a, 707.2).
    for (obj, want) in [
        (commander, true),
        (other, false),
        (token, false),
        (copy, false),
    ] {
        assert_eq!(
            target::legal(&mut cx, &spec, obj.to_u32(), (0, 0), 0).unwrap(),
            want,
            "slot {}",
            obj.slot
        );
    }
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn trigger_subject_filter_fires_only_for_the_commander() {
    let (mut g, mut d, mut scratch, commander, other, _token, _copy) = setup_battlefield();
    let prog = Prog {
        trig: Some(Trigger {
            on: On::Die,
            seat: seat::ANY,
            this: this::ANY,
            filter: filter_commander(),
            effect: Spell {
                routine: TRIG_ROUTINE,
                ..Spell::EMPTY
            },
        }),
    };
    let gy = zone::graveyard(0);
    let die = |obj: ObjRef, id: u16| {
        Event::new(K::ZoneMove, id)
            .with_a(obj.to_u32())
            .with_c(pack_dest(gy, Pos::Top))
            .with_cause(Cause::Destroy as u8)
    };

    let armed = gx_alloc::check::arm();
    // A plain creature dying is not the subject; the commander dying is.
    assert_eq!(
        run_act(&mut g, &mut d, &mut scratch, &prog, &[die(other, 2)]),
        0
    );
    assert_eq!(
        run_act(&mut g, &mut d, &mut scratch, &prog, &[die(commander, 3)]),
        1
    );
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn count_reads_the_marker_and_skips_tokens_and_copies() {
    let (mut g, mut d, mut scratch, _commander, _other, _token, _copy) = setup_battlefield();
    let prog = Prog { trig: None };
    let f = filter_commander();
    let mut consts = [0u32; MAX_WORDS];
    assert_ne!(f.encode(&mut consts), 0);
    let mut ops = [Op::ZERO; 4];
    let n = assemble("COUNT r0, #0\nRET", &mut ops).unwrap() + 1;
    let routine = Routine {
        ops: &ops[..n],
        consts: &consts,
    };

    let armed = gx_alloc::check::arm();
    let mut log = NullLog;
    let mut srng = StoreRng;
    let mut xr = StoreRng;
    let mut ctx = Context::seats(0, 0);
    ctx.slots[OpCtx::Source as usize] = 0;
    let mut env = Env::new(&mut srng, &prog, &mut *scratch);
    let mut ex = Exec::new(ctx, ExecWork::from_env(&mut env));
    ex.run::<J, _, _, _>(&mut *g, &mut *d, &mut log, &mut xr, &routine, 64)
        .unwrap();
    // One commander: the token and the copy hold the marker but never pass.
    assert_eq!(ex.regs.r[0], 1);
    assert_eq!(armed.disarm(), 0);
}
