//! Engine signature-bit keyword consumers (CR 702.61, 702.73, 702.83, 702.25,
//! 702.21, 702.11d-g, 702.16j; Cloak ward {2} CR 701.58a). Every engine call
//! runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{
    ARTIFACT as TY_ARTIFACT, CREATURE as TY_CREATURE, ENCHANTMENT as TY_ENCHANTMENT,
    INSTANT as TY_INSTANT, SORCERY as TY_SORCERY,
};
use gx_core::act;
use gx_core::control::step::id as step_id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step, turn};
use gx_core::exec::zone_code;
use gx_core::legal::{class, code};
use gx_prog::filter::{Atom, Filter, FilterCx, atom, cmp};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as ProgOp;
use gx_prog::spell::{Ability, GENERIC, Pips, Spell, Target, Timing};
use gx_state::event::emit::{ce_flag, dur, record_to_words};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, mana};
use gx_state::journal::Full;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{
    Face, Filter as CeFilter, Op as CeOp, Part, Program, Static, face_down, layer,
};
use gx_view::chars::{self, PROTECTION_EVERYTHING, kw};
use gx_view::derive::{Buffer, PullCx};

type St = n4::Store;
type Dv = n4::Derived;

const HUSH: u16 = 1;
const SPARK: u16 = 2;
const STONE: u16 = 3;
const BELL: u16 = 4;
const KIN: u16 = 5;
const SQUIRE: u16 = 6;
const BEAR: u16 = 7;
const LANCER: u16 = 8;
const SENTRY: u16 = 9;
const WARDEN: u16 = 10;
const DART_ZERO: u16 = 11;
const DART_RED: u16 = 12;
const DART_WHITE: u16 = 13;
const DART_SORC: u16 = 14;
const SENTINEL_COL: u16 = 15;
const SENTINEL_TY: u16 = 16;
const AVATAR: u16 = 17;

const SUB_GOBLIN: u16 = 1;
const SUB_ELF: u16 = 2;
const SUB_FOREST: u16 = 3;
const SUB_FROG: u16 = 4;

const ROUTINE_REMOVE_ALL: u16 = 100;
const ROUTINE_REMOVE_HEXPROOF: u16 = 101;
const ROUTINE_SET_FROG: u16 = 102;

struct TestProg {
    noop: Vec<ProgOp>,
    destroy: Vec<ProgOp>,
    add_mana: Vec<ProgOp>,
    mana_consts: [u32; 1],
    gain_life: Vec<ProgOp>,
    tgt_creature: [Target; 1],
}

impl TestProg {
    fn new() -> Self {
        let mut noop = [ProgOp::ZERO; 4];
        let n_noop = assemble("RET", &mut noop).unwrap();
        let mut destroy = [ProgOp::ZERO; 4];
        let n_dest = assemble("DESTROY r0\nRET", &mut destroy).unwrap();
        let mut add_mana = [ProgOp::ZERO; 4];
        let n_mana = assemble("ADD_MANA ctx.controller, k0\nRET", &mut add_mana).unwrap();
        let mut gain_life = [ProgOp::ZERO; 4];
        let n_life = assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut gain_life).unwrap();
        Self {
            noop: noop[..n_noop].to_vec(),
            destroy: destroy[..n_dest].to_vec(),
            add_mana: add_mana[..n_mana].to_vec(),
            mana_consts: [mana::word(mana::key(0, 3, mana::GENERIC), 1)],
            gain_life: gain_life[..n_life].to_vec(),
            tgt_creature: [Target {
                zones: 1 << zone_code::BATTLEFIELD,
                types: TY_CREATURE,
                players: false,
                filter: Filter::ANY,
                gift_only: false,
                kicked_only: false,
            }],
        }
    }

    fn spell_def(&self, card: u16) -> Option<Spell<'_>> {
        let (ops, targets, timing) = match card {
            HUSH | SPARK => (self.noop.as_slice(), &[][..], Timing::Instant),
            DART_ZERO | DART_RED | DART_WHITE => (
                self.destroy.as_slice(),
                &self.tgt_creature[..],
                Timing::Instant,
            ),
            DART_SORC => (
                self.destroy.as_slice(),
                &self.tgt_creature[..],
                Timing::Sorcery,
            ),
            _ => return None,
        };
        Some(Spell {
            cost: [0; 8],
            additional: [0; 8],
            targets,
            ops,
            consts: &[],
            regs: 1,
            timing,
            routine: card,
            modes: 0,
            x: false,
            divide: 0,
            gift: false,
        })
    }
}

impl Program for TestProg {
    fn face(&self, card: u16, _face: u8) -> Face {
        let mut f = Face {
            name: u32::from(card),
            ..Face::default()
        };
        match card {
            HUSH => {
                f.types = TY_INSTANT;
                f.keywords = kw::SPLIT_SECOND;
            }
            SPARK | DART_ZERO => f.types = TY_INSTANT,
            STONE | BELL => f.types = TY_ARTIFACT,
            KIN => {
                f.types = TY_CREATURE;
                (f.power, f.toughness, f.keywords) = (2, 2, kw::CHANGELING);
            }
            SQUIRE => {
                f.types = TY_CREATURE;
                (f.power, f.toughness, f.keywords) = (2, 2, kw::EXALTED);
            }
            BEAR | SENTRY => {
                f.types = TY_CREATURE;
                (f.power, f.toughness) = (2, 2);
            }
            LANCER => {
                f.types = TY_CREATURE;
                (f.power, f.toughness, f.keywords) = (2, 2, kw::FLANKING);
            }
            WARDEN => {
                f.types = TY_CREATURE;
                (f.power, f.toughness, f.keywords) = (2, 2, kw::WARD);
            }
            DART_RED => {
                f.types = TY_INSTANT;
                f.colours = 1 << 3;
            }
            DART_WHITE => {
                f.types = TY_INSTANT;
                f.colours = 1 << 0;
            }
            DART_SORC => f.types = TY_SORCERY,
            SENTINEL_COL | SENTINEL_TY => {
                f.types = TY_CREATURE;
                (f.power, f.toughness, f.keywords) = (2, 2, kw::HEXPROOF_FROM);
            }
            AVATAR => {
                f.types = TY_CREATURE;
                (f.power, f.toughness, f.keywords) = (3, 3, kw::PROTECTION);
                f.protection = PROTECTION_EVERYTHING;
            }
            _ => f.types = TY_ENCHANTMENT,
        }
        f
    }

    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        if part != 0 {
            return None;
        }
        let (l, op, arg) = match routine {
            ROUTINE_REMOVE_ALL => (layer::L6, CeOp::RemoveAll, 0),
            ROUTINE_REMOVE_HEXPROOF => (layer::L6, CeOp::RemoveKeywords, kw::HEXPROOF),
            ROUTINE_SET_FROG => (layer::L4, CeOp::SetSubtypes, u64::from(SUB_FROG)),
            _ => return None,
        };
        Some(Part {
            ext: 0,
            layer: l,
            op,
            arg,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: CeFilter::SELF,
        })
    }

    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        self.spell_def(card)
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell_def(routine)
    }

    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        if i != 0 {
            return None;
        }
        let (mana_ab, ops, routine) = match card {
            STONE => (true, self.add_mana.as_slice(), 50),
            BELL => (false, self.gain_life.as_slice(), 51),
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_ab,
            effect: Spell {
                cost: [0; 8],
                additional: [0; 8],
                targets: &[],
                ops,
                consts: if mana_ab { &self.mana_consts } else { &[] },
                regs: 0,
                timing: Timing::Instant,
                routine,
                modes: 0,
                x: false,
                divide: 0,
                gift: false,
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        match routine {
            50 => self.ability(STONE, 0, 0),
            51 => self.ability(BELL, 0, 0),
            _ => None,
        }
    }

    fn basic_land_subtypes(&self) -> [u16; 5] {
        [0, 0, 0, 0, SUB_FOREST]
    }

    fn ward_cost(&self, card: u16, _: u8) -> Pips {
        let mut p = [0; 8];
        if card == WARDEN {
            p[GENERIC] = 2;
        }
        p
    }

    fn hexproof_from(&self, card: u16, _: u8) -> (u8, u16) {
        match card {
            SENTINEL_COL => (1 << 3, 0),
            SENTINEL_TY => (0, TY_INSTANT),
            _ => (0, 0),
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    next: u16,
}

impl World {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(7));
        g.header.seat_fields[0] = 2;
        for s in 0..2 {
            g.seats[s].life = 20;
        }
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            next: 0,
        }
    }

    fn with<R>(
        &mut self,
        prog: &TestProg,
        f: impl FnOnce(&mut Ctx<'_, '_, Full, (), St, StoreRng>) -> R,
    ) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, prog, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<Full, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn put(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(z, Pos::Top), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        let obj = emit::<Full, (), St>(&mut *self.g, &mut *self.d, &mut (), &ev, &[]).unwrap();
        // Pre-placed permanents are not summoning sick.
        self.g.slots[usize::from(obj.slot)].status &= !zone::status::SICK;
        obj
    }

    fn add_ce(&mut self, obj: ObjRef, routine: u16, l: u8, dur_kind: u8) {
        let mut rec = CeRecord {
            src: obj.to_u32(),
            until: 0,
            scope: obj.to_u32(),
            routine,
            part: 0,
            layer: l,
            dur_kind,
            regs: [0; 3],
            ..CeRecord::ZERO
        };
        rec.set_controller(0);
        rec.set_flags(ce_flag::LOCKED);
        let mut words = [0u16; gx_state::event::emit::RECORD_WORDS];
        record_to_words(&rec, &mut words);
        let k = (0..self.g.ce.len())
            .find(|&k| self.g.ce_free[k / 32] & (1 << (k % 32)) != 0)
            .unwrap();
        emit::<Full, (), St>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &Event::new(K::CeAdd, 0).with_c(k as u32),
            &words,
        )
        .unwrap();
    }

    fn add_mana(&mut self, seat: u8, n: u8) {
        let key = mana::key(0, 5, mana::GENERIC);
        let ev = Event::new(K::AddMana, 0)
            .with_seat(seat)
            .with_c(mana::word(key, n));
        emit::<Full, (), St>(&mut *self.g, &mut *self.d, &mut (), &ev, &[]).unwrap();
    }

    fn start_at(&mut self, prog: &TestProg, active: u8, st: u8) -> Decision {
        self.g.turn_plan.active = active;
        self.g.turn_plan.turn_no = 1;
        self.g.turn_plan.cursor = st;
        self.g.header.seat_fields
            [core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, active)] = active;
        self.with(prog, |cx| turn::enter(cx, st).unwrap());
        self.step(prog)
    }

    fn step(&mut self, prog: &TestProg) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, prog, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let out =
            step::<Full, (), St, StoreRng>(&mut *self.g, &mut *self.d, &mut (), &mut env).unwrap();
        assert_eq!(armed.disarm(), 0, "step allocated");
        match out {
            Outcome::Decision(d) => d,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn list(&mut self, prog: &TestProg, d: &Decision) -> Vec<u32> {
        let n = usize::from(d.count);
        (0..n)
            .map(|i| {
                self.with(prog, |cx| {
                    let f = cx.frame(d.frame).unwrap();
                    gx_core::legal::nth(cx, f, d.kind, i as u32).unwrap()
                })
            })
            .collect()
    }

    fn act_code(&mut self, prog: &TestProg, d: &Decision, want: u32) -> Decision {
        let codes = self.list(prog, d);
        let idx = codes
            .iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("code {want:#x} not in {codes:#x?}"));
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, prog, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let out = apply::<Full, (), St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut env,
            d.tag,
            idx as u16,
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0, "apply allocated");
        match out {
            Outcome::Decision(next) => next,
            other => panic!("expected decision, got {other:?}"),
        }
    }
}

/// CR 702.61a, 702.61b: split second suppresses casts and non-mana activations
/// while leaving mana abilities and pass legal, and rejects forced cast/activate.
#[test]
fn split_second_suppresses_cast_and_activate_allows_mana() {
    let prog = TestProg::new();
    let mut w = World::new();
    let n = 4;
    let hush = w.put(HUSH, 0, zone::hand(0));
    let spark = w.put(SPARK, 1, zone::hand(1));
    let stone = w.put(STONE, 1, zone::battlefield(n));
    let bell = w.put(BELL, 1, zone::battlefield(n));
    for s in 0..2 {
        for _ in 0..3 {
            w.put(BEAR, s, zone::library(usize::from(s)));
        }
    }
    let d = w.start_at(&prog, 0, step_id::MAIN1);
    let cast_hush = code(class::CAST, u32::from(hush.slot) << 8);
    let d = w.act_code(&prog, &d, cast_hush);
    let d = w.act_code(&prog, &d, code(class::PASS, 0));
    assert_eq!(d.seat, 1);

    let list = w.list(&prog, &d);
    let cast_spark = code(class::CAST, u32::from(spark.slot) << 8);
    let act_bell = code(class::ACTIVATE, u32::from(bell.slot) << 8);
    let act_stone = code(class::MANA, u32::from(stone.slot) << 8);
    assert!(!list.contains(&cast_spark));
    assert!(!list.contains(&act_bell));
    assert!(list.contains(&act_stone));

    // Mana ability succeeds; once split second resolves, spark & bell return.
    let d = w.act_code(&prog, &d, act_stone);
    let d = w.act_code(&prog, &d, code(class::PASS, 0));
    let d = w.act_code(&prog, &d, code(class::PASS, 0));
    let d = w.act_code(&prog, &d, code(class::PASS, 0));
    assert_eq!(d.seat, 1);
    let list = w.list(&prog, &d);
    assert!(list.contains(&cast_spark));
    assert!(list.contains(&act_bell));
}

/// CR 702.73a, 613.1d, 613.1f, 205.1a: changeling grants every creature subtype
/// in all zones, survives layer-6 ability removal, excludes non-creature types,
/// and is overridden by layer-4 `SetSubtypes`.
#[test]
fn changeling_all_zones_layers_and_non_creature_exclusion() {
    let prog = TestProg::new();
    let mut w = World::new();
    let n = 4;
    let bf = w.put(KIN, 0, zone::battlefield(n));
    let hand = w.put(KIN, 0, zone::hand(0));
    let gy = w.put(KIN, 0, zone::graveyard(0));
    let lib = w.put(KIN, 0, zone::library(0));

    let armed = gx_alloc::check::arm();
    chars::pull(&*w.g, &mut *w.d, &prog, &mut *w.x).unwrap();
    let v = Buffer::view(&*w.d);
    for obj in [bf, hand, gy, lib] {
        let e = chars::get(&v, usize::from(obj.slot)).unwrap();
        assert!(chars::has_subtype(&prog, &e, SUB_GOBLIN));
        assert!(chars::has_subtype(&prog, &e, SUB_ELF));
        assert!(!chars::has_subtype(&prog, &e, SUB_FOREST));
    }

    let mut goblin_filter = Filter::ANY;
    goblin_filter.atoms[0] = Atom {
        kind: atom::SUBTYPE,
        cmp: cmp::EQ,
        value: SUB_GOBLIN as i16,
        clauses: 0xff,
    };
    goblin_filter.atoms_n = 1;
    let goblin_filter = goblin_filter.with_needs();
    let e_bf = chars::get(&v, usize::from(bf.slot)).unwrap();
    let slot = w.g.regions().slots.get(usize::from(bf.slot));
    let cand = chars::candidate(&prog, &e_bf, bf.to_u32(), &goblin_filter, slot);
    assert!(gx_prog::filter::test(
        &goblin_filter,
        &cand,
        &FilterCx::default()
    ));

    // CR 613.1d before 613.1f: losing all abilities in layer 6 keeps all creature types.
    w.add_ce(bf, ROUTINE_REMOVE_ALL, layer::L6, dur::INDEFINITE);
    chars::pull(&*w.g, &mut *w.d, &prog, &mut *w.x).unwrap();
    let v = Buffer::view(&*w.d);
    let e_lost = chars::get(&v, usize::from(bf.slot)).unwrap();
    assert!(!chars::has(&e_lost, kw::CHANGELING));
    assert!(chars::has_subtype(&prog, &e_lost, SUB_GOBLIN));

    // CR 205.1a: layer-4 SetSubtypes overrides changeling to only Frog.
    w.add_ce(bf, ROUTINE_SET_FROG, layer::L4, dur::INDEFINITE);
    chars::pull(&*w.g, &mut *w.d, &prog, &mut *w.x).unwrap();
    let v = Buffer::view(&*w.d);
    let e_frog = chars::get(&v, usize::from(bf.slot)).unwrap();
    assert!(chars::has_subtype(&prog, &e_frog, SUB_FROG));
    assert!(!chars::has_subtype(&prog, &e_frog, SUB_GOBLIN));
    assert_eq!(armed.disarm(), 0);
}

/// CR 702.83a, 702.83b, 506.5: attacking with two creatures triggers no exalted.
#[test]
fn exalted_does_not_trigger_when_two_creatures_attack() {
    let prog = TestProg::new();
    let mut w = World::new();
    let n = 4;
    let sq = w.put(SQUIRE, 0, zone::battlefield(n));
    let bear = w.put(BEAR, 0, zone::battlefield(n));
    for s in 0..2 {
        for _ in 0..3 {
            w.put(BEAR, s, zone::library(usize::from(s)));
        }
    }
    let d = w.start_at(&prog, 0, step_id::BEGIN_COMBAT);
    let d = w.act_code(&prog, &d, code(class::PASS, 0));
    let d = w.act_code(&prog, &d, code(class::PASS, 0));
    assert_eq!(d.kind, DecisionKind::DeclareAttackers);
    let d = w.act_code(
        &prog,
        &d,
        code(class::ATTACK, (u32::from(sq.slot) << 12) | 1),
    );
    let d = w.act_code(
        &prog,
        &d,
        code(class::ATTACK, (u32::from(bear.slot) << 12) | 1),
    );
    assert_eq!(d.kind, DecisionKind::Priority);
    let r = w.g.regions();
    assert!(zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty());
    chars::pull(&*w.g, &mut *w.d, &prog, &mut *w.x).unwrap();
    let v = Buffer::view(&*w.d);
    assert_eq!(chars::power(&v, usize::from(sq.slot)), Some(2));
}

/// CR 702.25a: flanking gives -1/-1 until end of turn to a 2/2 non-flanking blocker.
#[test]
fn flanking_weakens_non_flanking_blocker_to_one_one() {
    let prog = TestProg::new();
    let mut w = World::new();
    let n = 4;
    let lancer = w.put(LANCER, 0, zone::battlefield(n));
    let sentry = w.put(SENTRY, 1, zone::battlefield(n));
    for s in 0..2 {
        for _ in 0..3 {
            w.put(BEAR, s, zone::library(usize::from(s)));
        }
    }
    let d = w.start_at(&prog, 0, step_id::BEGIN_COMBAT);
    let d = w.act_code(&prog, &d, code(class::PASS, 0));
    let d = w.act_code(&prog, &d, code(class::PASS, 0));
    let d = w.act_code(
        &prog,
        &d,
        code(class::ATTACK, (u32::from(lancer.slot) << 12) | 1),
    );
    let d = w.act_code(&prog, &d, code(class::PASS, 0));
    let d = w.act_code(&prog, &d, code(class::PASS, 0));
    assert_eq!(d.kind, DecisionKind::DeclareBlockers);
    let d = w.act_code(&prog, &d, code(class::BLOCK, u32::from(sentry.slot) << 12));
    let d = w.act_code(&prog, &d, code(class::PASS, 0));
    let _d = w.act_code(&prog, &d, code(class::PASS, 0));
    chars::pull(&*w.g, &mut *w.d, &prog, &mut *w.x).unwrap();
    let v = Buffer::view(&*w.d);
    assert_eq!(chars::power(&v, usize::from(sentry.slot)), Some(1));
    assert_eq!(chars::toughness(&v, usize::from(sentry.slot)), Some(1));
}

/// CR 702.21a, 701.58a: ward counters an opponent's spell when declined, lets
/// it resolve when paid, ignores the controller's own spell, and fires on a
/// cloaked face-down creature (`face_down::CLOAK` ward {2}).
#[test]
fn ward_pay_decline_own_and_cloak() {
    let prog = TestProg::new();
    let mut w = World::new();
    let n = 4;
    let warden = w.put(WARDEN, 1, zone::battlefield(n));
    let cloaked = w.put(BEAR, 1, zone::battlefield(n));
    emit::<Full, (), St>(
        &mut *w.g,
        &mut *w.d,
        &mut (),
        &Event::new(K::TurnFaceDown, 0)
            .with_a(cloaked.to_u32())
            .with_cause(face_down::CLOAK),
        &[],
    )
    .unwrap();
    let d_decline = w.put(DART_ZERO, 0, zone::hand(0));
    let d_cloak = w.put(DART_ZERO, 0, zone::hand(0));
    let d_own = w.put(DART_ZERO, 1, zone::hand(1));
    w.add_mana(0, 2);
    for s in 0..2 {
        for _ in 0..3 {
            w.put(BEAR, s, zone::library(usize::from(s)));
        }
    }

    let d = w.start_at(&prog, 0, step_id::MAIN1);

    // 1. Opponent has {2}, chooses 0 (decline) -> spell countered, warden lives.
    let d = w.act_code(&prog, &d, code(class::CAST, u32::from(d_decline.slot) << 8));
    let d = w.act_code(&prog, &d, code(class::CHOOSE, 16 + u32::from(warden.slot)));
    let d = w.act_code(&prog, &d, code(class::PASS, 0));
    let d = w.act_code(&prog, &d, code(class::PASS, 0));
    assert_eq!((d.kind, d.seat), (DecisionKind::Choose, 0));
    let d = w.act_code(&prog, &d, code(class::CHOOSE, 0));
    assert_eq!(
        w.g.slots[usize::from(warden.slot)].zone,
        zone::battlefield(n)
    );
    assert_eq!(
        w.g.slots[usize::from(d_decline.slot)].zone,
        zone::graveyard(0)
    );

    // 2. Cloaked creature (ward {2}): opponent pays {2} -> cloaked creature dies.
    let d = w.act_code(&prog, &d, code(class::CAST, u32::from(d_cloak.slot) << 8));
    let d = w.act_code(&prog, &d, code(class::CHOOSE, 16 + u32::from(cloaked.slot)));
    let d = w.act_code(&prog, &d, code(class::PASS, 0));
    let d = w.act_code(&prog, &d, code(class::PASS, 0));
    assert_eq!(d.kind, DecisionKind::Choose);
    let d = w.act_code(&prog, &d, code(class::CHOOSE, 1));
    let d = w.act_code(&prog, &d, code(class::PASS, 0));
    let d = w.act_code(&prog, &d, code(class::PASS, 0));
    assert_eq!(
        w.g.slots[usize::from(cloaked.slot)].zone,
        zone::graveyard(1)
    );

    // 3. Controller's own spell targeting their own ward creature: no ward trigger.
    let d = w.act_code(&prog, &d, code(class::PASS, 0));
    assert_eq!(d.seat, 1);
    let d = w.act_code(&prog, &d, code(class::CAST, u32::from(d_own.slot) << 8));
    let d = w.act_code(&prog, &d, code(class::CHOOSE, 16 + u32::from(warden.slot)));
    let d = w.act_code(&prog, &d, code(class::PASS, 0));
    let _d = w.act_code(&prog, &d, code(class::PASS, 0));
    assert_eq!(w.g.slots[usize::from(warden.slot)].zone, zone::graveyard(1));
}

/// CR 702.11d, 702.11e: hexproof-from-instant blocks instants but allows
/// sorceries; losing hexproof in layer 6 also removes hexproof-from-R.
#[test]
fn hexproof_from_type_and_losing_hexproof_removes_hexproof_from() {
    let prog = TestProg::new();
    let mut w = World::new();
    let n = 4;
    let sc = w.put(SENTINEL_COL, 1, zone::battlefield(n));
    let st = w.put(SENTINEL_TY, 1, zone::battlefield(n));
    let red = w.put(DART_RED, 0, zone::hand(0));
    let white = w.put(DART_WHITE, 0, zone::hand(0));
    let sorc = w.put(DART_SORC, 0, zone::hand(0));
    for s in 0..2 {
        for _ in 0..3 {
            w.put(BEAR, s, zone::library(usize::from(s)));
        }
    }

    let d = w.start_at(&prog, 0, step_id::MAIN1);
    let list = w.list(&prog, &d);
    // Red instant is blocked by both sc (hexproof from R) and st (hexproof from instant).
    assert!(!list.contains(&code(class::CAST, u32::from(red.slot) << 8)));
    // White instant can target sc (not st); sorcery can target both sc and st.
    assert!(list.contains(&code(class::CAST, u32::from(white.slot) << 8)));
    assert!(list.contains(&code(class::CAST, u32::from(sorc.slot) << 8)));
    let d_w = w.act_code(&prog, &d, code(class::CAST, u32::from(white.slot) << 8));
    let tgts_w = w.list(&prog, &d_w);
    assert!(tgts_w.contains(&code(class::CHOOSE, 16 + u32::from(sc.slot))));
    assert!(!tgts_w.contains(&code(class::CHOOSE, 16 + u32::from(st.slot))));

    // CR 702.11e: losing hexproof in layer 6 removes hexproof-from-R.
    let mut w2 = World::new();
    let sc2 = w2.put(SENTINEL_COL, 1, zone::battlefield(n));
    let red2 = w2.put(DART_RED, 0, zone::hand(0));
    for s in 0..2 {
        for _ in 0..3 {
            w2.put(BEAR, s, zone::library(usize::from(s)));
        }
    }
    let d0 = w2.start_at(&prog, 0, step_id::MAIN1);
    assert!(
        !w2.list(&prog, &d0)
            .contains(&code(class::CAST, u32::from(red2.slot) << 8))
    );
    w2.add_ce(sc2, ROUTINE_REMOVE_HEXPROOF, layer::L6, dur::INDEFINITE);
    chars::pull(&*w2.g, &mut *w2.d, &prog, &mut *w2.x).unwrap();
    let v = Buffer::view(&*w2.d);
    assert!(!chars::has(
        &chars::get(&v, usize::from(sc2.slot)).unwrap(),
        kw::HEXPROOF_FROM
    ));
    let mut w3 = World::new();
    let sc3 = w3.put(SENTINEL_COL, 1, zone::battlefield(n));
    let red3 = w3.put(DART_RED, 0, zone::hand(0));
    w3.add_ce(sc3, ROUTINE_REMOVE_HEXPROOF, layer::L6, dur::INDEFINITE);
    let d3 = w3.start_at(&prog, 0, step_id::MAIN1);
    assert!(
        w3.list(&prog, &d3)
            .contains(&code(class::CAST, u32::from(red3.slot) << 8))
    );
}

/// CR 702.16j: protection from everything prevents damage from a colourless source.
#[test]
fn protection_from_everything_prevents_colourless_damage() {
    let prog = TestProg::new();
    let mut w = World::new();
    let n = 4;
    let avatar = w.put(AVATAR, 0, zone::battlefield(n));
    let src = w.put(BEAR, 1, zone::battlefield(n));
    let armed = gx_alloc::check::arm();
    let mut pcx = PullCx::new(&prog, &mut *w.x);
    let dmg = Event::new(K::DamageDealt, 0)
        .with_a(src.to_u32())
        .with_b(avatar.to_u32())
        .with_c(5);
    act::act::<Full, (), St>(&mut *w.g, &mut *w.d, &mut (), &mut pcx, &[dmg], &[], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.slots[usize::from(avatar.slot)].damage, 0);
}
