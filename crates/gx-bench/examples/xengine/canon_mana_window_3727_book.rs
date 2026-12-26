//! Test book and helpers for the #3727 window planning tests.
use super::*;
use gx_prog::filter::{self as pf, Filter};
use gx_prog::op::assemble;
use gx_prog::spell_legs::FORAGE;

pub(super) const SP_GG: u16 = 1;
pub(super) const SP_THREE: u16 = 2;
pub(super) const SP_WWUU: u16 = 3;
pub(super) const SP_GGG: u16 = 17;
pub(super) const SP_GB: u16 = 18;
pub(super) const FOOD: u16 = 4;
pub(super) const PLAINS: u16 = 5;
pub(super) const ISLAND: u16 = 6;
pub(super) const FOREST: u16 = 7;
pub(super) const COND_ONE_OR_TWO: u16 = 8;
pub(super) const COSTED_POWER: u16 = 9;
pub(super) const COSTED_MAX_POWER: u16 = 10;
pub(super) const SPLIT_UB: u16 = 11;
pub(super) const FORAGE_WU: u16 = 12;
pub(super) const FORAGE_LIFE: u16 = 13;
pub(super) const FORAGE_GG: u16 = 14;
pub(super) const MANA_FOOD: u16 = 15;
pub(super) const BEAST_3: u16 = 16;
pub(super) const DORK_G: u16 = 19;
pub(super) const TAP_SAC: u16 = 20;

const W1: u32 = unit::word(unit::key(0, 0, unit::GENERIC), 1);
const U1: u32 = unit::word(unit::key(0, 1, unit::GENERIC), 1);
const B1: u32 = unit::word(unit::key(0, 2, unit::GENERIC), 1);
const G1: u32 = unit::word(unit::key(0, 4, unit::GENERIC), 1);
const G2: u32 = unit::word(unit::key(0, 4, unit::GENERIC), 2);
const G_ZERO: u32 = unit::word(unit::key(0, 4, unit::GENERIC), 0);
const STEP: u32 = 1 << 16;

fn of_type(bits: u16, mine_bf: bool) -> Filter {
    let mut mask = (bits as u128) << pf::sig::TYPES;
    if mine_bf {
        mask |=
            (1u128 << (pf::sig::ZONE + 2)) | (1u128 << (pf::sig::STATUS + pf::status::PERMANENT));
    }
    let mut f = Filter::ANY;
    f.clauses[0] = pf::Clause {
        mask,
        want: mask,
        patch: if mine_bf { pf::patch::CTRL_EQ } else { 0 },
    };
    f.n = 1;
    f.with_reads()
}

pub(super) struct Book3727 {
    ops: [Vec<Op>; 7],
    max_consts: Vec<u32>,
    legs: [Leg; 3],
}

impl Book3727 {
    fn asm(src: &str) -> Vec<Op> {
        let mut buf = vec![Op::ZERO; src.lines().count() + 1];
        let n = assemble(src, &mut buf).expect("asm");
        buf.truncate(n);
        buf
    }

    fn new() -> Self {
        let f = of_type(types::CREATURE, true);
        let mut max_consts = vec![G_ZERO, STEP];
        let off = max_consts.len();
        max_consts.resize(off + f.words(), 0);
        f.encode(&mut max_consts[off..]);
        let p = pf::prop::POWER;
        let ops = [
            Self::asm("RET"),
            Self::asm("ADD_MANA ctx.controller, k0\nRET"),
            Self::asm(
                "COUNT_COUNTERS r0, ctx.self, #9\nJUMP_IF r0, #4\nADD_MANA ctx.controller, k0\nJUMP #5\nADD_MANA ctx.controller, k1\nRET",
            ),
            Self::asm(&format!(
                "GET r0, ctx.self, #{p}\nMAX r0, r0, #0\nMUL r0, r0, k1\nADD r0, r0, k0\nADD_MANA ctx.controller, r0\nRET"
            )),
            Self::asm(&format!(
                "LOAD r0, #0\nFOR_EACH_OBJ r1, #{off}, #5\nGET r2, r1, #{p}\nMAX r0, r0, r2\nNEXT #1\nMAX r0, r0, #0\nMUL r0, r0, k1\nADD r0, r0, k0\nADD_MANA ctx.controller, r0\nRET"
            )),
            Self::asm(
                "LOAD r0, #1\nJUMP_IF r0, #4\nADD_MANA ctx.controller, k0\nJUMP #5\nADD_MANA ctx.controller, k1\nRET",
            ),
            Self::asm(
                "CHOOSE_VALUE r0, #258, ctx.controller\nEQ r1, r0, #0\nJUMP_IF_NOT r1, #5\nADD_MANA ctx.controller, k0\nJUMP #6\nADD_MANA ctx.controller, k1\nCHOOSE_VALUE r0, #258, ctx.controller\nEQ r1, r0, #0\nJUMP_IF_NOT r1, #11\nADD_MANA ctx.controller, k0\nJUMP #12\nADD_MANA ctx.controller, k1\nRET",
            ),
        ];
        let legs = [
            Leg {
                kind: leg::LIFE,
                n: 1,
                filter: Filter::ANY,
            },
            Leg {
                kind: FORAGE,
                n: 3,
                filter: of_type(types::ARTIFACT, false),
            },
            Leg {
                kind: leg::SACRIFICE_SELF,
                n: 1,
                filter: Filter::ANY,
            },
        ];
        Self {
            ops,
            max_consts,
            legs,
        }
    }
}

impl Program for Book3727 {
    fn face(&self, c: u16, _: u8) -> Face {
        let (ty, pt) = match c {
            SP_GG | SP_THREE | SP_WWUU | SP_GGG | SP_GB => (types::INSTANT, 0),
            FOOD | MANA_FOOD => (types::ARTIFACT, 0),
            COSTED_POWER | BEAST_3 => (types::CREATURE, 3),
            DORK_G => (types::CREATURE, 1),
            _ => (types::LAND, 0),
        };
        Face {
            types: ty,
            power: pt,
            toughness: pt.max(1),
            name: u32::from(c),
            ..Face::default()
        }
    }

    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let cost = match c {
            SP_GG => [0, 0, 0, 0, 2, 0, 0, 0],
            SP_GGG => [0, 0, 0, 0, 3, 0, 0, 0],
            SP_GB => [0, 0, 1, 0, 1, 0, 0, 0],
            SP_THREE => [0, 0, 0, 0, 0, 0, 0, 3],
            SP_WWUU => [2, 2, 0, 0, 0, 0, 0, 0],
            _ => return None,
        };
        Some(Spell {
            cost,
            ops: &self.ops[0],
            ..Spell::EMPTY
        })
    }

    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        const G_PAIR: [u32; 2] = [G1, G2];
        const UB: [u32; 2] = [U1, B1];
        const G_POW: [u32; 2] = [G_ZERO, STEP];
        const WU: [u32; 2] = [W1, U1];
        const W_ONE: [u32; 1] = [W1];
        const U_ONE: [u32; 1] = [U1];
        const G_ONE: [u32; 1] = [G1];
        const G_TWO: [u32; 1] = [G2];
        let u_cost = [0, 1, 0, 0, 0, 0, 0, 0];
        if c == TAP_SAC && i == 1 {
            return Some(Ability {
                mana: true,
                tap: false,
                costs: &self.legs[2..3],
                effect: Spell {
                    ops: &self.ops[1],
                    consts: &G_ONE,
                    routine: 0x5280,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            });
        }
        if i != 0 {
            return None;
        }
        let (cost, costs, oi, consts): ([u8; 8], &[Leg], usize, &[u32]) = match c {
            PLAINS => ([0; 8], &[], 1, &W_ONE),
            ISLAND => ([0; 8], &[], 1, &U_ONE),
            FOREST | MANA_FOOD | DORK_G | TAP_SAC => ([0; 8], &[], 1, &G_ONE),
            COND_ONE_OR_TWO => ([0; 8], &[], 2, &G_PAIR),
            COSTED_POWER => (u_cost, &[], 3, &G_POW),
            COSTED_MAX_POWER => (u_cost, &[], 4, &self.max_consts),
            SPLIT_UB => ([0; 8], &[], 5, &UB),
            FORAGE_WU => ([0; 8], &self.legs[1..2], 6, &WU),
            FORAGE_LIFE => ([0; 8], &self.legs[0..2], 1, &G_TWO),
            FORAGE_GG => ([0; 8], &self.legs[1..2], 1, &G_TWO),
            _ => return None,
        };
        Some(Ability {
            mana: true,
            tap: true,
            cost,
            costs,
            effect: Spell {
                ops: &self.ops[oi],
                consts,
                regs: 4,
                routine: 0x5200 + c,
                ..Spell::EMPTY
            },
            ..Ability::default()
        })
    }

    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        if r == 0x5280 {
            return self.ability(TAP_SAC, 0, 1);
        }
        self.ability(r.checked_sub(0x5200)?, 0, 0)
    }
}

pub(super) fn move_to_yard_and_fill<P: Program>(
    s: &mut CanonSession<'_, P>,
    slot: u16,
    extra: u32,
) {
    let mut env = Env::new(&mut s.rng, s.book, &mut *s.x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, _>::new(s.g, s.d, &mut log, &mut env);
    let inc = EmitStore::regions(cx.g).slots[usize::from(slot)].incarnation;
    let obj = ObjRef {
        slot,
        incarnation: inc,
    };
    let to = pack_dest(zone::graveyard(0), Pos::Bottom);
    let b = cx.batch().expect("batch");
    cx.emit_with(
        &Event::zone_move(b, obj.to_u32(), to, Cause::Sacrifice),
        &[],
    )
    .expect("yard");
    for k in 0..extra {
        let b = cx.batch().expect("batch");
        cx.emit_with(
            &Event::zone_move(b, 400 + k, to, Cause::Create).with_b(u32::from(FOOD)),
            &[],
        )
        .expect("yard");
    }
    s.refs.sync_created(s.g);
}

pub(super) fn run_3727(
    spell: u16,
    board: &[(u32, u16)],
    pre: impl FnOnce(&mut CanonSession<'_, Book3727>, Decision, &EdgeBoard),
) -> EdgeRun {
    let book = Book3727::new();
    with_book_cast(&book, spell, board, (false, true), pre, |sess, mut o, b| {
        for _ in 0..64 {
            let Outcome::Decision(dec) = o else {
                panic!("unexpected: {o:?}")
            };
            if sess.stopped || dec.kind == DecisionKind::Priority {
                break;
            }
            o = sess.handle_decision(dec).expect("handle decision");
        }
        let r = EmitStore::regions(sess.g);
        assert!(
            !zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty(),
            "not on stack"
        );
        let tapped = b
            .slots
            .iter()
            .map(|&sl| r.slots[usize::from(sl)].status & status::TAPPED != 0)
            .collect();
        EdgeRun {
            tapped,
            slots: b.slots.clone(),
            refs: b.refs.clone(),
            allocs: 0,
            stopped: sess.stopped,
            trace: std::mem::take(&mut sess.out.trace),
        }
    })
}

pub(super) fn assert_clean(res: &EdgeRun, want: &[bool]) {
    assert!(!res.stopped, "stopped:\n{}", res.trace);
    assert!(
        !res.trace.contains("mana plan fallback"),
        "fallback:\n{}",
        res.trace
    );
    assert_eq!(res.tapped, want, "tapped:\n{}", res.trace);
}
