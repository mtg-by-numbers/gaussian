//! Zero-allocation regression tests for granted mana abilities, life-cost mana
//! abilities within seat life budget, and `cast_admit` for activations,
//! face-down casts, and changeling casts (CR 106.6, 113.10a, 119.4, 119.8,
//! 601.2g, 602.2b, 605.3a, 702.73a, 708.2a; Part of #3776).

use std::mem::offset_of;

use gx_compile::layout::types;
use gx_core::control::{Decision, DecisionKind, Outcome, Topic, activate, frame_at};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, MANA_SUB_CREATURE, Spell, Timing, leg};
use gx_state::event::{EmitStore, EventKind, mana as unit};
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone::{self, status};
use gx_view::ce::part::{self as ce, Face, Program, Static, features::Features, layer};
use gx_view::chars::{self, kw};
use gx_view::repl_index::{self, ReplDef};

use super::super::CanonSession;
use super::tests::{EdgeBoard, with_book_cast};

const SP_WW: u16 = 2;
const SP_1W: u16 = 3;
const SP_CH: u16 = 5;
const SP_FD: u16 = 6;
const FILLER: u16 = 7;
const VANILLA: u16 = 10;
const GRANT_G: u16 = 11;
const GRANT_C3: u16 = 12;
const PAIN_CW2: u16 = 14;
const PLAIN_W: u16 = 15;
const ART_ACT: u16 = 16;
const ART_LAND: u16 = 17;
const SUB_LAND: u16 = 18;
const CR_LAND: u16 = 19;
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
}

impl PlanBook {
    fn new() -> Self {
        let (mut ret, mut add) = ([Op::ZERO; 1], [Op::ZERO; 2]);
        assemble("RET", &mut ret).unwrap();
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self { ret, add }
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
            SP_WW | SP_1W => (types::INSTANT, 0, 0),
            SP_CH => (types::CREATURE, kw::CHANGELING, 2),
            SP_FD | ART_ACT | FILLER => (types::ARTIFACT, 0, 0),
            VANILLA => (types::CREATURE, 0, 1),
            GRANT_G | GRANT_C3 => (types::ENCHANTMENT, 0, 0),
            _ => (types::LAND, 0, 0),
        };
        Face {
            types,
            keywords,
            power: pt,
            toughness: pt,
            name: u32::from(c),
            ..Face::default()
        }
    }
    fn subtypes(&self, c: u16, _: u8) -> gx_prog::filter::Subtypes {
        if c == SP_FD {
            [SUB_KIN, 0, 0, 0]
        } else {
            [0; 4]
        }
    }
    fn subtype_types(&self, id: u16) -> u16 {
        if id == SUB_KIN { types::CREATURE } else { 0 }
    }
    fn mana_subtypes(&self) -> &[u16] {
        &[SUB_KIN | MANA_SUB_CREATURE]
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
        match c {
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
        (part == 0 && matches!(r, R_G | R_C3)).then(|| ce::Part {
            layer: layer::L6,
            op: ce::Op::GrantActivated,
            arg: u64::from(r),
            ext: 0,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: ce::Filter {
                types_any: types::CREATURE,
                ctl: ce::Rel::You,
                ..Default::default()
            },
        })
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let (cost, timing) = match c {
            SP_WW => ([2, 0, 0, 0, 0, 0, 0, 0], Timing::Instant),
            SP_1W => ([1, 0, 0, 0, 0, 0, 0, 1], Timing::Instant),
            SP_CH => ([0, 0, 0, 0, 1, 0, 0, 0], Timing::Sorcery),
            SP_FD => ([0, 0, 0, 0, 0, 0, 0, 9], Timing::Sorcery),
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
            _ => return None,
        })
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        match r {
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
                if d.kind == DecisionKind::Priority {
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
