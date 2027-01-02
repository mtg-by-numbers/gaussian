//! Zero-allocation regression tests for granted mana abilities, life-cost mana
//! abilities within seat life budget, and `cast_admit` for activations,
//! face-down casts, and changeling casts (CR 106.6, 113.10a, 119.4, 119.8,
//! 601.2g, 602.2b, 605.3a, 702.73a, 708.2a; Part of #3776).

use std::mem::offset_of;

use gx_compile::layout::types;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, Topic, activate, frame_at};
use gx_oracle::canon::{act, owner_flag, pack};
use gx_prog::casting::{self, Casting};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg};
use gx_state::event::{EmitStore, Event, EventKind, mana as unit};
use gx_state::journal::NoJournal;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{self as ce, Face, Program, Static, features::Features, layer};
use gx_view::chars::{self, kw};
use gx_view::repl_index::{self, ReplDef};

use super::super::{CanonSession, FollowLog, PayScript, St};
use super::tests::{EdgeBoard, with_book_cast};
use crate::canon_state::CountingRng;

const SP_WW: u16 = 2;
const SP_1W: u16 = 3;
const SP_CH: u16 = 5;
const SP_FD: u16 = 6;
const FILLER: u16 = 7;
const VANILLA: u16 = 10;
/// Enchantments: artifacts you control have "{1}: nothing", one ability each.
const LEND_A: u16 = 8;
const LEND_B: u16 = 9;
const R_A: u16 = 0x6108;
const R_B: u16 = 0x6109;
const GRANT_G: u16 = 11;
const GRANT_C3: u16 = 12;
const PAIN_CW2: u16 = 14;
const PLAIN_W: u16 = 15;
const ART_ACT: u16 = 16;
const ART_LAND: u16 = 17;
const SUB_LAND: u16 = 18;
const CR_LAND: u16 = 19;
const SP_CONVOKE: u16 = 20;
const SP_CONVOKE_WG: u16 = 21;
const SP_IMPROVISE: u16 = 22;
const SP_IMPROVISE_C: u16 = 23;
const SP_DELVE: u16 = 24;
const CR_GREEN: u16 = 25;
const CR_WHITE_G: u16 = 26;
const LAND_G: u16 = 27;
const LAND_B: u16 = 28;
const SIG_UB: u16 = 29;
const SIG_WU: u16 = 30;
const FILT: u16 = 31;
const PRISM: u16 = 32;
const ONCE_F: u16 = 33;
const TREAS: u16 = 34;
const SAC2: u16 = 35;
const SNOW_D: u16 = 36;
const SP_1UB: u16 = 37;
const SP_2WW: u16 = 38;
const SP_B: u16 = 39;
const SP_S: u16 = 40;
const SP_1: u16 = 41;
const SP_2: u16 = 42;
const SP_W: u16 = 43;
const SP_WU: u16 = 44;
/// `{C}`, or `{W}` or `{U}` with 1 damage to its controller.
const PAIN_D: u16 = 45;
const LAND_U: u16 = 46;
/// `{W}` for 2 life, then `{C}`: the painful ability is printed first.
const PAIN_2WC: u16 = 47;
const G1: [u8; 8] = [0, 0, 0, 0, 0, 0, 0, 1];
const SUB_KIN: u16 = 19;
const R_G: u16 = 0x6101;
const R_C3: u16 = 0x6102;
const LIFE_2: &[Leg] = &[Leg {
    kind: leg::LIFE,
    n: 2,
    filter: Filter::ANY,
}];

const fn mw(c: u8, t: u8, n: u8) -> u32 {
    unit::word(unit::key(c, t, unit::GENERIC), n)
}

struct PlanBook {
    ret: [Op; 1],
    add: [Op; 2],
    add2: [Op; 3],
    hurt: [Op; 3],
}

impl PlanBook {
    fn new() -> Self {
        let (mut ret, mut add, mut add2) = ([Op::ZERO; 1], [Op::ZERO; 2], [Op::ZERO; 3]);
        assemble("RET", &mut ret).unwrap();
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let s2 = "ADD_MANA ctx.controller, k0\nADD_MANA ctx.controller, k1\nRET";
        assemble(s2, &mut add2).unwrap();
        let mut hurt = [Op::ZERO; 3];
        let sh = "ADD_MANA ctx.controller, k0\nDEAL_DAMAGE ctx.self, ctx.controller, #1\nRET";
        assemble(sh, &mut hurt).unwrap();
        Self {
            ret,
            add,
            add2,
            hurt,
        }
    }
    fn abx<'a>(
        &'a self,
        cs: &'a [u32],
        (t, lg, c): (bool, &'static [Leg], [u8; 8]),
        r: u16,
    ) -> Ability<'a> {
        let mut a = self.ab(cs, false, c, r);
        (a.tap, a.costs) = (t, lg);
        if cs.len() > 1 {
            a.effect.ops = &self.add2;
        }
        a
    }
    fn hurting<'a>(&'a self, cs: &'a [u32], r: u16) -> Ability<'a> {
        let mut a = self.ab(cs, false, [0; 8], r);
        a.effect.ops = &self.hurt;
        a
    }
    fn ab<'a>(&'a self, consts: &'a [u32], life: bool, cost: [u8; 8], r: u16) -> Ability<'a> {
        let mana = !consts.is_empty();
        let ops: &[Op] = if mana { &self.add } else { &self.ret };
        let costs = if life { LIFE_2 } else { &[] };
        let effect = Spell {
            ops,
            consts,
            timing: Timing::Instant,
            routine: r,
            ..Spell::EMPTY
        };
        Ability {
            cost,
            tap: true,
            mana,
            costs,
            effect,
            ..Ability::default()
        }
    }
}

impl Program for PlanBook {
    fn face(&self, c: u16, _: u8) -> Face {
        let (types, keywords, pt) = match c {
            SP_WW | SP_1W | SP_CONVOKE | SP_CONVOKE_WG | SP_IMPROVISE | SP_IMPROVISE_C
            | SP_DELVE => (types::INSTANT, 0, 0),
            SP_1UB..=SP_WU => (types::INSTANT, 0, 0),
            SP_CH => (types::CREATURE, kw::CHANGELING, 2),
            SP_FD | ART_ACT | FILLER | SIG_UB | SIG_WU | PRISM | TREAS => (types::ARTIFACT, 0, 0),
            VANILLA | CR_GREEN | CR_WHITE_G | ONCE_F => (types::CREATURE, 0, 1),
            GRANT_G | GRANT_C3 | LEND_A | LEND_B => (types::ENCHANTMENT, 0, 0),
            _ => (types::LAND, 0, 0),
        };
        Face {
            types,
            supertypes: if c == SNOW_D { 1 << 3 } else { 0 },
            colours: match c {
                CR_GREEN => 1 << 4,
                CR_WHITE_G => 1,
                _ => 0,
            },
            keywords,
            power: pt,
            toughness: pt,
            name: u32::from(c),
            ..Face::default()
        }
    }
    fn subtypes(&self, c: u16, _: u8) -> gx_prog::filter::Subtypes {
        if c == SP_FD {
            [SUB_KIN, 0, 0, 0, 0, 0]
        } else {
            [0; gx_prog::filter::SUBTYPE_CELLS]
        }
    }
    fn subtype_types(&self, id: u16) -> u16 {
        if id == SUB_KIN { types::CREATURE } else { 0 }
    }
    fn mana_only(&self) -> &[gx_prog::mana_only::Row] {
        const KIN: gx_prog::filter::Filter = {
            let mut f = gx_prog::mana_only::of_subtype(SUB_KIN);
            f.clauses[0].mask = (types::CREATURE as u128) << gx_prog::filter::sig::TYPES;
            f.clauses[0].want = f.clauses[0].mask;
            f.n = 1;
            f
        };
        const { &[gx_prog::mana_only::Row::spells(KIN)] }
    }
    fn features(&self) -> Features {
        Features {
            faces: true,
            flex_mana: true,
            ..Features::NONE
        }
    }
    fn has_face_down_cast(&self, c: u16) -> bool {
        c == SP_FD
    }
    fn has_restricted_mana(&self) -> bool {
        true
    }
    fn has_repl_defs(&self) -> bool {
        true
    }
    fn repl_defs(&self, c: u16, _: u8) -> &[ReplDef] {
        if c != ART_LAND {
            return &[];
        }
        const {
            &[ReplDef {
                kind: EventKind::LoseLife,
                zq: 0,
                qualifier: 0,
                class: repl_index::class::CANT,
                flags: 0,
                routine: repl_index::routine::code(repl_index::routine::DROP, 0),
                affected: repl_index::filter::YOU,
                source: repl_index::filter::ANY,
            }]
        }
    }
    fn statics(&self, c: u16, _: u8) -> &[Static] {
        const fn lent(routine: u16) -> Static {
            Static {
                routine,
                parts: 1,
                zones: 0,
            }
        }
        match c {
            LEND_A => const { &[lent(R_A)] },
            LEND_B => const { &[lent(R_B)] },
            GRANT_G => {
                const {
                    &[Static {
                        routine: R_G,
                        parts: 1,
                        zones: 0,
                    }]
                }
            }
            GRANT_C3 => {
                const {
                    &[Static {
                        routine: R_C3,
                        parts: 1,
                        zones: 0,
                    }]
                }
            }
            _ => &[],
        }
    }
    fn part(&self, r: u16, part: u8) -> Option<ce::Part> {
        (part == 0 && matches!(r, R_G | R_C3 | R_A | R_B)).then(|| ce::Part {
            layer: layer::L6,
            op: ce::Op::GrantActivated,
            arg: u64::from(r),
            ext: 0,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: ce::Filter {
                types_any: if matches!(r, R_A | R_B) {
                    types::ARTIFACT
                } else {
                    types::CREATURE
                },
                ctl: ce::Rel::You,
                ..Default::default()
            },
        })
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, c: u16, _: u8) -> &[Casting] {
        const CV: &[Casting] = &[Casting {
            flags: casting::flag::TAP_PAY,
            pips: [1, 1, 1, 1, 1, 0, 0, 1],
            per_types: types::CREATURE,
            ..Casting::NONE
        }];
        const IM: &[Casting] = &[Casting {
            flags: casting::flag::TAP_PAY,
            pips: [0, 0, 0, 0, 0, 0, 0, 1],
            per_types: types::ARTIFACT,
            ..Casting::NONE
        }];
        const DL: &[Casting] = &[Casting {
            flags: casting::flag::DELVE,
            ..Casting::NONE
        }];
        match c {
            SP_CONVOKE | SP_CONVOKE_WG => CV,
            SP_IMPROVISE | SP_IMPROVISE_C => IM,
            SP_DELVE => DL,
            _ => &[],
        }
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let (cost, timing) = match c {
            SP_WW => ([2, 0, 0, 0, 0, 0, 0, 0], Timing::Instant),
            SP_1W => ([1, 0, 0, 0, 0, 0, 0, 1], Timing::Instant),
            SP_CH => ([0, 0, 0, 0, 1, 0, 0, 0], Timing::Sorcery),
            SP_FD => ([0, 0, 0, 0, 0, 0, 0, 9], Timing::Sorcery),
            SP_CONVOKE => ([0, 0, 0, 0, 1, 0, 0, 2], Timing::Instant),
            SP_CONVOKE_WG => ([1, 0, 0, 0, 1, 0, 0, 0], Timing::Instant),
            SP_IMPROVISE => ([1, 0, 0, 0, 0, 0, 0, 2], Timing::Instant),
            SP_IMPROVISE_C => ([0, 0, 0, 0, 0, 1, 0, 1], Timing::Instant),
            SP_DELVE => ([0, 0, 1, 0, 0, 0, 0, 3], Timing::Instant),
            SP_1UB => ([0, 1, 1, 0, 0, 0, 0, 1], Timing::Instant),
            SP_2WW => ([2, 0, 0, 0, 0, 0, 0, 2], Timing::Instant),
            SP_B => ([0, 0, 1, 0, 0, 0, 0, 0], Timing::Instant),
            SP_S => ([0, 0, 0, 0, 0, 0, 1, 1], Timing::Instant),
            SP_1 => ([0, 0, 0, 0, 0, 0, 0, 1], Timing::Instant),
            SP_2 => ([0, 0, 0, 0, 0, 0, 0, 2], Timing::Instant),
            SP_W => ([1, 0, 0, 0, 0, 0, 0, 0], Timing::Instant),
            SP_WU => ([1, 1, 0, 0, 0, 0, 0, 0], Timing::Instant),
            _ => return None,
        };
        Some(Spell {
            cost,
            timing,
            ops: &self.ret,
            routine: c,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(r, 0)
    }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let r = 0x6200 + 4 * c + u16::from(i);
        Some(match (c, i) {
            (PAIN_CW2, 0) => self.ab(const { &[mw(0, 5, 1)] }, false, [0; 8], r),
            (PAIN_CW2, 1) => self.ab(const { &[mw(0, 0, 1)] }, true, [0; 8], r),
            (PLAIN_W, 0) => self.ab(const { &[mw(0, 0, 1)] }, false, [0; 8], r),
            (ART_ACT, 0) => self.ab(&[], false, [0, 0, 0, 0, 0, 0, 0, 1], r),
            (ART_LAND, 0) => self.ab(const { &[mw(3, 5, 1)] }, false, [0; 8], r),
            (SUB_LAND, 0) => self.ab(const { &[mw(64, 4, 1)] }, false, [0; 8], r),
            (CR_LAND, 0) => self.ab(const { &[mw(16, 5, 1)] }, false, [0; 8], r),
            (CR_WHITE_G, 0) | (LAND_G, 0) => self.ab(const { &[mw(0, 4, 1)] }, false, [0; 8], r),
            (LAND_B, 0) => self.ab(const { &[mw(0, 2, 1)] }, false, [0; 8], r),
            (SIG_UB, 0) => self.abx(const { &[mw(0, 1, 1), mw(0, 2, 1)] }, (true, &[], G1), r),
            (SIG_WU, 0) => self.abx(const { &[mw(0, 0, 1), mw(0, 1, 1)] }, (true, &[], G1), r),
            (FILT, 0) => self.ab(const { &[mw(0, 5, 1)] }, false, [0; 8], r),
            (FILT, 1) => self.ab(const { &[mw(0, 0, 1)] }, false, G1, r),
            (FILT, 2) => self.ab(const { &[mw(0, 2, 1)] }, false, G1, r),
            (PRISM, 0) => self.abx(const { &[mw(0, 2, 1)] }, (false, &[], G1), r),
            (ONCE_F, 0) => self.abx(const { &[mw(0, 2, 1)] }, (false, ONCE_L, G1), r),
            (TREAS, 0) => self.abx(const { &[mw(0, 0, 1)] }, (true, SAC_L, [0; 8]), r),
            (SAC2, 0) => self.ab(const { &[mw(0, 4, 1)] }, false, [0; 8], r),
            (SAC2, 1) => self.abx(const { &[mw(0, 4, 2)] }, (true, SAC_L, [0; 8]), r),
            (PAIN_D, 0) => self.ab(const { &[mw(0, 5, 1)] }, false, [0; 8], r),
            (PAIN_D, 1) => self.hurting(const { &[mw(0, 0, 1)] }, r),
            (PAIN_D, 2) => self.hurting(const { &[mw(0, 1, 1)] }, r),
            (LAND_U, 0) => self.ab(const { &[mw(0, 1, 1)] }, false, [0; 8], r),
            (PAIN_2WC, 0) => self.ab(const { &[mw(0, 0, 1)] }, true, [0; 8], r),
            (PAIN_2WC, 1) => self.ab(const { &[mw(0, 5, 1)] }, false, [0; 8], r),
            (SNOW_D, 0) => self.ab(const { &[mw(0, 1, 1)] }, false, [0; 8], r),
            (SNOW_D, 1) => self.ab(const { &[mw(0, 2, 1)] }, false, [0; 8], r),
            _ => return None,
        })
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        match r {
            R_A | R_B => Some(self.ab(&[], false, G1, r)),
            R_G => Some(self.ab(const { &[mw(0, 4, 1)] }, false, [0; 8], r)),
            R_C3 => Some(self.ab(const { &[mw(0, 5, 3)] }, false, [1, 0, 0, 0, 0, 0, 0, 0], r)),
            _ => r
                .checked_sub(0x6200)
                .and_then(|x| self.ability(x / 4, 0, (x % 4) as u8)),
        }
    }
}

fn noop<T>(_: &mut CanonSession<'_, PlanBook>, _: &T) {}

fn run(
    (sp, cards, act): (u16, &[u16], bool),
    want: &[bool],
    pre: impl FnOnce(&mut CanonSession<'_, PlanBook>, &EdgeBoard),
    first: impl FnOnce(&mut CanonSession<'_, PlanBook>, &Decision),
) -> i32 {
    let book = PlanBook::new();
    let bd: Vec<_> = cards
        .iter()
        .enumerate()
        .map(|(i, &c)| (300 + i as u32, c))
        .collect();
    with_book_cast(
        &book,
        sp,
        &bd,
        (act, true),
        |s, _, b| pre(s, b),
        |s, mut o, b| {
            if let Outcome::Decision(ref d) = o {
                first(s, d);
            }
            let armed = gx_alloc::check::arm();
            while let Outcome::Decision(d) = o {
                if s.stopped || d.kind == DecisionKind::Priority {
                    break;
                }
                assert_eq!(d.topic, Topic::Mana);
                o = s.handle_decision(d).expect("handle mana");
            }
            assert_eq!(armed.disarm(), 0, "zero alloc");
            assert!(
                !s.stopped && !s.out.trace.contains("mana plan fallback"),
                "{}",
                s.out.trace
            );
            let r = EmitStore::regions(s.g);
            assert!(!zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty());
            for (&sl, &w) in b.slots.iter().zip(want) {
                assert_eq!(r.slots[usize::from(sl)].status & status::TAPPED != 0, w);
            }
            r.seats[0].life
        },
    )
}

#[test]
fn granted_life_and_admit_plans_are_zero_alloc_without_fallback() {
    let ok = |sp, cs, w| run((sp, cs, false), w, noop, noop);
    // 1. Granted mana abilities: normal permanent, face-down permanent, costed.
    ok(SP_CH, &[VANILLA, GRANT_G], &[true, false]);
    run(
        (SP_CH, &[VANILLA, GRANT_G], false),
        &[true, false],
        |s, b| {
            EmitStore::regions(s.g).slots[usize::from(b.slots[0])].status |= status::FACE_DOWN;
            chars::pull(&*s.g, &mut *s.d, s.book, &mut *s.x).expect("chars");
        },
        noop,
    );
    ok(SP_FD, &[VANILLA, GRANT_C3, PLAIN_W], &[true, false, true]);

    // 2. Life-cost mana abilities and seat life budget (CR 119.4, 119.8).
    let at = |sp, cs, l, w| {
        run(
            (sp, cs, false),
            w,
            move |s, _| EmitStore::regions(s.g).seats[0].life = l,
            noop,
        )
    };
    assert_eq!(at(SP_WW, &[PAIN_CW2, PAIN_CW2], 40, &[true, true]), 36);
    assert_eq!(
        at(
            SP_WW,
            &[PAIN_CW2, PAIN_CW2, PLAIN_W],
            3,
            &[true, false, true]
        ),
        1
    );
    assert_eq!(at(SP_1W, &[PAIN_CW2, PAIN_CW2], 3, &[true, true]), 1);

    // 3. `cast_admit` (non-COST_ONLY, COST_ONLY, changeling, face-down) and CR 119.8.
    run(
        (FILLER, &[ART_ACT, ART_LAND], true),
        &[true, true],
        |s, _| assert_eq!((s.payable_life(0), s.payable_life(1)), (0, 40)),
        |s, d| {
            assert_ne!(s.cast_admit(d) & (1u128 << 3), 0);
            let r = EmitStore::regions(s.g);
            let off = usize::from(frame_at(r.frames, r.control.used, d.frame).unwrap().at)
                + offset_of!(CastFrame, flags);
            r.frames[off] |= activate::flag::COST_ONLY;
            assert_eq!(s.cast_admit(d), 0);
            EmitStore::regions(s.g).frames[off] &= !activate::flag::COST_ONLY;
        },
    );
    ok(SP_CH, &[SUB_LAND], &[true]);
    run(
        (SP_FD, &[CR_LAND, CR_LAND, CR_LAND], false),
        &[true, true, true],
        noop,
        |s, d| {
            assert_ne!(s.cast_admit(d) & (1u128 << 16), 0);
            assert_eq!(s.cast_admit(d) & (1u128 << 64), 0);
        },
    );
}

fn seed_yard(s: &mut CanonSession<'_, PlanBook>, n: usize) -> Vec<(u16, u16)> {
    let slots: Vec<u16> = (0..n)
        .map(|i| {
            let (mut env, mut log) = (Env::new(&mut s.rng, s.book, &mut *s.x), ());
            let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(s.g, s.d, &mut log, &mut env);
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::graveyard(0), Pos::Top);
            let ev =
                Event::zone_move(b, 400 + i as u32, to, Cause::Create).with_b(u32::from(FILLER));
            cx.emit_with(&ev, &[]).unwrap().slot
        })
        .collect();
    s.refs.sync_created(s.g);
    slots
        .into_iter()
        .map(|sl| (s.refs.ref_of(s.g, sl).unwrap(), sl))
        .collect()
}

fn run_alt(
    (sp, cards, yard_n, tap_from): (u16, &[u16], usize, usize),
    pre: impl FnOnce(&mut CanonSession<'_, PlanBook>, &EdgeBoard),
    check: impl FnOnce(&mut CanonSession<'_, PlanBook>, &EdgeBoard, &[(u16, u16)]),
) {
    let book = PlanBook::new();
    let bd: Vec<_> = cards
        .iter()
        .enumerate()
        .map(|(i, &c)| (300 + i as u32, c))
        .collect();
    let yard = std::cell::RefCell::new(Vec::new());
    with_book_cast(
        &book,
        sp,
        &bd,
        (false, true),
        |s, _, b| {
            *yard.borrow_mut() = seed_yard(s, yard_n);
            for &sl in b.slots.iter().skip(tap_from) {
                EmitStore::regions(s.g).slots[usize::from(sl)].status |= status::TAPPED;
            }
            pre(s, b);
        },
        |s, mut o, b| {
            let (c0, armed) = (s.canon, gx_alloc::check::arm());
            while let Outcome::Decision(d) = o {
                if s.stopped || d.kind == DecisionKind::Priority {
                    break;
                }
                o = s.handle_decision(d).unwrap();
            }
            assert_eq!((armed.disarm(), s.canon), (0, c0));
            assert!(
                !s.stopped && !s.out.trace.contains("mana plan fallback"),
                "{}",
                s.out.trace
            );
            let r = EmitStore::regions(s.g);
            assert!(!zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty());
            check(s, b, &yard.borrow());
        },
    );
}

#[test]
fn convoke_improvise_delve_and_follow_plans_are_zero_alloc_and_silent() {
    let tap = |s: &mut CanonSession<'_, PlanBook>, b: &EdgeBoard, want: &[bool]| {
        let r = EmitStore::regions(s.g);
        for (&sl, &w) in b.slots.iter().zip(want) {
            assert_eq!(r.slots[usize::from(sl)].status & status::TAPPED != 0, w);
        }
    };
    let cases: &[(u16, &[u16], &[bool], bool)] = &[
        (SP_CONVOKE, &[LAND_G, CR_GREEN, VANILLA], &[true; 3], true),
        (
            SP_CONVOKE,
            &[LAND_G, LAND_G, LAND_G, CR_GREEN],
            &[true, true, true, false],
            false,
        ),
        (SP_CONVOKE_WG, &[CR_WHITE_G, LAND_G], &[true; 2], false),
        (SP_IMPROVISE, &[PLAIN_W, FILLER, FILLER], &[true; 3], false),
        (SP_IMPROVISE_C, &[PAIN_CW2, FILLER], &[true; 2], false),
    ];
    for &(sp, cards, want, sick) in cases {
        run_alt(
            (sp, cards, 0, cards.len()),
            |s, b| {
                if sick {
                    EmitStore::regions(s.g).slots[usize::from(b.slots[1])].status |= status::SICK;
                }
            },
            |s, b, _| tap(s, b, want),
        );
    }
    for yard_n in [4usize, 26] {
        run_alt((SP_DELVE, &[LAND_B; 4], yard_n, 1), noop, |s, b, yard| {
            tap(s, b, &[true; 4]);
            let mut by_ref = yard.to_vec();
            by_ref.sort_unstable();
            let r = EmitStore::regions(s.g);
            assert_eq!(
                zone::segment(r.order, r.zones, r.index, zone::graveyard(0)).len(),
                yard_n - 3
            );
            let ex = zone::segment(r.order, r.zones, r.index, zone::exile(4));
            assert!(by_ref[..3].iter().all(|&(_, sl)| ex.contains(&sl)));
        });
    }
    let rt: &[(u16, &[u16], usize, usize, &str)] = &[
        (SP_CONVOKE, &[LAND_G, CR_GREEN, VANILLA], 3, 0, "~tap:"),
        (SP_CONVOKE, &[CR_GREEN, VANILLA, VANILLA], 3, 0, "~tap:"),
        (SP_DELVE, &[LAND_B; 4], 1, 4, "~exile:"),
    ];
    for &(sp, cards, tap_from, yard_n, tag) in rt {
        let trace = std::cell::RefCell::new(String::new());
        let act = |b: &EdgeBoard| pack(act::CAST, b.refs[0], 0, 0, owner_flag(Some(0)));
        run_alt(
            (sp, cards, yard_n, tap_from),
            |s, b| {
                s.pay.enable();
                s.pay_note_action(act(b));
            },
            |s, _, _| {
                s.pay_close();
                assert_eq!(s.pay.counts().1, 0, "{}", s.out.trace);
                *trace.borrow_mut() = std::mem::take(&mut s.out.trace);
            },
        );
        let t = trace.borrow();
        let m = t.lines().find(|l| l.starts_with("M\t")).unwrap();
        assert!(m.contains(tag), "{m}");
        let script = PayScript::parse(m).unwrap();
        run_alt(
            (sp, cards, yard_n, tap_from),
            |s, b| {
                s.follow = FollowLog::new(true, script.clone());
                s.follow_note_action(act(b));
            },
            |s, _, _| assert_eq!(s.follow.policy_diff(), 0, "{}", s.out.trace),
        );
    }
}

const SAC_L: &[Leg] = &[Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];
const ONCE_L: &[Leg] = &[Leg {
    kind: leg::ONCE_PER_TURN,
    n: 0x8000,
    filter: Filter::ANY,
}];

#[test]
fn costed_and_snow_plans_are_zero_alloc_without_fallback() {
    for &(sp, cards, want) in &[
        (SP_1UB, &[LAND_B, LAND_G, SIG_WU][..], &[true; 3][..]),
        (SP_1UB, &[LAND_G, SIG_WU, SIG_UB], &[true; 3]),
        (SP_2WW, &[SIG_WU, FILT, LAND_G, SIG_WU], &[true; 4]),
        (SP_B, &[FILT, LAND_G], &[true; 2]),
        (SP_B, &[LAND_G, PRISM], &[true, false]),
        (SP_S, &[LAND_B, SNOW_D], &[true; 2]),
    ] {
        run((sp, cards, false), want, noop, noop);
    }
    let pool_pre = |s: &mut CanonSession<'_, PlanBook>, b: &EdgeBoard| {
        EmitStore::regions(s.g).slots[usize::from(b.slots[1])].status |= status::TAPPED;
        let (mut env, mut log) = (Env::new(&mut s.rng, s.book, &mut *s.x), ());
        let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(s.g, s.d, &mut log, &mut env);
        gx_core::mana::add(&mut cx, 0, unit::key(0, 5, unit::GENERIC), 1).unwrap();
    };
    run(
        (SP_1W, &[SIG_WU, LAND_G], false),
        &[true; 2],
        pool_pre,
        noop,
    );
    let sick = |s: &mut CanonSession<'_, PlanBook>, b: &EdgeBoard| {
        EmitStore::regions(s.g).slots[usize::from(b.slots[1])].status |= status::SICK;
    };
    run((SP_B, &[LAND_G, ONCE_F], false), &[true, false], sick, noop);
    for (sp, cards, yard) in [
        (SP_1W, &[TREAS, SIG_WU][..], 0),
        (SP_1UB, &[SAC2, SIG_UB][..], 0),
        (SP_DELVE, &[FILT, LAND_G, LAND_G, LAND_G, LAND_G][..], 3),
    ] {
        run_alt((sp, cards, yard, 2), noop, |_, _, _| {});
    }
}

/// Of the sources the plan chooses, each is tapped for the ability that costs
/// the payer the least life over the whole payment, damage included (CR 119.4,
/// 120.3a, 601.2g, 605.3a; #4228). Which sources tap does not change.
#[test]
fn the_plan_pays_with_the_abilities_that_cost_the_least_life() {
    let life = |sp, cs: &[u16]| run((sp, cs, false), &vec![true; cs.len()], noop, noop);
    // A generic cost of 1 and of 2: the free `{C}`, whichever is printed first.
    for land in [PAIN_CW2, PAIN_D, PAIN_2WC] {
        assert_eq!(life(SP_1, &[land]), 40, "{{1}} from {land}");
        assert_eq!(life(SP_2, &[land, PLAIN_W]), 40, "{{2}} from {land}");
        assert_eq!(life(SP_2, &[land, land]), 40, "{{2}} from two of {land}");
    }
    // `{1}{W}`: the basic makes the `{W}`, on either side of the painful land.
    assert_eq!(life(SP_1W, &[PAIN_CW2, PLAIN_W]), 40);
    assert_eq!(life(SP_1W, &[PLAIN_W, PAIN_D]), 40);
    // Only the painful ability makes the colour: it is used, and only once.
    assert_eq!(life(SP_W, &[PAIN_CW2]), 38);
    assert_eq!(life(SP_W, &[PAIN_D]), 39);
    assert_eq!(life(SP_1W, &[PAIN_CW2, PAIN_CW2]), 38);
    assert_eq!(life(SP_1W, &[PAIN_CW2, PAIN_D]), 39, "1 damage, not 2 life");
    assert_eq!(life(SP_WU, &[PAIN_D, LAND_U]), 39);
    assert_eq!(life(SP_WU, &[PAIN_D, PAIN_D]), 38);
    // Through a source whose own ability costs mana.
    assert_eq!(life(SP_B, &[PAIN_D, FILT]), 40);
}

/// The `x` of `ACTIVATE` counts the object's own abilities, then the ones other effects gave it, each once.
#[test]
fn granted_abilities_have_ordinals_of_their_own() {
    let board = [(300, ART_ACT), (301, LEND_A), (302, LEND_B), (303, PLAIN_W)];
    let ordinals = |s: &mut CanonSession<'_, PlanBook>, _: Decision, b: &EdgeBoard| {
        chars::pull(&*s.g, &mut *s.d, s.book, &mut *s.x).expect("chars");
        let slot = b.slots[0];
        let has: Vec<u8> = (0..32)
            .filter(|&i| s.slot_ability(slot, i).is_some())
            .collect();
        let got: Vec<u16> = has.iter().map(|&i| s.ability_ordinal(slot, i)).collect();
        assert_eq!(got, [0, 1, 2]);
    };
    with_book_cast(
        &PlanBook::new(),
        FILLER,
        &board,
        (true, false),
        ordinals,
        |_, _, _| {},
    );
}
