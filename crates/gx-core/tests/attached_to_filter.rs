//! Engine evaluation of inverse attachment filters (`atom::ATTACHED_TO_SOURCE`
//! and `atom::ATTACHED_TO_TARGET`, CR 301.5, 303.4, 115.3, 608.2c): routine
//! `COUNT`, target legality, trigger subject filtering, and joint castability
//! feasibility. Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT, SORCERY};
use gx_core::act::act;
use gx_core::control::{Ctx, Env, StoreRng, cast};
use gx_core::exec::{Context, Exec, Routine, Work as ExecWork, zone_code};
use gx_core::target;
use gx_prog::filter::{Atom, Clause, Filter, MAX_WORDS, atom, cmp, patch, sig};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx as OpCtx, assemble};
use gx_prog::spell::{Cond, On, Spell, Target, Timing, Trigger, seat, this};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, stack_word};
use gx_state::journal::Full;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::{PullCx, Work};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

const IN_PLAY: u8 = 1 << zone_code::BATTLEFIELD;

struct Prog {
    trig: Option<Trigger<'static>>,
    targets: &'static [Target],
}

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            1 => Face { types: CREATURE, power: 2, toughness: 2, ..Face::default() },
            2 => Face { types: ENCHANTMENT, ..Face::default() },
            _ => Face { types: SORCERY, ..Face::default() },
        }
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> { None }
    fn statics(&self, _: u16, _: u8) -> &[Static] { &[] }
    fn features(&self) -> Features {
        Features { triggers: self.trig.is_some(), ..Features::NONE }
    }
    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        (card == 1 && i == 0).then_some(self.trig?)
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        (routine == 50).then_some(self.trig?)
    }
    fn trigger_cond(&self, _: u16) -> Cond { Cond::NONE }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == 3).then_some(Spell { routine: 51, targets: self.targets, timing: Timing::Instant, ..Spell::EMPTY })
    }
}

fn filter_with(kind: u8, value: i16) -> Filter {
    let mut f = Filter::ANY;
    let ty = u128::from(ENCHANTMENT) << sig::TYPES;
    (f.clauses[0], f.n) = (Clause { mask: ty, want: ty, patch: patch::NONE }, 1);
    (f.atoms[0], f.atoms_n) = (Atom { kind, cmp: cmp::EQ, value, clauses: 1 }, 1);
    f.with_reads()
}

fn place(g: &mut St, d: &mut Dv, slot: u16, card: u16, to: u8, batch: u16) -> ObjRef {
    let ev = Event::zone_move(batch, u32::from(slot), pack_dest(to, Pos::Top), Cause::Create).with_b(u32::from(card));
    emit::<J, (), _>(g, d, &mut (), &ev, &[]).unwrap();
    ObjRef { slot, incarnation: g.regions().slots[usize::from(slot)].incarnation }
}

fn setup() -> (Box<St>, Box<Dv>, Box<Scratch>, [ObjRef; 5]) {
    let (mut g, mut d, scratch) = (Box::new(St::EMPTY), Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
    let setup = Event::new(K::GameSetup, 1).with_c(2).with_b(20).with_seat(0);
    emit::<J, (), _>(&mut *g, &mut *d, &mut (), &setup, &[]).unwrap();

    let bf = zone::battlefield(4);
    let objs = [
        place(&mut g, &mut d, 0, 1, bf, 2), // host_a
        place(&mut g, &mut d, 1, 1, bf, 3), // host_b
        place(&mut g, &mut d, 2, 2, bf, 4), // aura_1
        place(&mut g, &mut d, 3, 2, bf, 5), // aura_2
        place(&mut g, &mut d, 4, 2, bf, 6), // aura_3
    ];
    for (i, (a, h)) in [(objs[2], objs[0]), (objs[3], objs[0]), (objs[4], objs[1])].into_iter().enumerate() {
        let ev = Event::new(K::Attach, 7 + i as u16).with_a(a.to_u32()).with_b(h.to_u32());
        emit::<J, (), _>(&mut *g, &mut *d, &mut (), &ev, &[]).unwrap();
    }
    (g, d, scratch, objs)
}

#[test]
fn routine_count_and_target_legality_filter_by_attached_to() {
    let (mut g, mut d, mut scratch, [host_a, host_b, aura_1, _, aura_3]) = setup();
    let prog = Prog { trig: None, targets: &[] };
    let mut ops = [Op::ZERO; 4];
    let n = assemble("COUNT r0, #0\nRET", &mut ops).unwrap() + 1;
    let mut words = [0u32; MAX_WORDS];
    let len = filter_with(atom::ATTACHED_TO_SOURCE, 1).encode(&mut words);
    let routine = Routine { ops: &ops[..n], consts: &words[..len] };

    let (mut srng, mut xr) = (StoreRng, StoreRng);
    let armed = gx_alloc::check::arm();
    for (src, want) in [(host_a, 2), (host_b, 1)] {
        let mut ctx = Context::seats(0, 0);
        ctx.slots[OpCtx::Source as usize] = src.to_u32();
        let mut env = Env::new(&mut srng, &prog, &mut *scratch);
        let mut ex = Exec::new(ctx, ExecWork::from_env(&mut env));
        ex.run::<J, (), _, _>(&mut *g, &mut *d, &mut (), &mut xr, &routine, 64).unwrap();
        assert_eq!(ex.regs.r[0], want);
    }

    let q = place(&mut g, &mut d, 10, 3, zone::stack(4), 20);
    {
        let r = g.regions();
        r.targets[0] = host_a;
        r.slots[10].targets_at = stack_word::at(0, 1);
    }
    let spec = Target { filter: filter_with(atom::ATTACHED_TO_TARGET, 0), ..Target::plain(IN_PLAY, ENCHANTMENT, false) };
    let mut log = ();
    let mut env = Env::new(&mut srng, &prog, &mut *scratch);
    let mut cx = Ctx::<J, (), _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
    assert!(target::legal(&mut cx, &spec, aura_1.to_u32(), (0, q.to_u32()), 0).unwrap());
    assert!(!target::legal(&mut cx, &spec, aura_3.to_u32(), (0, q.to_u32()), 0).unwrap());
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn trigger_subject_with_attached_to_source_fires_only_for_own_attachments() {
    let (mut g, mut d, mut scratch, [host_a, host_b, aura_1, _, aura_3]) = setup();
    let prog = Prog {
        trig: Some(Trigger {
            on: On::Tapped,
            seat: seat::ANY,
            this: this::ANY,
            filter: filter_with(atom::ATTACHED_TO_SOURCE, 1),
            effect: Spell { routine: 50, ..Spell::EMPTY },
        }),
        targets: &[],
    };
    let sources = |g: &mut St| -> Vec<u32> {
        let r = g.regions();
        r.pending.iter().enumerate()
            .filter(|(i, _)| r.pending_free[i / 32] & (1 << (i % 32)) == 0)
            .map(|(_, p)| p.source)
            .collect()
    };

    for (batch, aura) in [(30, aura_1), (31, aura_3)] {
        let mut pcx = PullCx { prog: &prog, work: Work::work(&mut *scratch) };
        act::<J, (), _>(&mut *g, &mut *d, &mut (), &mut pcx, &[Event::new(K::Tap, batch).with_a(aura.to_u32())], &[], &[]).unwrap();
        if batch == 30 {
            assert_eq!(sources(&mut g), vec![host_a.to_u32()]);
        }
    }
    let got = sources(&mut g);
    assert_eq!(got.len(), 2);
    assert!(got.contains(&host_a.to_u32()) && got.contains(&host_b.to_u32()));
}

#[test]
fn joint_target_feasibility_requires_host_with_matching_attachment() {
    let (mut g, mut d, mut scratch) = (Box::new(St::EMPTY), Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
    let setup = Event::new(K::GameSetup, 1).with_c(2).with_b(20).with_seat(0);
    emit::<J, (), _>(&mut *g, &mut *d, &mut (), &setup, &[]).unwrap();

    let bf = zone::battlefield(4);
    let _bare = place(&mut g, &mut d, 0, 1, bf, 2);
    let enchanted = place(&mut g, &mut d, 1, 1, bf, 3);
    let aura = place(&mut g, &mut d, 2, 2, bf, 4);
    let spell = place(&mut g, &mut d, 5, 3, zone::hand(0), 5);

    let targets: &'static [Target] = Box::leak(Box::new([
        Target::plain(IN_PLAY, CREATURE, false),
        Target { filter: filter_with(atom::ATTACHED_TO_TARGET, 0), ..Target::plain(IN_PLAY, ENCHANTMENT, false) },
    ]));
    let prog = Prog { trig: None, targets };
    let mut srng = StoreRng;
    let check = |g: &mut St, d: &mut Dv, scratch: &mut Scratch, srng: &mut StoreRng| {
        let mut log = ();
        let mut env = Env::new(srng, &prog, scratch);
        let mut cx = Ctx::<J, (), _, _>::new(g, d, &mut log, &mut env);
        cast::castable(&mut cx, 0, spell.slot).unwrap()
    };

    let armed = gx_alloc::check::arm();
    assert!(!check(&mut g, &mut d, &mut scratch, &mut srng));
    let ev = Event::new(K::Attach, 6).with_a(aura.to_u32()).with_b(enchanted.to_u32());
    emit::<J, (), _>(&mut *g, &mut *d, &mut (), &ev, &[]).unwrap();
    assert!(check(&mut g, &mut d, &mut scratch, &mut srng));
    assert_eq!(armed.disarm(), 0);
}
