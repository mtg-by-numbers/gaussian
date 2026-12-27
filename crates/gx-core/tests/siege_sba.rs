//! Siege SBA (CR 310.7, 704.5v vs 310.8, 704.5w) and intrinsic defeat trigger
//! (CR 310.12, 310.12b): exile and cast transformed without paying mana cost.
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{BATTLE, CREATURE, INSTANT, SORCERY};
use gx_core::act;
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, activate, apply, cast, step,
};
use gx_core::exec::zone_code;
use gx_core::legal::{self, class, code};
use gx_prog::filter::Filter;
use gx_prog::op::d02_ir_program_filters::Op as ProgOp;
use gx_prog::op::{Ctx as OpCtx, Mode, Opcode};
use gx_prog::spell::{
    Ability, On, Spell, Target, Timing, Trigger, seat as trig_seat, this as trig_this,
};
use gx_state::event::{Event, EventKind as K, designation, emit, open_mark, rollback};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program, Static, layout};
use gx_view::derive::{PullCx, Source};
use gx_view::sba_cand::counter;

type St = n4::Store;
type Dv = n4::Derived;

const SIEGE_SUBTYPE: u16 = 1;

// Card ids (no card-type words in names).
const FRONTIER_ID: u16 = 101; // Siege transforming into 4/4
const BASTION_ID: u16 = 102; // Siege transforming into life-gain rite
const CITADEL_ID: u16 = 103; // Siege with 0 defense, ETB trigger, activated ability
const OUTPOST_ID: u16 = 104; // Non-Siege with 0 defense and ETB trigger
const HUSH_ID: u16 = 105; // Instant countering any stack object
const STRIKE_ID: u16 = 106; // Instant dealing 3 damage to target permanent

const FRONTIER_FRONT_RT: u16 = 101;
const FRONTIER_BACK_RT: u16 = 201;
const BASTION_FRONT_RT: u16 = 102;
const BASTION_BACK_RT: u16 = 202;
const CITADEL_FRONT_RT: u16 = 103;
const OUTPOST_FRONT_RT: u16 = 104;
const HUSH_RT: u16 = 105;
const STRIKE_RT: u16 = 106;
const GAIN1_TRIG_RT: u16 = 301;
const ACT_GAIN1_RT: u16 = 401;

const fn op(opcode: Opcode, modes: u8, a: u16, b: u16, c: u16) -> ProgOp {
    ProgOp::new(opcode, modes, a, b, c)
}

const RET_OP: [ProgOp; 1] = [ProgOp::ZERO];
const GAIN_LIFE_1_OPS: [ProgOp; 2] = [
    op(
        Opcode::GainLife,
        (Mode::Ctx as u8) | ((Mode::Imm as u8) << 2),
        OpCtx::Controller as u16,
        1,
        0,
    ),
    ProgOp::ZERO,
];
const GAIN_LIFE_5_OPS: [ProgOp; 2] = [
    op(
        Opcode::GainLife,
        (Mode::Ctx as u8) | ((Mode::Imm as u8) << 2),
        OpCtx::Controller as u16,
        5,
        0,
    ),
    ProgOp::ZERO,
];
const COUNTER_TGT_OPS: [ProgOp; 2] = [op(Opcode::Counter, Mode::Reg as u8, 0, 0, 0), ProgOp::ZERO];
const DEAL_3_TGT_OPS: [ProgOp; 2] = [
    op(
        Opcode::DealDamage,
        (Mode::Ctx as u8) | ((Mode::Reg as u8) << 2) | ((Mode::Imm as u8) << 4),
        OpCtx::Source as u16,
        0,
        3,
    ),
    ProgOp::ZERO,
];

const STACK_TGT: [Target; 1] = [Target::plain(1 << zone_code::STACK, 0, false)];
const BF_TGT: [Target; 1] = [Target::plain(1 << zone_code::BATTLEFIELD, 0, false)];

struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, face: u8) -> Face {
        match (card, face) {
            (FRONTIER_ID, 0) => Face {
                types: BATTLE,
                name: 1010,
                mana_value: 2,
                ..Face::default()
            },
            (FRONTIER_ID, 1) => Face {
                types: CREATURE,
                power: 4,
                toughness: 4,
                name: 1011,
                no_cost: true,
                ..Face::default()
            },
            (BASTION_ID, 0) => Face {
                types: BATTLE,
                name: 1020,
                mana_value: 3,
                ..Face::default()
            },
            (BASTION_ID, 1) => Face {
                types: SORCERY,
                name: 1021,
                no_cost: true,
                ..Face::default()
            },
            (CITADEL_ID, 0) | (OUTPOST_ID, 0) => Face {
                types: BATTLE,
                name: u32::from(card) * 10,
                ..Face::default()
            },
            (HUSH_ID, 0) | (STRIKE_ID, 0) => Face {
                types: INSTANT,
                name: u32::from(card) * 10,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn layout(&self, card: u16) -> u8 {
        match card {
            FRONTIER_ID | BASTION_ID => layout::TRANSFORMING,
            _ => layout::NORMAL,
        }
    }

    fn features(&self) -> Features {
        Features {
            faces: true,
            triggers: true,
            ..Features::NONE
        }
    }

    fn subtypes(&self, card: u16, face: u8) -> gx_prog::filter::Subtypes {
        if face == 0 && matches!(card, FRONTIER_ID | BASTION_ID | CITADEL_ID) {
            [SIEGE_SUBTYPE, 0, 0, 0]
        } else {
            [0; 4]
        }
    }

    fn siege_subtype(&self) -> u16 {
        SIEGE_SUBTYPE
    }

    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        let sp = |timing, targets, ops, routine| Spell {
            timing,
            targets,
            ops,
            routine,
            ..Spell::EMPTY
        };
        match (card, face) {
            (FRONTIER_ID, 0) => Some(sp(Timing::Sorcery, &[], &RET_OP, FRONTIER_FRONT_RT)),
            (FRONTIER_ID, 1) => Some(sp(Timing::Sorcery, &[], &RET_OP, FRONTIER_BACK_RT)),
            (BASTION_ID, 0) => Some(sp(Timing::Sorcery, &[], &RET_OP, BASTION_FRONT_RT)),
            (BASTION_ID, 1) => Some(sp(Timing::Sorcery, &[], &GAIN_LIFE_5_OPS, BASTION_BACK_RT)),
            (CITADEL_ID, 0) => Some(sp(Timing::Sorcery, &[], &RET_OP, CITADEL_FRONT_RT)),
            (OUTPOST_ID, 0) => Some(sp(Timing::Sorcery, &[], &RET_OP, OUTPOST_FRONT_RT)),
            (HUSH_ID, 0) => Some(sp(Timing::Instant, &STACK_TGT, &COUNTER_TGT_OPS, HUSH_RT)),
            (STRIKE_ID, 0) => Some(sp(Timing::Instant, &BF_TGT, &DEAL_3_TGT_OPS, STRIKE_RT)),
            _ => None,
        }
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        match routine {
            FRONTIER_FRONT_RT => self.spell(FRONTIER_ID, 0),
            FRONTIER_BACK_RT => self.spell(FRONTIER_ID, 1),
            BASTION_FRONT_RT => self.spell(BASTION_ID, 0),
            BASTION_BACK_RT => self.spell(BASTION_ID, 1),
            CITADEL_FRONT_RT => self.spell(CITADEL_ID, 0),
            OUTPOST_FRONT_RT => self.spell(OUTPOST_ID, 0),
            HUSH_RT => self.spell(HUSH_ID, 0),
            STRIKE_RT => self.spell(STRIKE_ID, 0),
            _ => None,
        }
    }

    fn trigger(&self, card: u16, face: u8, i: u8) -> Option<Trigger<'_>> {
        (i == 0 && face == 0 && matches!(card, CITADEL_ID | OUTPOST_ID)).then_some(Trigger {
            on: On::Enter,
            seat: trig_seat::ANY,
            this: trig_this::SOURCE,
            filter: Filter::ANY,
            effect: Spell {
                ops: &GAIN_LIFE_1_OPS,
                routine: GAIN1_TRIG_RT,
                ..Spell::EMPTY
            },
        })
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        (routine == GAIN1_TRIG_RT)
            .then(|| self.trigger(CITADEL_ID, 0, 0))
            .flatten()
    }

    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        (i == 0 && face == 0 && card == CITADEL_ID).then_some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops: &GAIN_LIFE_1_OPS,
                timing: Timing::Instant,
                routine: ACT_GAIN1_RT,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        (routine == ACT_GAIN1_RT)
            .then(|| self.ability(CITADEL_ID, 0, 0))
            .flatten()
    }

    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
}

static PROG: Cards = Cards;

struct Log {
    ev: [Event; 8192],
    n: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.ev.get_mut(self.n) {
            *e = *ev;
        }
        self.n += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: self.n as u64,
            chain_hash: 0,
        }
    }
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, m: FullMark) -> Result<(), FullLogError> {
        self.n = m.ring_tail as usize;
        Ok(())
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
    next: u16,
}

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

impl W {
    fn new(seed: u64, seats: usize) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 8192],
                n: 0,
            }),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks[..seats],
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        let o = w.step();
        w.until(o, |w, d| {
            d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == 1
        });
        w
    }

    fn advance_to_main1(&mut self) -> Decision {
        let o = self.step();
        let Outcome::Decision(d) = self.until(o, |w, d| {
            d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == 3
        }) else {
            panic!("expected main1 priority");
        };
        d
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env)
            .unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    fn legal(&mut self, d: &Decision) -> Vec<u32> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
        );
        let f = cx.frame(d.frame).unwrap();
        let n = legal::fill(&mut cx, f, d.kind) as usize;
        cx.env.legal[..n].to_vec()
    }

    fn index_of(&mut self, d: &Decision, want: u32) -> u16 {
        let list = self.legal(d);
        list.iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("code {want:#x} not in {list:#x?}")) as u16
    }

    fn apply_code(&mut self, d: &Decision, want: u32) -> Outcome {
        let i = self.index_of(d, want);
        self.apply(d, i)
    }

    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    fn act_events(&mut self, rows: &[Event]) {
        let mut pcx = PullCx::new(&PROG, &mut *self.x);
        act::act::<Full, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut pcx,
            rows,
            &[],
            &[],
        )
        .unwrap();
    }

    fn create_in(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24);
        let r = self.em(ev);
        if z == zone::battlefield(n4::N) {
            let sl = &mut self.g.slots[r.slot as usize];
            sl.set_controller(owner);
            sl.status &= !status::SICK;
        }
        r
    }

    fn create_bf(&mut self, card: u16, owner: u8, defense: u32, prot: u8) -> ObjRef {
        let r = self.create_in(card, owner, zone::battlefield(n4::N));
        if defense > 0 {
            self.em(Event::new(K::AddCounters, 0)
                .with_a(r.to_u32())
                .with_c(u32::from(counter::DEFENSE) | defense << 8));
        }
        self.em(Event::new(K::Designate, 0)
            .with_a(r.to_u32())
            .with_c(u32::from(designation::PROTECTOR) | (u32::from(prot) + 1) << 8));
        r
    }

    fn stack_len(&self) -> usize {
        let r = self.g.facts();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }

    fn stack_top_slot(&self) -> Option<u16> {
        let r = self.g.facts();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n))
            .first()
            .copied()
    }

    fn defense(&self, slot: u16) -> u32 {
        let f = self.g.facts();
        gx_view::sba_cand::counters_in(f.counter_spill, &f.slots[slot as usize], counter::DEFENSE)
    }

    fn current_obj(&self, slot: u16) -> ObjRef {
        ObjRef {
            slot,
            incarnation: self.g.slots[slot as usize].incarnation,
        }
    }
}

/// CR 310.7, 704.5v: a Siege at 0 defense stays on the battlefield while its
/// triggered ability is pending or on the stack, then goes to its owner's
/// graveyard once that trigger leaves the stack.
#[test]
fn siege_at_zero_defense_stays_while_trigger_on_stack_then_bins() {
    let mut w = W::new(1, 2);
    let active = w.g.turn_plan.active;
    let opp = (active + 1) % 2;
    let siege = w.create_in(CITADEL_ID, active, zone::hand(usize::from(active)));
    let d = w.advance_to_main1();
    let cast_idx = w.index_of(&d, code(class::CAST, cast::operand(siege.slot, 0, 0)));
    let armed = gx_alloc::check::arm();
    let o = w.apply(&d, cast_idx);
    let Outcome::Decision(d) = w.until(o, |w, d| {
        d.kind == DecisionKind::Priority
            && w.g.slots[siege.slot as usize].zone == zone::battlefield(n4::N)
    }) else {
        panic!("expected priority with Siege on battlefield");
    };
    assert_eq!(armed.disarm(), 0, "engine must not allocate");
    assert_eq!(
        w.g.slots[siege.slot as usize].zone,
        zone::battlefield(n4::N)
    );
    assert_eq!(w.defense(siege.slot), 0);
    assert_eq!(w.stack_len(), 1);
    assert_eq!(
        gx_state::event::emit::protector_of(w.g.slots[siege.slot as usize].cmdr),
        Some(opp)
    );

    let o = w.apply(&d, 0);
    let Outcome::Decision(_) = w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && w.stack_len() == 0
    }) else {
        panic!("expected priority after trigger resolves");
    };
    assert_eq!(w.g.seats[usize::from(active)].life, 21);
    assert_eq!(
        w.g.slots[siege.slot as usize].zone,
        zone::graveyard(usize::from(active))
    );
}

/// CR 310.8, 704.5w vs 704.5v: a non-Siege battle at 0 defense goes to its
/// owner's graveyard immediately even while its triggered ability is on stack.
#[test]
fn non_siege_battle_at_zero_defense_bins_immediately_even_with_trigger() {
    let mut w = W::new(2, 2);
    let active = w.g.turn_plan.active;
    let plain = w.create_in(OUTPOST_ID, active, zone::hand(usize::from(active)));
    let d = w.advance_to_main1();
    let o = w.apply_code(&d, code(class::CAST, cast::operand(plain.slot, 0, 0)));
    let Outcome::Decision(_) = w.until(o, |w, d| {
        d.kind == DecisionKind::Priority
            && w.g.slots[plain.slot as usize].zone != zone::stack(n4::N)
            && w.stack_len() == 1
    }) else {
        panic!("expected priority with ETB trigger on stack");
    };
    assert_eq!(
        w.g.slots[plain.slot as usize].zone,
        zone::graveyard(usize::from(active))
    );
}

/// CR 310.7, 704.5v: an activated ability on the stack does NOT prevent 704.5v.
#[test]
fn siege_activated_ability_does_not_prevent_zero_defense_sba() {
    let mut w = W::new(3, 2);
    let active = w.g.turn_plan.active;
    let opp = (active + 1) % 2;
    let siege = w.create_bf(CITADEL_ID, active, 1, opp);
    let d = w.advance_to_main1();
    let o = w.apply_code(&d, code(class::ACTIVATE, activate::operand(siege.slot, 0)));
    let Outcome::Decision(d) = w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && w.stack_len() == 1
    }) else {
        panic!("expected priority with activated ability on stack");
    };
    w.em(Event::new(K::RemoveCounters, 0)
        .with_a(w.current_obj(siege.slot).to_u32())
        .with_c(u32::from(counter::DEFENSE) | 1 << 8));
    let _ = w.apply(&d, 0);
    assert_eq!(
        w.g.slots[siege.slot as usize].zone,
        zone::graveyard(usize::from(active))
    );
}

/// CR 310.12, 310.12b, 310.7, 704.5v: removing the last defense counter triggers
/// the intrinsic defeat ability; the Siege stays at 0 defense while on stack,
/// then exiles and lets its controller cast it transformed without paying mana.
#[test]
fn removing_last_defense_counter_exiles_and_casts_siege_transformed() {
    let mut w = W::new(4, 2);
    let active = w.g.turn_plan.active;
    let opp = (active + 1) % 2;
    let siege = w.create_bf(FRONTIER_ID, active, 3, opp);
    let strike = w.create_in(STRIKE_ID, active, zone::hand(usize::from(active)));
    let d = w.advance_to_main1();
    let o = w.apply_code(&d, code(class::CAST, cast::operand(strike.slot, 0, 0)));
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::Choose) else {
        panic!("expected target choice");
    };
    let tgt_idx = w.index_of(
        &d,
        code(
            class::CHOOSE,
            legal::operand::OBJECT_BASE + u32::from(siege.slot),
        ),
    );
    let armed = gx_alloc::check::arm();
    let o = w.apply(&d, tgt_idx);
    let Outcome::Decision(d) = w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && w.defense(siege.slot) == 0
    }) else {
        panic!("expected priority after defense removed");
    };
    assert_eq!(armed.disarm(), 0, "engine must not allocate");
    assert_eq!(
        w.g.slots[siege.slot as usize].zone,
        zone::battlefield(n4::N)
    );
    assert_eq!(w.stack_len(), 1);

    let o = w.apply(&d, 0);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::Choose) else {
        panic!("expected CHOOSE_MAY for casting transformed");
    };
    assert_eq!(d.seat, active);
    assert_eq!(w.g.slots[siege.slot as usize].zone, zone::exile(n4::N));

    let o = w.apply_code(&d, code(class::CHOOSE, 1));
    let Outcome::Decision(d) = w.until(o, |w, d| {
        d.kind == DecisionKind::Priority
            && w.g.slots[siege.slot as usize].zone == zone::stack(n4::N)
    }) else {
        panic!("expected transformed spell on stack");
    };
    assert_eq!(w.g.slots[siege.slot as usize].face, 1);
    assert_eq!(
        w.g.slots[siege.slot as usize].cast_as,
        gx_state::event::emit::cast_as::TRANSFORMED
    );

    let o = w.apply(&d, 0);
    let Outcome::Decision(_) = w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && w.stack_len() == 0
    }) else {
        panic!("expected priority after transformed spell resolves");
    };
    let sl = w.g.slots[siege.slot as usize];
    assert_eq!(sl.zone, zone::battlefield(n4::N));
    assert_eq!(sl.face, 1);
    assert_ne!(sl.status & status::TRANSFORMED, 0);
    assert_eq!(sl.controller(), active);
}

/// CR 310.12b: declining leaves the exiled Siege in exile; accepting on a
/// sorcery back face resolves it and puts it into its owner's graveyard.
#[test]
fn siege_defeat_trigger_decline_leaves_in_exile_and_sorcery_back_resolves() {
    let mut w = W::new(5, 2);
    let active = w.g.turn_plan.active;
    let opp = (active + 1) % 2;
    let siege = w.create_bf(FRONTIER_ID, active, 2, opp);
    let d = w.advance_to_main1();
    w.act_events(&[Event::new(K::RemoveCounters, 0)
        .with_a(siege.to_u32())
        .with_c(u32::from(counter::DEFENSE) | 2 << 8)]);
    let o = w.apply(&d, 0);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::Choose) else {
        panic!("expected CHOOSE_MAY");
    };
    let o = w.apply_code(&d, code(class::CHOOSE, 0));
    let Outcome::Decision(_) = w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && w.stack_len() == 0
    }) else {
        panic!("expected priority");
    };
    assert_eq!(w.g.slots[siege.slot as usize].zone, zone::exile(n4::N));

    let mut w2 = W::new(6, 2);
    let active2 = w2.g.turn_plan.active;
    let opp2 = (active2 + 1) % 2;
    let bastion = w2.create_bf(BASTION_ID, active2, 1, opp2);
    let d2 = w2.advance_to_main1();
    w2.act_events(&[Event::new(K::RemoveCounters, 0)
        .with_a(bastion.to_u32())
        .with_c(u32::from(counter::DEFENSE) | 1 << 8)]);
    let o = w2.apply(&d2, 0);
    let Outcome::Decision(d) = w2.until(o, |_, d| d.kind == DecisionKind::Choose) else {
        panic!("expected CHOOSE_MAY for sorcery back");
    };
    let o = w2.apply_code(&d, code(class::CHOOSE, 1));
    let Outcome::Decision(_) = w2.until(o, |w, d| {
        d.kind == DecisionKind::Priority && w.stack_len() == 0
    }) else {
        panic!("expected priority after sorcery back resolves");
    };
    assert_eq!(w2.g.seats[usize::from(active2)].life, 25);
    assert_eq!(
        w2.g.slots[bastion.slot as usize].zone,
        zone::graveyard(usize::from(active2))
    );
}

/// CR 310.7, 704.5v, 310.12b: countering the Siege defeat trigger removes it
/// without exiling the Siege; SBA 704.5v then puts the Siege into graveyard.
#[test]
fn countering_siege_defeat_trigger_bins_siege_by_sba() {
    let mut w = W::new(7, 2);
    let active = w.g.turn_plan.active;
    let opp = (active + 1) % 2;
    let siege = w.create_bf(FRONTIER_ID, active, 1, opp);
    let hush = w.create_in(HUSH_ID, opp, zone::hand(usize::from(opp)));
    let d = w.advance_to_main1();
    w.act_events(&[Event::new(K::RemoveCounters, 0)
        .with_a(siege.to_u32())
        .with_c(u32::from(counter::DEFENSE) | 1 << 8)]);
    let o = w.apply(&d, 0);
    let Outcome::Decision(d) = w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && d.seat == opp && w.stack_len() == 1
    }) else {
        panic!("expected opp priority with defeat trigger on stack");
    };
    assert_eq!(
        w.g.slots[siege.slot as usize].zone,
        zone::battlefield(n4::N)
    );
    let trig_slot = w.stack_top_slot().expect("trigger on stack");
    let o = w.apply_code(&d, code(class::CAST, cast::operand(hush.slot, 0, 0)));
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::Choose) else {
        panic!("expected target choice for Hush");
    };
    let o = w.apply_code(
        &d,
        code(
            class::CHOOSE,
            legal::operand::OBJECT_BASE + u32::from(trig_slot),
        ),
    );
    let Outcome::Decision(_) = w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && w.stack_len() == 0
    }) else {
        panic!("expected priority after Hush resolves");
    };
    assert_eq!(
        w.g.slots[siege.slot as usize].zone,
        zone::graveyard(usize::from(active))
    );
}

/// CR 310.12b: removing a non-last defense counter does not trigger the defeat
/// ability; rollback under a mark restores the store identically.
#[test]
fn non_last_defense_removal_does_not_trigger_and_rollback_is_exact() {
    let mut w = W::new(8, 2);
    let active = w.g.turn_plan.active;
    let opp = (active + 1) % 2;
    let siege = w.create_bf(FRONTIER_ID, active, 4, opp);
    w.act_events(&[Event::new(K::RemoveCounters, 0)
        .with_a(siege.to_u32())
        .with_c(u32::from(counter::DEFENSE) | 2 << 8)]);
    let Outcome::Decision(_) = w.step() else {
        panic!("expected priority");
    };
    assert_eq!(w.defense(siege.slot), 2);
    assert_eq!(w.stack_len(), 0);

    let snap = w.g.slots[siege.slot as usize];
    let mark = open_mark::<Full, dyn FullLog, St>(&mut w.g, &*w.log).unwrap();
    w.act_events(&[Event::new(K::RemoveCounters, 0)
        .with_a(siege.to_u32())
        .with_c(u32::from(counter::DEFENSE) | 2 << 8)]);
    assert_eq!(w.defense(siege.slot), 0);
    rollback::<Full, dyn FullLog, St>(&mut w.g, &mut w.d, &mut *w.log, mark, &mut [], &[]).unwrap();
    assert_eq!(w.g.slots[siege.slot as usize], snap);
    assert_eq!(w.defense(siege.slot), 2);
}
