//! Battle protector as a stored per-slot seat (CR 310.9, 310.9a, 310.9b,
//! 310.9c, 310.9d, 310.9f, 310.9g, 310.11, 310.12a, 704.5x, 704.5y).
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{BATTLE, CREATURE};
use gx_core::act;
use gx_core::control::combat::{TARGET_OBJ, operand as combat_op};
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, cast, frame_at, leave,
    step,
};
use gx_core::legal::{self, class, code};
use gx_prog::op::d02_ir_program_filters::Op as ProgOp;
use gx_prog::spell::{Spell, Timing};
use gx_state::event::emit::{EmitStore, RECORD_WORDS, ce_flag, dur, protector_of, record_to_words};
use gx_state::event::{Event, EventKind as K, designation, emit, open_mark, rollback};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::derive::PullCx;
use gx_view::sba_cand::counter;

type St = n4::Store;
type Dv = n4::Derived;

const SIEGE_SUBTYPE: u16 = 1;
const BRUTE_CARD: u16 = 101;
const GUARD_CARD: u16 = 102;
const HOLD_CARD: u16 = 103;
const FRONTLINE_CARD: u16 = 104;
const STEAL_ROUTINE: u16 = 900;
const LOSE_TYPE_ROUTINE: u16 = 901;

const RET_OP: [ProgOp; 1] = [ProgOp::ZERO];

struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            BRUTE_CARD => Face {
                types: CREATURE,
                power: 3,
                toughness: 3,
                name: card as u32,
                ..Face::default()
            },
            GUARD_CARD => Face {
                types: CREATURE,
                power: 1,
                toughness: 4,
                name: card as u32,
                ..Face::default()
            },
            HOLD_CARD | FRONTLINE_CARD => Face {
                types: BATTLE,
                name: card as u32,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn subtypes(&self, card: u16, _face: u8) -> gx_prog::filter::Subtypes {
        if card == FRONTLINE_CARD {
            [SIEGE_SUBTYPE, 0, 0, 0, 0, 0]
        } else {
            [0; gx_prog::filter::SUBTYPE_CELLS]
        }
    }

    fn siege_subtype(&self) -> u16 {
        SIEGE_SUBTYPE
    }

    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        match card {
            HOLD_CARD | FRONTLINE_CARD => Some(Spell {
                cost: [0; 8],
                timing: Timing::Sorcery,
                ops: &RET_OP,
                routine: card,
                ..Spell::EMPTY
            }),
            _ => None,
        }
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell(routine, 0)
    }

    fn has_entries(&self) -> bool {
        true
    }

    fn entry(&self, card: u16, _face: u8) -> gx_prog::enter::Entry {
        if card == HOLD_CARD || card == FRONTLINE_CARD {
            gx_prog::enter::Entry {
                counters: [(counter::DEFENSE, 4), (0, 0)],
                ..gx_prog::enter::Entry::NONE
            }
        } else {
            gx_prog::enter::Entry::NONE
        }
    }

    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        let (layer, op, arg) = match (routine, part) {
            (STEAL_ROUTINE, 0) => (layer::L2, Op::Control, Part::EFFECT_CONTROLLER),
            (LOSE_TYPE_ROUTINE, 0) => (layer::L4, Op::RemoveTypes, u64::from(BATTLE)),
            _ => return None,
        };
        Some(Part {
            ext: 0,
            layer,
            op,
            arg,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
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
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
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

    /// Advances to the active seat's precombat main phase priority.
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
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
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
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let f = cx.frame(d.frame).unwrap();
        let n = legal::fill(&mut cx, f, d.kind) as usize;
        cx.env.legal[..n].to_vec()
    }

    fn apply_code(&mut self, d: &Decision, want: u32) -> Outcome {
        let list = self.legal(d);
        let i = list
            .iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("code {want:#x} not in {list:#x?}"));
        self.apply(d, i as u16)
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

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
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
            sl.status &= !zone::status::SICK;
        }
        r
    }

    fn create_bf(&mut self, card: u16, owner: u8, defense: u32, prot: Option<u8>) -> ObjRef {
        let r = self.create_in(card, owner, zone::battlefield(n4::N));
        if defense > 0 {
            self.em(Event::new(K::AddCounters, 0)
                .with_a(r.to_u32())
                .with_c(u32::from(counter::DEFENSE) | defense << 8));
        }
        if let Some(p) = prot {
            self.set_protector(r, p);
        }
        r
    }

    fn set_protector(&mut self, o: ObjRef, seat: u8) {
        self.em(Event::new(K::Designate, 0)
            .with_a(o.to_u32())
            .with_c(u32::from(designation::PROTECTOR) | (u32::from(seat) + 1) << 8));
    }

    fn protector(&self, o: ObjRef) -> Option<u8> {
        protector_of(self.g.slots[o.slot as usize].cmdr)
    }

    fn add_ce(&mut self, ctl: u8, routine: u16, scope: ObjRef) {
        let k = (0..self.g.ce.len())
            .find(|&k| self.g.ce_free[k / 32] & (1 << (k % 32)) != 0)
            .expect("free ce record");
        let mut rec = CeRecord {
            src: scope.to_u32(),
            scope: scope.to_u32(),
            routine,
            dur_kind: dur::END_OF_TURN,
            ..CeRecord::ZERO
        };
        rec.set_controller(ctl);
        rec.set_flags(ce_flag::LOCKED);
        let mut words = [0u16; RECORD_WORDS];
        assert!(record_to_words(&rec, &mut words));
        let ev = Event::new(K::CeAdd, 0).with_a(0).with_c(k as u32);
        let mut pcx = PullCx::new(&PROG, &mut *self.x);
        act::act::<Full, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut pcx,
            &[ev],
            &[],
            &words,
        )
        .unwrap();
    }

    fn concede(&mut self, seat: u8) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        leave::leave(&mut cx, 1 << seat).unwrap();
    }
}

/// CR 310.9, 310.9a, 310.9b, 310.12a: casting a Siege lets its controller
/// choose an opponent as protector as it enters, and the controller may then
/// attack it.
#[test]
fn siege_enters_with_chosen_opponent_protector_and_controller_may_attack_it() {
    let mut w = W::new(1, 4);
    let active = w.g.turn_plan.active;
    let opp_b = (active + 2) % 4;
    let siege = w.create_in(FRONTLINE_CARD, active, zone::hand(usize::from(active)));
    let brute = w.create_bf(BRUTE_CARD, active, 0, None);
    let d = w.advance_to_main1();
    let cast_code = code(class::CAST, cast::operand(siege.slot, 0, 0));
    let cast_idx = w
        .legal(&d)
        .iter()
        .position(|&c| c == cast_code)
        .expect("cast siege offered") as u16;
    let armed = gx_alloc::check::arm();
    let o = w.apply(&d, cast_idx);
    let Outcome::Decision(d) = w.until(o, |w, d| w.posing(d) == Some(FrameKind::Resolve)) else {
        panic!("expected Siege protector choice");
    };
    assert_eq!(d.seat, active);
    assert_eq!(d.kind, DecisionKind::Choose);
    assert_eq!(armed.disarm(), 0, "engine must not allocate");

    let list = w.legal(&d);
    assert!(!list.contains(&code(class::CHOOSE, u32::from(active))));
    assert!(list.contains(&code(class::CHOOSE, u32::from(opp_b))));

    let o = w.apply_code(&d, code(class::CHOOSE, u32::from(opp_b)));
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::Priority) else {
        panic!("expected priority after resolve");
    };
    assert_eq!(w.g.slots[siege.slot as usize].zone, zone::battlefield(4));
    assert_eq!(w.g.slots[siege.slot as usize].controller(), active);
    assert_eq!(w.protector(siege), Some(opp_b));

    let o = w.until(Outcome::Decision(d), |_, d| {
        d.kind == DecisionKind::DeclareAttackers
    });
    let Outcome::Decision(d) = o else {
        panic!("expected declare attackers");
    };
    let list = w.legal(&d);
    let atk_siege = code(
        class::ATTACK,
        combat_op(brute.slot, TARGET_OBJ + u32::from(siege.slot)),
    );
    assert!(
        list.contains(&atk_siege),
        "CR 310.9b: Siege controller may attack its own Siege"
    );
}

/// CR 310.9, 310.9a: a battle with no battle subtype enters with its
/// controller as protector without posing a choice.
#[test]
fn non_siege_battle_enters_with_controller_as_protector() {
    let mut w = W::new(2, 4);
    let active = w.g.turn_plan.active;
    let hold = w.create_in(HOLD_CARD, active, zone::hand(usize::from(active)));
    let d = w.advance_to_main1();
    let cast_code = code(class::CAST, cast::operand(hold.slot, 0, 0));
    let o = w.apply_code(&d, cast_code);
    let Outcome::Decision(d) = w.until(o, |w, d| {
        w.g.slots[hold.slot as usize].zone == zone::battlefield(4)
            && d.kind == DecisionKind::Priority
    }) else {
        panic!("expected priority after resolve");
    };
    assert_eq!(d.seat, active);
    assert_eq!(w.protector(hold), Some(active));
}

/// CR 310.9c, 310.9d: when a Siege is attacked by its controller, its
/// protector is the defending player and blocks for it.
#[test]
fn protector_is_defending_player_and_blocks_for_battle() {
    let mut w = W::new(3, 4);
    let active = w.g.turn_plan.active;
    let prot = (active + 2) % 4;
    let bystander = (active + 1) % 4;

    let brute = w.create_bf(BRUTE_CARD, active, 0, None);
    let siege = w.create_bf(FRONTLINE_CARD, active, 4, Some(prot));
    let guard = w.create_bf(GUARD_CARD, prot, 0, None);
    let other = w.create_bf(GUARD_CARD, bystander, 0, None);

    let o = w.step();
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareAttackers) else {
        panic!("expected declare attackers");
    };
    let atk_siege = code(
        class::ATTACK,
        combat_op(brute.slot, TARGET_OBJ + u32::from(siege.slot)),
    );
    let o = w.apply_code(&d, atk_siege);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) else {
        panic!("expected declare blockers");
    };
    assert_eq!(d.seat, prot, "CR 310.9d: protector is defending player");
    let list = w.legal(&d);
    let guard_block = code(class::BLOCK, combat_op(guard.slot, 0));
    let other_block = code(class::BLOCK, combat_op(other.slot, 0));
    assert!(list.contains(&guard_block));
    assert!(!list.contains(&other_block));
}

/// CR 310.11, 704.5x, 704.5y: when a Siege's protector leaves the game or
/// becomes its controller, SBA asks its controller to choose a legal opponent.
#[test]
fn sba_rechooses_protector_when_protector_leaves_or_becomes_controller() {
    let mut w = W::new(4, 4);
    let active = w.g.turn_plan.active;
    let prot = (active + 1) % 4;
    let next_prot = (active + 2) % 4;
    let last_prot = (active + 3) % 4;

    let siege = w.create_bf(FRONTLINE_CARD, active, 4, Some(prot));
    w.concede(prot);

    let Outcome::Decision(d) = w.step() else {
        panic!("expected SBA 704.5x choice");
    };
    assert_eq!(w.posing(&d), Some(FrameKind::Sba));
    assert_eq!(d.seat, active);
    let list = w.legal(&d);
    assert_eq!(
        list,
        {
            let mut v = vec![
                code(class::CHOOSE, u32::from(next_prot)),
                code(class::CHOOSE, u32::from(last_prot)),
            ];
            v.sort_unstable();
            v
        },
        "704.5x offers remaining live opponents"
    );
    let o = w.apply_code(&d, code(class::CHOOSE, u32::from(next_prot)));
    let Outcome::Decision(_) = w.until(o, |_, d| d.kind == DecisionKind::Priority) else {
        panic!("expected priority");
    };
    assert_eq!(w.protector(siege), Some(next_prot));

    // Now `next_prot` gains control of the Siege: protector == controller (704.5y).
    w.add_ce(next_prot, STEAL_ROUTINE, siege);
    let Outcome::Decision(d) = w.step() else {
        panic!("expected priority");
    };
    let o = w.apply(&d, 0);
    let Outcome::Decision(d) = w.until(o, |w, d| w.posing(d) == Some(FrameKind::Sba)) else {
        panic!("expected SBA 704.5y choice");
    };
    assert_eq!(d.seat, next_prot);
    let list = w.legal(&d);
    assert!(list.contains(&code(class::CHOOSE, u32::from(active))));
    assert!(list.contains(&code(class::CHOOSE, u32::from(last_prot))));
    assert!(!list.contains(&code(class::CHOOSE, u32::from(next_prot))));
    let o = w.apply_code(&d, code(class::CHOOSE, u32::from(active)));
    let Outcome::Decision(_) = w.until(o, |_, d| d.kind == DecisionKind::Priority) else {
        panic!("expected priority");
    };
    assert_eq!(w.protector(siege), Some(active));
}

/// CR 704.5x: a battle that IS being attacked does not re-choose a protector
/// during combat; once combat ends, SBA 704.5x fires.
#[test]
fn sba_does_not_rechoose_while_battle_is_being_attacked() {
    let mut w = W::new(5, 4);
    let active = w.g.turn_plan.active;
    let prot = (active + 1) % 4;
    let new_prot = (active + 2) % 4;

    let brute = w.create_bf(BRUTE_CARD, active, 0, None);
    let siege = w.create_bf(FRONTLINE_CARD, active, 4, Some(prot));

    let o = w.step();
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareAttackers) else {
        panic!("expected declare attackers");
    };
    let atk_siege = code(
        class::ATTACK,
        combat_op(brute.slot, TARGET_OBJ + u32::from(siege.slot)),
    );
    let o = w.apply_code(&d, atk_siege);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::Priority) else {
        panic!("expected declare-attackers priority");
    };
    let _ = d;

    // Protector leaves while the Siege is being attacked!
    w.concede(prot);
    assert_eq!(w.protector(siege), None, "CR 310.11: protector cleared");

    // Next decision must be Priority (NOT SBA protector re-choice while attacked).
    let Outcome::Decision(d) = w.step() else {
        panic!("expected priority during combat");
    };
    assert_eq!(
        d.kind,
        DecisionKind::Priority,
        "CR 704.5x: attacked battle waits until combat ends"
    );

    // Advance past combat: once no longer attacked, SBA 704.5x asks active seat.
    let Outcome::Decision(d) = w.until(Outcome::Decision(d), |w, d| {
        w.posing(d) == Some(FrameKind::Sba)
    }) else {
        panic!("expected SBA 704.5x after combat");
    };
    assert_eq!(d.seat, active);
    let o = w.apply_code(&d, code(class::CHOOSE, u32::from(new_prot)));
    let Outcome::Decision(_) = w.until(o, |_, d| d.kind == DecisionKind::Priority) else {
        panic!("expected priority");
    };
    assert_eq!(w.protector(siege), Some(new_prot));
}

/// CR 704.5x, 704.5y: when no legal opponent protector exists for a Siege,
/// SBA puts the Siege into its owner's graveyard.
#[test]
fn sba_bins_siege_when_no_legal_opponent_protector_exists() {
    let mut w = W::new(6, 2);
    let active = w.g.turn_plan.active;
    let opp = 1 - active;
    let siege = w.create_bf(FRONTLINE_CARD, active, 4, None);
    // Mark the sole opponent left so active has 0 legal opponents, then run the
    // SBA pass directly (before GameOver ends the game).
    w.em(Event::new(K::SeatLeaves, 0).with_b(1 << opp));

    let armed = gx_alloc::check::arm();
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        assert!(gx_core::control::sba::check(&mut cx).unwrap());
        while let Some(f) = cx.top().filter(|f| f.kind == FrameKind::Sba) {
            gx_core::control::sba::run(&mut cx, f).unwrap();
        }
    }
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        w.g.slots[siege.slot as usize].zone,
        zone::graveyard(usize::from(active)),
        "CR 704.5x: Siege with no legal protector goes to owner's graveyard"
    );
}

/// CR 310.9g, 400.7, D2, D6: protector survives losing the battle type,
/// clears on zone move (preserving commander bits), and survives rollback/fork.
#[test]
fn protector_survives_type_loss_clears_on_zone_move_and_rolls_back() {
    let mut w = W::new(7, 4);
    let active = w.g.turn_plan.active;
    let prot = (active + 2) % 4;
    let other_prot = (active + 3) % 4;

    let siege = w.create_bf(FRONTLINE_CARD, active, 4, Some(prot));
    // Mark as commander 0 to verify physical bits 0-1 are independent of protector bits 2-5.
    w.em(Event::new(K::Designate, 0)
        .with_a(siege.to_u32())
        .with_c(u32::from(designation::COMMANDER) | (1 << 8)));
    assert_eq!(w.g.slots[siege.slot as usize].cmdr & 3, 1);
    assert_eq!(w.protector(siege), Some(prot));

    // CR 310.9g: losing the battle type keeps the protector.
    w.add_ce(active, LOSE_TYPE_ROUTINE, siege);
    assert_eq!(w.protector(siege), Some(prot));

    // D6: open a mark, change protector, roll back, verify byte-exact restore.
    let mark = open_mark::<Full, dyn FullLog, St>(&mut *w.g, &*w.log).unwrap();
    w.set_protector(siege, other_prot);
    assert_eq!(w.protector(siege), Some(other_prot));
    assert_eq!(w.g.slots[siege.slot as usize].cmdr & 3, 1);
    rollback::<Full, dyn FullLog, St>(&mut *w.g, &mut *w.d, &mut *w.log, mark, &mut [], &[]).unwrap();
    assert_eq!(w.protector(siege), Some(prot));
    assert_eq!(w.g.slots[siege.slot as usize].cmdr & 3, 1);

    // CR 400.7, D20: zone move clears transient protector but keeps physical cmdr.
    w.em(Event::zone_move(
        0,
        siege.to_u32(),
        pack_dest(zone::graveyard(usize::from(active)), Pos::Top),
        Cause::Sba,
    ));
    assert_eq!(w.protector(siege), None);
    assert_eq!(w.g.slots[siege.slot as usize].cmdr & 3, 1);
}
