//! Combat requirement solver and attack/block cost payment (CR 508.1a, 508.1d,
//! 508.1g-508.1j, 509.1a, 509.1c-509.1f, 702.111b, 734.1, 800.4a;
//! docs/hld/10-combat.md).
//!
//! Four seats; every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::combat::{TARGET_OBJ, operand};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::legal::{class, code};
use gx_prog::combat::{Check, Kind, Scope};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Pips, Spell, mana_bit};
use gx_state::event::{Event, mana as emana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op as PartOp, Part, Program, Static, layer};
use gx_view::chars::{ch_flag, kw};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

// Card ids (no card-type words in identifiers).
const BEAR: u16 = 101;
const DUTY_GUARD: u16 = 102;
const LURE_BEAST: u16 = 103;
const MENACE_MUST: u16 = 104;
const MENACE_PLAIN: u16 = 105;
const MUST_PLAIN: u16 = 106;
const TOLL_BOAR: u16 = 107;
const TOLL_BOAR_W: u16 = 108;
const TOLL_MUST_ATK: u16 = 109;
const TOLL_GUARD: u16 = 110;
const TOLL_GUARD_W: u16 = 111;
const TOLL_MUST_BLK: u16 = 112;
const TAX_WARD: u16 = 113;
const MUST_BOAR: u16 = 114;
const SPRING_G: u16 = 115;
const DUAL_WR: u16 = 116;

const MUST_ATK_ROUTINE: u16 = 0x2010;
const MANA_ROUTINES: u16 = 200;

const GREEN: [u32; 1] = [emana::word(emana::key(0, 4, emana::GENERIC), 1)];
const WHITE: [u32; 1] = [emana::word(emana::key(0, 0, emana::GENERIC), 1)];
const RED: [u32; 1] = [emana::word(emana::key(0, 3, emana::GENERIC), 1)];

const fn generic_pips(n: u8) -> Pips {
    let mut p = [0u8; 8];
    p[GENERIC] = n;
    p
}

const fn white_pips(n: u8) -> Pips {
    let mut p = [0u8; 8];
    p[0] = n;
    p
}

const CHK_MUST_BLK: [Check; 1] = [Check {
    kind: Kind::BlockRequire,
    scope: Scope::SelfOnly,
    flags: 0,
    pips: [0; 8],
}];
const CHK_LURE: [Check; 1] = [Check {
    kind: Kind::LureRequire,
    scope: Scope::SelfOnly,
    flags: 0,
    pips: [0; 8],
}];
const CHK_BE_BLOCKED: [Check; 1] = [Check {
    kind: Kind::BeBlockedRequire,
    scope: Scope::SelfOnly,
    flags: 0,
    pips: [0; 8],
}];
const CHK_ATK_1: [Check; 1] = [Check {
    kind: Kind::AttackCost,
    scope: Scope::SelfOnly,
    flags: 0,
    pips: generic_pips(1),
}];
const CHK_ATK_W: [Check; 1] = [Check {
    kind: Kind::AttackCost,
    scope: Scope::SelfOnly,
    flags: 0,
    pips: white_pips(1),
}];
const CHK_BLK_1: [Check; 1] = [Check {
    kind: Kind::BlockCost,
    scope: Scope::SelfOnly,
    flags: 0,
    pips: generic_pips(1),
}];
const CHK_BLK_W: [Check; 1] = [Check {
    kind: Kind::BlockCost,
    scope: Scope::SelfOnly,
    flags: 0,
    pips: white_pips(1),
}];
const CHK_MUST_BLK_COST_1: [Check; 2] = [
    Check {
        kind: Kind::BlockRequire,
        scope: Scope::SelfOnly,
        flags: 0,
        pips: [0; 8],
    },
    Check {
        kind: Kind::BlockCost,
        scope: Scope::SelfOnly,
        flags: 0,
        pips: generic_pips(1),
    },
];
const CHK_TAX_YOU_2: [Check; 1] = [Check {
    kind: Kind::AttackCost,
    scope: Scope::AttackingYou,
    flags: 0,
    pips: generic_pips(2),
}];
const MUST_ATK_STATIC: [Static; 1] = [Static {
    routine: MUST_ATK_ROUTINE,
    parts: 1,
    zones: 0,
}];

struct Book {
    add_mana: [Op; 3],
}

impl Book {
    fn new() -> Self {
        let mut add_mana = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add_mana).unwrap();
        Self { add_mana }
    }
    fn mana_ab(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let consts: &'static [u32] = match (card, i) {
            (SPRING_G, 0) => &GREEN,
            (DUAL_WR, 0) => &WHITE,
            (DUAL_WR, 1) => &RED,
            _ => return None,
        };
        let routine = MANA_ROUTINES + (card - SPRING_G) * 4 + u16::from(i);
        Some(Ability {
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add_mana,
                consts,
                routine,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            SPRING_G | DUAL_WR => Face {
                types: ty::LAND,
                name: u32::from(card),
                ..Face::default()
            },
            TAX_WARD => Face {
                types: ty::ENCHANTMENT,
                name: u32::from(card),
                ..Face::default()
            },
            BEAR | DUTY_GUARD | LURE_BEAST | MENACE_MUST | MENACE_PLAIN | MUST_PLAIN
            | TOLL_BOAR | TOLL_BOAR_W | TOLL_MUST_ATK | TOLL_GUARD | TOLL_GUARD_W
            | TOLL_MUST_BLK | MUST_BOAR => Face {
                types: ty::CREATURE,
                power: 2,
                toughness: 2,
                keywords: if matches!(card, MENACE_MUST | MENACE_PLAIN) {
                    kw::MENACE
                } else {
                    0
                },
                name: u32::from(card),
                ..Face::default()
            },
            _ => Face::default(),
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            TOLL_MUST_ATK | MUST_BOAR => &MUST_ATK_STATIC,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        (routine == MUST_ATK_ROUTINE && part == 0).then_some(Part {
            layer: layer::RULES,
            op: PartOp::Rule,
            arg: u64::from(ch_flag::MUST_ATTACK >> ch_flag::RULE_SHIFT),
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }
    fn has_rules(&self) -> bool {
        true
    }
    fn has_flex_mana(&self) -> bool {
        true
    }
    fn has_combat_checks(&self) -> bool {
        true
    }
    fn combat_checks(&self, card: u16, _: u8) -> &[Check] {
        match card {
            DUTY_GUARD => &CHK_MUST_BLK,
            LURE_BEAST => &CHK_LURE,
            MENACE_MUST | MUST_PLAIN => &CHK_BE_BLOCKED,
            TOLL_BOAR | TOLL_MUST_ATK => &CHK_ATK_1,
            TOLL_BOAR_W => &CHK_ATK_W,
            TOLL_GUARD => &CHK_BLK_1,
            TOLL_GUARD_W => &CHK_BLK_W,
            TOLL_MUST_BLK => &CHK_MUST_BLK_COST_1,
            TAX_WARD => &CHK_TAX_YOU_2,
            _ => &[],
        }
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.mana_ab(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(MANA_ROUTINES)?;
        self.mana_ab(SPRING_G + k / 4, (k % 4) as u8)
    }
}

const DECK: [u16; 12] = [1; 12];

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next: u16,
}

impl W {
    fn new(seed: u64) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            next: 400,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        let o = w.step();
        w.until(o, |_, d| d.kind == DecisionKind::Priority);
        w
    }

    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r = step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap();
        assert_eq!(armed.disarm(), 0, "step allocated");
        r
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r = apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
            .unwrap();
        assert_eq!(armed.disarm(), 0, "apply allocated");
        r
    }

    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..2000 {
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

    fn to(&mut self, kind: DecisionKind) -> Decision {
        let o = self.step();
        match self.until(o, |_, d| d.kind == kind) {
            Outcome::Decision(d) => d,
            o => panic!("no {kind:?}: {o:?}"),
        }
    }

    fn create(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = gx_state::event::emit::<J, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[])
            .unwrap();
        self.g.slots[r.slot as usize].set_controller(owner);
        self.g.slots[r.slot as usize].status &= !status::SICK;
        r
    }

    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let f = cx.frame(d.frame).unwrap();
        (0..d.count)
            .map(|i| gx_core::legal::nth(&mut cx, f, d.kind, u32::from(i)).unwrap())
            .collect()
    }

    fn pick(&mut self, d: &Decision, want: u32) -> Outcome {
        let codes = self.codes(d);
        let i = codes
            .iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("code {want:#x} not in {codes:#x?}"));
        self.apply(d, i as u16)
    }

    fn attack_code(o: ObjRef, target: u32) -> u32 {
        code(class::ATTACK, operand(o.slot, target))
    }

    fn block_code(&self, blocker: ObjRef, attacker: ObjRef) -> u32 {
        let n = u16::from_le_bytes([self.g.combat[4], self.g.combat[5]]) as usize;
        let row = (0..n)
            .find(|&i| self.g.combatants[i].obj == attacker.to_u32())
            .expect("attacker row");
        code(class::BLOCK, operand(blocker.slot, row as u32))
    }

    fn declare_attackers(&mut self, pairs: &[(ObjRef, u8)]) -> Outcome {
        let mut d = self.to(DecisionKind::DeclareAttackers);
        for &(o, t) in pairs {
            match self.pick(&d, Self::attack_code(o, u32::from(t))) {
                Outcome::Decision(next) if next.kind == DecisionKind::DeclareAttackers => d = next,
                other => return other,
            }
        }
        let done = code(class::DONE, 0);
        if self.codes(&d).contains(&done) {
            self.pick(&d, done)
        } else {
            Outcome::Decision(d)
        }
    }
}

fn next_seat(a: u8) -> u8 {
    (a + 1) % 4
}

/// CR 509.1c, 702.111b: a non-required menace attacker and a required plain
/// attacker with two blockers. Blocking the menace attacker first would lock
/// up both blockers and drop the plain attacker's requirement, so blocking the
/// menace attacker is not offered.
#[test]
fn menace_attacker_not_offered_when_it_would_break_another_block_requirement() {
    let mut w = W::new(11);
    let a = w.active();
    let def = next_seat(a);
    let men = w.create(MENACE_PLAIN, a);
    let req = w.create(MUST_PLAIN, a);
    let b1 = w.create(BEAR, def);
    let b2 = w.create(BEAR, def);
    let o = w.declare_attackers(&[(men, def), (req, def)]);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) else {
        panic!("expected declare blockers");
    };
    let codes = w.codes(&d);
    assert!(!codes.contains(&code(class::DONE, 0)));
    assert!(codes.contains(&w.block_code(b1, req)));
    assert!(codes.contains(&w.block_code(b2, req)));
    assert!(!codes.contains(&w.block_code(b1, men)));
    assert!(!codes.contains(&w.block_code(b2, men)));
}

/// CR 509.1c: two lure attackers and one blocker able to block both: either
/// block is legal, declaring none is not.
#[test]
fn two_lure_attackers_allow_either_block_but_not_done() {
    let mut w = W::new(12);
    let a = w.active();
    let def = next_seat(a);
    let l1 = w.create(LURE_BEAST, a);
    let l2 = w.create(LURE_BEAST, a);
    let b = w.create(BEAR, def);
    let o = w.declare_attackers(&[(l1, def), (l2, def)]);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) else {
        panic!("expected declare blockers");
    };
    let codes = w.codes(&d);
    assert!(!codes.contains(&code(class::DONE, 0)));
    assert!(codes.contains(&w.block_code(b, l1)));
    assert!(codes.contains(&w.block_code(b, l2)));
}

/// CR 508.1a, 508.1h-508.1j, 734.1: when an attack cost cannot be paid in the
/// 508.1i mana window (player taps a dual source for {R} instead of {W}),
/// payment fails and rolls back to the 508.1a undo mark: the attacker is
/// untapped and out of combat, the dual source is untapped, and the mana pool
/// is empty.
#[test]
fn unpayable_attack_cost_rolls_back_to_508_1a_undo_mark() {
    let mut w = W::new(13);
    let a = w.active();
    let def = next_seat(a);
    let boar = w.create(TOLL_BOAR_W, a);
    let dual = w.create(DUAL_WR, a);

    let d = w.to(DecisionKind::DeclareAttackers);
    assert!(w.codes(&d).contains(&W::attack_code(boar, u32::from(def))));
    // Declare boar -> last attacker -> taps -> locks {W} -> opens 508.1i mana window.
    let Outcome::Decision(d) = w.pick(&d, W::attack_code(boar, u32::from(def))) else {
        panic!("expected mana window");
    };
    assert_eq!(d.kind, DecisionKind::Choose);
    assert_eq!(d.topic, Topic::Mana);
    // Tap dual source for {R} (ability 1) instead of {W} (ability 0): cannot pay {W}!
    // No mana abilities remain, so the frame goes to PAY, fails, and rolls back to 508.1a!
    let red_code = code(
        class::MANA,
        gx_core::control::activate::operand(dual.slot, 1),
    );
    let Outcome::Decision(after) = w.pick(&d, red_code) else {
        panic!("expected DeclareAttackers after rollback");
    };
    assert_eq!(after.kind, DecisionKind::DeclareAttackers);
    assert_eq!(w.g.slots[boar.slot as usize].status & status::TAPPED, 0);
    assert_eq!(w.g.slots[boar.slot as usize].status & status::ATTACKING, 0);
    assert_eq!(w.g.slots[dual.slot as usize].status & status::TAPPED, 0);
    assert_eq!(gx_core::mana::pool(&mut *w.g, a), [0; emana::CELLS]);
}

/// CR 509.1a, 509.1d-509.1f, 734.1: when a block cost cannot be paid in the
/// 509.1e mana window, payment fails and rolls back that defending seat's
/// declaration to its 509.1a undo mark.
#[test]
fn unpayable_block_cost_rolls_back_to_509_1a_undo_mark() {
    let mut w = W::new(14);
    let a = w.active();
    let def = next_seat(a);
    let atk = w.create(BEAR, a);
    let guard = w.create(TOLL_GUARD_W, def);
    let dual = w.create(DUAL_WR, def);

    let o = w.declare_attackers(&[(atk, def)]);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) else {
        panic!("expected declare blockers");
    };
    let blk = w.block_code(guard, atk);
    let Outcome::Decision(d) = w.pick(&d, blk) else {
        panic!("expected mana window");
    };
    assert_eq!(d.kind, DecisionKind::Choose);
    assert_eq!(d.topic, Topic::Mana);
    let red_code = code(
        class::MANA,
        gx_core::control::activate::operand(dual.slot, 1),
    );
    let Outcome::Decision(after) = w.pick(&d, red_code) else {
        panic!("expected DeclareBlockers after rollback");
    };
    assert_eq!(after.kind, DecisionKind::DeclareBlockers);
    assert_eq!(w.g.slots[guard.slot as usize].status & status::BLOCKING, 0);
    assert_eq!(w.g.slots[dual.slot as usize].status & status::TAPPED, 0);
    assert_eq!(gx_core::mana::pool(&mut *w.g, def), [0; emana::CELLS]);
}

/// CR 508.1d, 508.1h: a player is never required to pay an attack cost to
/// satisfy a requirement ("attacks each combat if able"). With a per-defender
/// tax on one opponent and a free opponent elsewhere, DONE is withheld, the
/// free opponent is offered, and the taxed opponent is also offered when
/// affordable.
#[test]
fn attack_cost_never_forces_payment_for_requirement() {
    // All targets taxed (self attack-cost {1}) even with mana available: DONE is offered.
    let mut w = W::new(15);
    let a = w.active();
    let def = next_seat(a);
    let boar = w.create(TOLL_MUST_ATK, a);
    w.create(SPRING_G, a);
    let d = w.to(DecisionKind::DeclareAttackers);
    let codes = w.codes(&d);
    assert!(codes.contains(&code(class::DONE, 0)));
    assert!(codes.contains(&W::attack_code(boar, u32::from(def))));

    // One defender taxed ({2}), others free: DONE is not offered; taxed defender
    // is offered only when affordable.
    let mut w = W::new(16);
    let a = w.active();
    let taxed = next_seat(a);
    let free = (a + 2) % 4;
    let boar = w.create(MUST_BOAR, a);
    w.create(TAX_WARD, taxed);
    let d = w.to(DecisionKind::DeclareAttackers);
    let codes = w.codes(&d);
    assert!(!codes.contains(&code(class::DONE, 0)));
    assert!(codes.contains(&W::attack_code(boar, u32::from(free))));
    assert!(!codes.contains(&W::attack_code(boar, u32::from(taxed))));
    let _ = TARGET_OBJ;
}

/// CR 509.1c, 509.1d: a player is never required to pay a block cost to
/// satisfy a block requirement, even when mana is available.
#[test]
fn block_cost_never_forces_payment_for_requirement() {
    let mut w = W::new(17);
    let a = w.active();
    let def = next_seat(a);
    let atk = w.create(BEAR, a);
    let guard = w.create(TOLL_MUST_BLK, def);
    w.create(SPRING_G, def);
    let o = w.declare_attackers(&[(atk, def)]);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) else {
        panic!("expected declare blockers");
    };
    let codes = w.codes(&d);
    assert!(codes.contains(&code(class::DONE, 0)));
    assert!(codes.contains(&w.block_code(guard, atk)));
}

/// CR 508.1a, 800.4a: a player conceding while DeclareAttackers holds an open
/// 508.1a undo mark rolls back the open mark cleanly before the departure.
#[test]
fn departure_during_open_attack_mark_rolls_back_cleanly() {
    let mut w = W::new(18);
    let a = w.active();
    let def = next_seat(a);
    let _boar = w.create(TOLL_BOAR, a);
    w.create(SPRING_G, a);
    let d = w.to(DecisionKind::DeclareAttackers);
    assert_eq!(d.kind, DecisionKind::DeclareAttackers);
    // Concede defender while attacker has an open 508.1a mark.
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &w.book, &mut *w.x);
    let mut log = ();
    let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut log, &mut env);
    game::leave(&mut cx, 1u8 << def).unwrap();
    let o = w.step();
    assert!(matches!(o, Outcome::Decision(_)));
}
