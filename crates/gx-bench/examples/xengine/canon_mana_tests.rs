use gx_bench::transition::n4::{Dv, St};
use gx_compile::layout::types;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, Topic};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::{MAX_SEATS, StartGame};
use gx_oracle::trace::{ExceptionClass, Record, parse_line};
use gx_prog::filter::Filter;
use gx_prog::format::FormatId;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, FlexPip, Leg, Spell, Timing, leg};
use gx_state::event::{EmitStore, Event, EventKind, mana as unit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program};

use super::super::{
    CanonKind, CanonRunCfg, CanonSession, FollowLog, LsLog, PayLog, PayScript, Script, SeatPolicy,
};
use super::ManaPlan;
use crate::canon_state::{CountingRng, ProjBuffers, RefTable, SeatDeck, TraceOut, snapshot_deal};
use crate::canon_view::ViewBuffers;

const CARD_G_BOLT: u16 = 1;
const CARD_RG_BOLT: u16 = 2;
const CARD_DORK: u16 = 3;
const CARD_GLADE: u16 = 4;
const CARD_DUAL: u16 = 5;
const CARD_RELIC: u16 = 6;
const CARD_FILLER: u16 = 7;
/// A land with five two-amount conditional mana abilities (a `Count`/`Le` branch
/// adding one or two units of one colour each): the engine's potential counts
/// the guaranteed unit, and automatic payment's mechanical test refuses it
/// because its yield is not a single constant `ADD_MANA`.
const CARD_COND: u16 = 8;
/// A land that taps for one blue mana, for the `M` record's two-source fixture.
const CARD_ISLE: u16 = 9;
/// A land that taps for two green mana in one activation: one step, so the
/// payment leaves its surplus in the pool.
const CARD_PAIR: u16 = 10;
/// An instant costing `{1}{U}`: the two-source payment the `M` fixture pays.
const CARD_TIDE: u16 = 11;
/// An instant costing `{1}` with one hybrid `{R/G}` pip: the announce a
/// follower settles from the leader's locked cost (CR 601.2b, 107.4e).
const CARD_HYBRID: u16 = 12;
/// An instant costing `{2}{G}{G}`: four units, one more than the three plain
/// `{G}` sources on its board add, so a source whose branched yield the plan
/// reads pays the last one (CR 601.2g, 605.3a).
const CARD_BIG: u16 = 13;
/// A land whose one mana ability branches between a red and a green arm: the
/// plan cannot name the unit without deciding the branch, so this source is the
/// greedy payment's (CR 605.3a, 106.1).
const CARD_SPLIT: u16 = 14;
/// A land with one ability adding two green units in one arm and one in the
/// other: the plan may count the arm both guarantee and no more (CR 605.3a).
const CARD_BRANCH: u16 = 15;
/// An instant costing `{G}{G}`: two units, so a source the plan over-counts
/// would try to pay alone and roll back.
const CARD_GG: u16 = 16;

/// A land whose one `{T}` ability adds one green mana and sacrifices the source
/// (CR 605.1a, 701.21a).
const CARD_SAC: u16 = 17;
/// A land that taps for one green unit "spend this mana only on spells" (class
/// 8, spell use 1: any spell; CR 106.6).
const CARD_ONLY_SPELLS: u16 = 18;
/// A land with two `{T}` abilities of one unit each, one unrestricted and one
/// spells-only: the restriction classes differ across its abilities.
const CARD_CAVERN: u16 = 19;
/// A creature whose `{T}` mana ability costs `{U}` and adds three colourless
/// (CR 605.1a): a source that converts mana, paid by the sources that pay its cost.
const CARD_WIZ: u16 = 20;
/// An instant costing `{3}`.
const CARD_THREE: u16 = 21;
const SAC_SELF: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];

const RED_1: u32 = unit::word(unit::key(0, 3, unit::GENERIC), 1);
const GREEN_1: u32 = unit::word(unit::key(0, 4, unit::GENERIC), 1);
const BLUE_1: u32 = unit::word(unit::key(0, 1, unit::GENERIC), 1);
const GREEN_SPELLS: u32 = unit::word(unit::key(8, 4, unit::GENERIC), 1);
const COLOURLESS_3: u32 = unit::word(unit::key(0, 5, unit::GENERIC), 3);
const GREEN_2: u32 = unit::word(unit::key(0, 4, unit::GENERIC), 2);

/// The conditional land's ability routines start here, one per type.
const COND_ROUTINE: u16 = 0x4300;

const fn cond_routine(t: u8) -> u16 {
    COND_ROUTINE + t as u16
}

/// The split land's one ability routine.
const SPLIT_ROUTINE: u16 = 0x4310;
/// The branch land's one ability routine.
const BRANCH_ROUTINE: u16 = 0x4311;

struct EdgeBook {
    ret_ops: Vec<Op>,
    /// The hybrid card's one `{R/G}` pip (CR 107.4e).
    hybrid: [FlexPip; 1],
    add_ops: Vec<Op>,
    /// One conditional manoeuvre per type, W to G.
    cond_ops: Vec<Vec<Op>>,
    red_const: [u32; 1],
    green_const: [u32; 1],
    spells_const: [u32; 1],
    blue_const: [u32; 1],
    pair_const: [u32; 1],
    wiz_const: [u32; 1],
    /// Per type `t`: one unit at `2 * t`, two at `2 * t + 1`.
    cond_consts: [u32; 2 * unit::TYPES],
    /// The split land's arms: `k0` red, `k1` green.
    split_ops: Vec<Op>,
    split_consts: [u32; 2],
    /// The branch land's arms: `k0` two green, `k1` one, and the predicate is
    /// constant false, so the one-unit arm is the one that runs.
    branch_ops: Vec<Op>,
    branch_consts: [u32; 2],
}

impl EdgeBook {
    fn new() -> Self {
        let mut ret_ops = vec![Op::ZERO; 2];
        let rn = gx_prog::op::assemble("RET", &mut ret_ops).expect("ret");
        ret_ops.truncate(rn);
        let mut add_ops = vec![Op::ZERO; 4];
        let an =
            gx_prog::op::assemble("ADD_MANA ctx.controller, k0\nRET", &mut add_ops).expect("mana");
        add_ops.truncate(an);
        let mut cond_ops = Vec::with_capacity(unit::TYPES);
        let mut cond_consts = [0u32; 2 * unit::TYPES];
        for t in 0..unit::TYPES {
            // The first ability is green: an any-colour source worth two units
            // a colour is more keys than the potential holds, so it falls back
            // to the first ability's colour (CR 605.3a; follow-up POT-2).
            let ty = (t + 4) % unit::TYPES;
            // A forward if/else the potential's branch analyzer reads, in the
            // layout `Effect::If` compiles to since #1851 (`JUMP_IF` onto the
            // `then` arm, `otherwise` as the fall-through; CR 608.2b): the
            // condition is constant (1 <= 0), so the ability always adds two
            // units and guarantees at least one.
            let text = format!(
                "LOAD r1, #1\nLE r2, r1, #0\nJUMP_IF r2, #5\nADD_MANA ctx.controller, k{}\nJUMP #6\nADD_MANA ctx.controller, k{}\nRET",
                2 * t + 1,
                2 * t
            );
            let mut ops = vec![Op::ZERO; 8];
            let n = gx_prog::op::assemble(&text, &mut ops).expect("conditional mana");
            ops.truncate(n);
            cond_ops.push(ops);
            cond_consts[2 * t] = unit::word(unit::key(0, ty as u8, unit::GENERIC), 1);
            cond_consts[2 * t + 1] = unit::word(unit::key(0, ty as u8, unit::GENERIC), 2);
        }
        // One ability, two arms of different types: whichever arm runs, the
        // unit's colour is the branch's to decide, so no plan can name it. The
        // predicate is constant true, so this land adds its red arm.
        let mut split_ops = vec![Op::ZERO; 8];
        let sn = gx_prog::op::assemble(
            "LOAD r1, #1\nLE r2, r1, #2\nJUMP_IF r2, #5\nADD_MANA ctx.controller, k1\nJUMP #6\nADD_MANA ctx.controller, k0\nRET",
            &mut split_ops,
        )
        .expect("split mana");
        split_ops.truncate(sn);
        let mut branch_ops = vec![Op::ZERO; 8];
        let bn = gx_prog::op::assemble(
            "LOAD r1, #1\nLE r2, r1, #0\nJUMP_IF r2, #5\nADD_MANA ctx.controller, k1\nJUMP #6\nADD_MANA ctx.controller, k0\nRET",
            &mut branch_ops,
        )
        .expect("branch mana");
        branch_ops.truncate(bn);
        Self {
            ret_ops,
            hybrid: [FlexPip::hybrid(3, 4)],
            add_ops,
            cond_ops,
            red_const: [RED_1],
            green_const: [GREEN_1],
            spells_const: [GREEN_SPELLS],
            blue_const: [BLUE_1],
            pair_const: [GREEN_2],
            wiz_const: [COLOURLESS_3],
            cond_consts,
            split_ops,
            split_consts: [RED_1, GREEN_1],
            branch_ops,
            branch_consts: [GREEN_2, GREEN_1],
        }
    }
}

impl Program for EdgeBook {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            CARD_G_BOLT => Face {
                types: types::INSTANT,
                colours: 1 << 4,
                name,
                mana_value: 1,
                ..Face::default()
            },
            CARD_RG_BOLT => Face {
                types: types::INSTANT,
                colours: (1 << 3) | (1 << 4),
                name,
                mana_value: 2,
                ..Face::default()
            },
            CARD_DORK => Face {
                types: types::CREATURE,
                colours: 1 << 4,
                power: 1,
                toughness: 1,
                name,
                mana_value: 1,
                ..Face::default()
            },
            CARD_HYBRID => Face {
                types: types::INSTANT,
                colours: (1 << 3) | (1 << 4),
                name,
                mana_value: 1,
                ..Face::default()
            },
            CARD_WIZ => Face {
                types: types::CREATURE,
                colours: 1 << 1,
                power: 1,
                toughness: 1,
                name,
                mana_value: 1,
                ..Face::default()
            },
            CARD_THREE => Face {
                types: types::INSTANT,
                name,
                mana_value: 3,
                ..Face::default()
            },
            CARD_BIG => Face {
                types: types::INSTANT,
                colours: 1 << 4,
                name,
                mana_value: 4,
                ..Face::default()
            },
            CARD_GLADE | CARD_SAC | CARD_ONLY_SPELLS | CARD_DUAL | CARD_COND | CARD_ISLE
            | CARD_PAIR | CARD_SPLIT | CARD_BRANCH | CARD_CAVERN => Face {
                types: types::LAND,
                name,
                ..Face::default()
            },
            _ => Face {
                types: types::ARTIFACT,
                name,
                ..Face::default()
            },
        }
    }

    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        match card {
            CARD_G_BOLT => Some(Spell {
                cost: [0, 0, 0, 0, 1, 0, 0, 0],
                timing: Timing::Instant,
                ops: &self.ret_ops,
                routine: CARD_G_BOLT,
                ..Spell::EMPTY
            }),
            CARD_RG_BOLT => Some(Spell {
                cost: [0, 0, 0, 1, 1, 0, 0, 0],
                timing: Timing::Instant,
                ops: &self.ret_ops,
                routine: CARD_RG_BOLT,
                ..Spell::EMPTY
            }),
            CARD_TIDE => Some(Spell {
                cost: [0, 1, 0, 0, 0, 0, 0, 1],
                timing: Timing::Instant,
                ops: &self.ret_ops,
                routine: CARD_TIDE,
                ..Spell::EMPTY
            }),
            CARD_HYBRID => Some(Spell {
                // `{1}` plus the side-list `{R/G}` pip below.
                cost: [0, 0, 0, 0, 0, 0, 0, 1],
                timing: Timing::Instant,
                ops: &self.ret_ops,
                routine: CARD_HYBRID,
                ..Spell::EMPTY
            }),
            CARD_BIG => Some(Spell {
                cost: [0, 0, 0, 0, 2, 0, 0, 2],
                timing: Timing::Instant,
                ops: &self.ret_ops,
                routine: CARD_BIG,
                ..Spell::EMPTY
            }),
            CARD_THREE => Some(Spell {
                cost: [0, 0, 0, 0, 0, 0, 0, 3],
                timing: Timing::Instant,
                ops: &self.ret_ops,
                routine: CARD_THREE,
                ..Spell::EMPTY
            }),
            CARD_GG => Some(Spell {
                cost: [0, 0, 0, 0, 2, 0, 0, 0],
                timing: Timing::Instant,
                ops: &self.ret_ops,
                routine: CARD_GG,
                ..Spell::EMPTY
            }),
            _ => None,
        }
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell(routine, 0)
    }

    fn ability(&self, card: u16, _face: u8, i: u8) -> Option<Ability<'_>> {
        match (card, i) {
            (CARD_DORK | CARD_GLADE | CARD_RELIC, 0) => Some(Ability {
                tap: true,
                mana: true,
                effect: Spell {
                    ops: &self.add_ops,
                    consts: &self.green_const,
                    routine: 0x4200 + 2 * card,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            (CARD_WIZ, 0) => Some(Ability {
                cost: [0, 1, 0, 0, 0, 0, 0, 0],
                tap: true,
                mana: true,
                effect: Spell {
                    ops: &self.add_ops,
                    consts: &self.wiz_const,
                    routine: 0x4200 + 2 * CARD_WIZ,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            (CARD_SAC, 0) => Some(Ability {
                tap: true,
                mana: true,
                costs: &SAC_SELF,
                effect: Spell {
                    ops: &self.add_ops,
                    consts: &self.green_const,
                    routine: 0x4200 + 2 * CARD_SAC,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            (CARD_DUAL, 0) => Some(Ability {
                tap: true,
                mana: true,
                effect: Spell {
                    ops: &self.add_ops,
                    consts: &self.red_const,
                    routine: 0x4200 + 2 * CARD_DUAL,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            (CARD_DUAL, 1) => Some(Ability {
                tap: true,
                mana: true,
                effect: Spell {
                    ops: &self.add_ops,
                    consts: &self.green_const,
                    routine: 0x4201 + 2 * CARD_DUAL,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            (CARD_ONLY_SPELLS, 0) => Some(Ability {
                tap: true,
                mana: true,
                effect: Spell {
                    ops: &self.add_ops,
                    consts: &self.spells_const,
                    routine: 0x4200 + 2 * CARD_ONLY_SPELLS,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            (CARD_CAVERN, 0 | 1) => Some(Ability {
                tap: true,
                mana: true,
                effect: Spell {
                    ops: &self.add_ops,
                    consts: if i == 0 {
                        &self.green_const
                    } else {
                        &self.spells_const
                    },
                    routine: 0x4200 + 2 * CARD_CAVERN + u16::from(i),
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            (CARD_ISLE, 0) => Some(Ability {
                tap: true,
                mana: true,
                effect: Spell {
                    ops: &self.add_ops,
                    consts: &self.blue_const,
                    routine: 0x4200 + 2 * CARD_ISLE,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            (CARD_PAIR, 0) => Some(Ability {
                tap: true,
                mana: true,
                effect: Spell {
                    ops: &self.add_ops,
                    consts: &self.pair_const,
                    routine: 0x4200 + 2 * CARD_PAIR,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            (CARD_RELIC, 1) => Some(Ability {
                cost: [0, 0, 0, 0, 0, 0, 0, 1],
                tap: true,
                mana: false,
                effect: Spell {
                    timing: Timing::Instant,
                    ops: &self.ret_ops,
                    routine: 0x4201 + 2 * CARD_RELIC,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            (CARD_COND, t) if usize::from(t) < unit::TYPES => Some(Ability {
                tap: true,
                mana: true,
                effect: Spell {
                    ops: self.cond_ops.get(usize::from(t))?,
                    consts: &self.cond_consts,
                    routine: cond_routine(t),
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            (CARD_SPLIT, 0) => Some(Ability {
                tap: true,
                mana: true,
                effect: Spell {
                    ops: &self.split_ops,
                    consts: &self.split_consts,
                    routine: SPLIT_ROUTINE,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            (CARD_BRANCH, 0) => Some(Ability {
                tap: true,
                mana: true,
                effect: Spell {
                    ops: &self.branch_ops,
                    consts: &self.branch_consts,
                    routine: BRANCH_ROUTINE,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            _ => None,
        }
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        if routine == SPLIT_ROUTINE {
            return self.ability(CARD_SPLIT, 0, 0);
        }
        if routine == BRANCH_ROUTINE {
            return self.ability(CARD_BRANCH, 0, 0);
        }
        if let Some(rel) = routine.checked_sub(COND_ROUTINE) {
            return self.ability(CARD_COND, 0, rel as u8);
        }
        let rel = routine.checked_sub(0x4200)?;
        self.ability(rel / 2, 0, (rel % 2) as u8)
    }

    fn features(&self) -> Features {
        Features {
            flex_mana: true,
            ..Features::NONE
        }
    }
    fn has_restricted_mana(&self) -> bool {
        true
    }

    fn has_flex_pips(&self) -> bool {
        true
    }

    fn flex_pips(&self, card: u16, _face: u8) -> &[FlexPip] {
        if card == CARD_HYBRID {
            &self.hybrid
        } else {
            &[]
        }
    }
}

struct EdgeRun {
    tapped: Vec<bool>,
    slots: Vec<u16>,
    refs: Vec<u16>,
    allocs: u32,
    stopped: bool,
    trace: String,
}

#[path = "canon_mana_session.rs"]
mod session;
use session::build_session;

/// Runs a live 4-seat game where seat 0 has `board` entries `(slot_hint, card)`
/// created in order, applies the first `Cast` (if `activate == false`) or first
/// `Activate` (if `activate == true`), and hands the engine's next decision to
/// `body`. `pre` sees the session and that priority decision just before the
/// action is applied.
fn with_edge_cast<R>(
    spell_card: u16,
    board: &[(u32, u16)],
    activate: bool,
    record_trace: bool,
    pre: impl FnOnce(&mut CanonSession<'_, EdgeBook>, Decision, &EdgeBoard),
    body: impl FnOnce(&mut CanonSession<'_, EdgeBook>, Outcome, &EdgeBoard) -> R,
) -> R {
    with_book_cast(
        &EdgeBook::new(),
        spell_card,
        board,
        (activate, record_trace),
        pre,
        body,
    )
}

pub(super) fn with_book_cast<P: Program, R>(
    book: &P,
    spell_card: u16,
    board: &[(u32, u16)],
    (activate, record_trace): (bool, bool),
    pre: impl FnOnce(&mut CanonSession<'_, P>, Decision, &EdgeBoard),
    body: impl FnOnce(&mut CanonSession<'_, P>, Outcome, &EdgeBoard) -> R,
) -> R {
    let s0_main = vec![spell_card; 20];
    let other_main = vec![CARD_FILLER; 20];
    let empty_cmd: Vec<u16> = Vec::new();
    let seats = [
        SeatDeck {
            file_name: "s0.txt",
            main: &s0_main,
            commanders: &empty_cmd,
            expanded: &s0_main,
        },
        SeatDeck {
            file_name: "s1.txt",
            main: &other_main,
            commanders: &empty_cmd,
            expanded: &other_main,
        },
        SeatDeck {
            file_name: "s2.txt",
            main: &other_main,
            commanders: &empty_cmd,
            expanded: &other_main,
        },
        SeatDeck {
            file_name: "s3.txt",
            main: &other_main,
            commanders: &empty_cmd,
            expanded: &other_main,
        },
    ];
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let cfg = CanonRunCfg {
        game_idx: 0,
        seed: 42,
        policy: CanonKind::Fixed,
        life: 40,
        format: FormatId::Commander as u8,
        record_trace,
        pay_trace: false,
        pay_follow: None,
        ls: None,
        lslog: false,
        verbose: false,
        max_turns: 10,
        max_decisions: 1000,
        seats: &seats,
        facts: None,
    };
    g.set_rng(&Xoshiro256::from_seed(cfg.seed));
    let mut rng = CountingRng::new(cfg.seed);
    let o = super::super::start_engine(&mut g, &mut d, &mut x, book, &mut rng, &cfg)
        .expect("start_engine");
    let (sg, refs) = snapshot_deal(&mut g, 0, cfg.seed, &seats, 40).expect("snapshot");
    let mut sess = build_session(&mut g, &mut d, &mut x, book, record_trace, sg, refs);
    let mut slots = Vec::with_capacity(board.len());
    for &(slot_hint, card) in board {
        let mut env = Env::new(&mut sess.rng, book, &mut *sess.x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(sess.g, sess.d, &mut log, &mut env);
        let b = cx.batch().expect("batch");
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let ev = Event::zone_move(b, slot_hint, to, Cause::Create).with_b(u32::from(card));
        let created = cx.emit_with(&ev, &[]).expect("create");
        let sl = &mut EmitStore::regions(sess.g).slots[usize::from(created.slot)];
        sl.set_controller(0);
        sl.status &= !status::SICK;
        slots.push(created.slot);
    }
    sess.refs.sync_created(sess.g);
    let obj_refs: Vec<u16> = slots
        .iter()
        .map(|&sl| sess.refs.ref_of(sess.g, sl).expect("ref"))
        .collect();

    let mut o = sess.keep_all_mulligans(o).expect("mulligans");
    let mut buf = [0u32; 1024];
    for _ in 0..200 {
        let Outcome::Decision(dec) = o else {
            panic!("unexpected outcome before action: {o:?}");
        };
        let n = sess.list_codes(&dec, &mut buf);
        if dec.kind == DecisionKind::Priority && dec.seat == 0 {
            let found = buf[..n].iter().position(|&c| {
                if activate {
                    matches!(decode(c), Action::Activate { .. })
                } else {
                    matches!(decode(c), Action::Cast { .. })
                }
            });
            if let Some(ci) = found {
                let board = EdgeBoard {
                    slots,
                    refs: obj_refs,
                };
                let want = buf[ci];
                pre(&mut sess, dec, &board);
                // `pre` writes behind the posed list's back (counters, a tap), which can move the
                // action in the list or drop it. Moved: answer it at its entry in this state's list
                // with the kept list forgotten (04 "Flow"). Dropped: answer the posed entry from the
                // kept list, the action the seat was offered, and let the answer's checks take it.
                let kept = sess.x.legal_tag;
                gx_core::legal::clear_tag(&mut sess.x.legal_tag);
                buf.fill(0);
                let n = sess.list_codes(&dec, &mut buf);
                let ci = match buf[..n].iter().position(|&c| c == want) {
                    Some(at) => at,
                    None => {
                        sess.x.legal_tag = kept;
                        ci
                    }
                };
                o = sess.apply_native(&dec, ci as u16).expect("initiate");
                return body(&mut sess, o, &board);
            }
        }
        let pass = buf[..n]
            .iter()
            .position(|&c| matches!(decode(c), Action::Pass))
            .unwrap_or(0);
        o = sess.apply_native(&dec, pass as u16).expect("advance");
    }
    panic!("seat 0 never had the action to apply");
}

/// The objects the harness created for seat 0.
pub(super) struct EdgeBoard {
    pub(super) slots: Vec<u16>,
    pub(super) refs: Vec<u16>,
}

/// Runs [`with_edge_cast`] through the cast's mana window and returns what the
/// window did.
fn run_edge(
    spell_card: u16,
    board: &[(u32, u16)],
    activate: bool,
    record_trace: bool,
    arm_alloc: bool,
) -> EdgeRun {
    run_book(
        &EdgeBook::new(),
        spell_card,
        board,
        (activate, record_trace, arm_alloc),
    )
}

fn run_book<P: Program>(
    book: &P,
    spell_card: u16,
    board: &[(u32, u16)],
    how: (bool, bool, bool),
) -> EdgeRun {
    run_book_after(book, spell_card, board, how, |_, _, _| {})
}

/// Puts `n` counters of `kind` on the permanent in `slot`.
pub(super) fn put_counters<P: Program>(s: &mut CanonSession<'_, P>, slot: u16, kind: u32, n: u32) {
    let incarnation = EmitStore::regions(s.g).slots[usize::from(slot)].incarnation;
    let at = ObjRef { slot, incarnation };
    let mut env = Env::new(&mut s.rng, s.book, &mut *s.x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, _>::new(s.g, s.d, &mut log, &mut env);
    let ev = Event::new(EventKind::AddCounters, cx.batch().expect("batch"));
    let ev = ev.with_a(at.to_u32()).with_c(kind | n << 8);
    cx.emit_with(&ev, &[]).expect("counters");
}

/// [`run_book`] with `pre` run on the board before the cast.
fn run_book_after<P: Program>(
    book: &P,
    spell_card: u16,
    board: &[(u32, u16)],
    (activate, record_trace, arm_alloc): (bool, bool, bool),
    pre: impl FnOnce(&mut CanonSession<'_, P>, Decision, &EdgeBoard),
) -> EdgeRun {
    with_book_cast(
        book,
        spell_card,
        board,
        (activate, record_trace),
        pre,
        move |sess, mut o, b| {
            let armed = arm_alloc.then(gx_alloc::check::arm);
            for _ in 0..64 {
                let Outcome::Decision(dec) = o else {
                    panic!("unexpected outcome during payment: {o:?}");
                };
                if dec.kind == DecisionKind::Priority {
                    break;
                }
                assert!(matches!(dec.topic, Topic::Mana | Topic::Announce));
                o = sess.handle_decision(dec).expect("handle mana");
            }
            let allocs = armed.map_or(0, |a| a.disarm());

            let r = EmitStore::regions(sess.g);
            assert!(
                !zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty(),
                "expected spell or ability on stack"
            );
            let tapped: Vec<bool> = b
                .slots
                .iter()
                .map(|&sl| r.slots[usize::from(sl)].status & status::TAPPED != 0)
                .collect();
            EdgeRun {
                tapped,
                slots: b.slots.clone(),
                refs: b.refs.clone(),
                allocs,
                stopped: sess.stopped,
                trace: std::mem::take(&mut sess.out.trace),
            }
        },
    )
}

#[path = "canon_mana_window_tests.rs"]
mod window;

#[path = "canon_mana_rollback_tests.rs"]
mod rollback;

#[path = "canon_follow_tests.rs"]
mod follow;

#[path = "canon_mana_yield_tests.rs"]
mod yield_tests;
