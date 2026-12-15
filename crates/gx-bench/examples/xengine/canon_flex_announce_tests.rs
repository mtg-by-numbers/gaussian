//! Tests for hybrid and Phyrexian activation cost announces settled by payment
//! rather than posed as canonical `CHOOSE NUM` decisions (CR 602.2b, 601.2b,
//! 107.4e, 107.4f).

use gx_bench::transition::n4::{Dv, St};
use gx_compile::layout::types;
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, activate};
use gx_core::legal::operand::{Action, decode};
use gx_core::legal::{class, code};
use gx_oracle::canon::{act, kind, owner_flag, pack};
use gx_oracle::trace::{Record, parse_line, parse_pay};
use gx_prog::filter::Filter;
use gx_prog::format::FormatId;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, FlexPip, Leg, Spell, Timing, leg};
use gx_state::event::{EmitStore, Event, mana as unit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program};

use super::super::super::{CanonKind, CanonRunCfg, FollowLog, PayScript, start_engine};
use super::super::tests::test_session;
use crate::canon_state::{CountingRng, SeatDeck, snapshot_deal};

const CARD_FILLER: u16 = 1;
const CARD_RED_LAND: u16 = 2;
const CARD_DUAL_LAND: u16 = 3;
/// Artifact creature with `{R/P}: no-op` (CR 602.2b, 107.4f).
const CARD_PHYREXIAN_ACT: u16 = 4;
/// Artifact with `{1}{R/G}: no-op` (CR 602.2b, 107.4e).
const CARD_HYBRID_ACT: u16 = 5;
/// Artifact with `{X}{R/P}: no-op` (CR 602.2b, 107.3a, 107.4f).
const CARD_X_PHYREXIAN_ACT: u16 = 6;
/// Artifact with ability 0 `{1}: no-op` and ability 1 `{1}{R/G}: no-op`.
const CARD_TWO_ACT: u16 = 7;
/// Creature with disguise `{1}{R/G}`, put onto the battlefield face down (CR 702.168a).
const CARD_HIDDEN: u16 = 8;

const RED_1: u32 = unit::word(unit::key(0, 3, unit::GENERIC), 1);
const GREEN_1: u32 = unit::word(unit::key(0, 4, unit::GENERIC), 1);

const PHYREXIAN_R_LEGS: [Leg; 1] = [Leg {
    kind: leg::FLEX_PIP,
    n: FlexPip::phyrexian(3).pack(),
    filter: Filter::ANY,
}];

const HYBRID_RG_LEGS: [Leg; 1] = [Leg {
    kind: leg::FLEX_PIP,
    n: FlexPip::hybrid(3, 4).pack(),
    filter: Filter::ANY,
}];

const X_PHYREXIAN_R_LEGS: [Leg; 2] = [
    Leg {
        kind: leg::X_MANA,
        n: 1,
        filter: Filter::ANY,
    },
    Leg {
        kind: leg::FLEX_PIP,
        n: FlexPip::phyrexian(3).pack(),
        filter: Filter::ANY,
    },
];

/// Book with no hybrid/Phyrexian *spells* (`has_flex_pips() == false`): only
/// activated abilities carry `leg::FLEX_PIP`.
struct FlexActBook {
    ret_ops: Vec<Op>,
    add_ops: Vec<Op>,
    red_const: [u32; 1],
    green_const: [u32; 1],
}

impl FlexActBook {
    fn new() -> Self {
        let mut ret_ops = vec![Op::ZERO; 2];
        let rn = gx_prog::op::assemble("RET", &mut ret_ops).expect("ret");
        ret_ops.truncate(rn);
        let mut add_ops = vec![Op::ZERO; 4];
        let an =
            gx_prog::op::assemble("ADD_MANA ctx.controller, k0\nRET", &mut add_ops).expect("mana");
        add_ops.truncate(an);
        Self {
            ret_ops,
            add_ops,
            red_const: [RED_1],
            green_const: [GREEN_1],
        }
    }
}

impl Program for FlexActBook {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            CARD_RED_LAND | CARD_DUAL_LAND => Face {
                types: types::LAND,
                name,
                ..Face::default()
            },
            CARD_PHYREXIAN_ACT | CARD_HIDDEN => Face {
                types: types::ARTIFACT | types::CREATURE,
                power: 2,
                toughness: 2,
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

    fn ability(&self, card: u16, _face: u8, i: u8) -> Option<Ability<'_>> {
        match (card, i) {
            (CARD_RED_LAND, 0) | (CARD_DUAL_LAND, 0) => Some(Ability {
                tap: true,
                mana: true,
                effect: Spell {
                    ops: &self.add_ops,
                    consts: &self.red_const,
                    routine: 0x4500 + 2 * card,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            (CARD_DUAL_LAND, 1) => Some(Ability {
                tap: true,
                mana: true,
                effect: Spell {
                    ops: &self.add_ops,
                    consts: &self.green_const,
                    routine: 0x4501 + 2 * CARD_DUAL_LAND,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            (CARD_PHYREXIAN_ACT, 0) => Some(Ability {
                costs: &PHYREXIAN_R_LEGS,
                effect: Spell {
                    timing: Timing::Instant,
                    ops: &self.ret_ops,
                    routine: 0x4500 + 2 * CARD_PHYREXIAN_ACT,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            (CARD_HYBRID_ACT, 0) => Some(Ability {
                cost: [0, 0, 0, 0, 0, 0, 0, 1],
                costs: &HYBRID_RG_LEGS,
                effect: Spell {
                    timing: Timing::Instant,
                    ops: &self.ret_ops,
                    routine: 0x4500 + 2 * CARD_HYBRID_ACT,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            (CARD_X_PHYREXIAN_ACT, 0) => Some(Ability {
                costs: &X_PHYREXIAN_R_LEGS,
                effect: Spell {
                    timing: Timing::Instant,
                    ops: &self.ret_ops,
                    routine: 0x4500 + 2 * CARD_X_PHYREXIAN_ACT,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            (CARD_TWO_ACT, 0) => Some(Ability {
                cost: [0, 0, 0, 0, 0, 0, 0, 1],
                effect: Spell {
                    timing: Timing::Instant,
                    ops: &self.ret_ops,
                    routine: 0x4500 + 2 * CARD_TWO_ACT,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            (CARD_TWO_ACT, 1) => Some(Ability {
                cost: [0, 0, 0, 0, 0, 0, 0, 1],
                costs: &HYBRID_RG_LEGS,
                effect: Spell {
                    timing: Timing::Instant,
                    ops: &self.ret_ops,
                    routine: 0x4501 + 2 * CARD_TWO_ACT,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            _ => None,
        }
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let rel = routine.checked_sub(0x4500)?;
        self.ability(rel / 2, 0, (rel % 2) as u8)
    }

    fn morph_cost(&self, card: u16) -> Option<gx_prog::spell::Pips> {
        (card == CARD_HIDDEN).then_some([0, 0, 0, 0, 0, 0, 0, 1])
    }

    fn morph_flex(&self, card: u16) -> &[Leg] {
        if card == CARD_HIDDEN {
            &HYBRID_RG_LEGS
        } else {
            &[]
        }
    }

    fn features(&self) -> Features {
        Features {
            flex_mana: true,
            ..Features::NONE
        }
    }
}

struct ActRun {
    trace: String,
    tapped: Vec<bool>,
    life0: i32,
    on_stack: usize,
    returned_priority: bool,
    stopped: bool,
}

type ScriptFn<'a> = &'a dyn Fn(u64, &[u16]) -> String;

fn create_board(
    sess: &mut super::super::super::CanonSession<'_, FlexActBook>,
    book: &FlexActBook,
    board: &[(u32, u16)],
) -> (Vec<u16>, Vec<u16>) {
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
        if card == CARD_HIDDEN {
            sl.status |= status::FACE_DOWN;
        }
        slots.push(created.slot);
    }
    sess.refs.sync_created(sess.g);
    let refs = slots
        .iter()
        .map(|&sl| sess.refs.ref_of(sess.g, sl).expect("ref"))
        .collect();
    (slots, refs)
}

struct ActSpec<'a> {
    slot: u16,
    obj_ref: u16,
    ability_idx: u8,
    pay_trace: bool,
    follow_script: Option<ScriptFn<'a>>,
}

fn trigger_activation(
    sess: &mut super::super::super::CanonSession<'_, FlexActBook>,
    mut o: Outcome,
    spec: &ActSpec<'_>,
    obj_refs: &[u16],
) -> Outcome {
    let mut buf = [0u32; 1024];
    let target_code = code(
        class::ACTIVATE,
        activate::operand(spec.slot, spec.ability_idx),
    );
    for _ in 0..200 {
        let Outcome::Decision(dec) = o else {
            panic!("unexpected outcome before activation: {o:?}");
        };
        let n = sess.list_codes(&dec, &mut buf);
        if dec.kind == DecisionKind::Priority
            && dec.seat == 0
            && let Some(ci) = buf[..n].iter().position(|&c| {
                c == target_code
                    || matches!(decode(c), Action::TurnFaceUp { slot } if slot == spec.slot)
            })
        {
            let purpose = pack(
                act::ACTIVATE,
                spec.obj_ref,
                0,
                u16::from(spec.ability_idx),
                owner_flag(Some(0)),
            );
            o = sess.apply_native(&dec, ci as u16).expect("activate");
            if spec.pay_trace {
                sess.pay_note_action(purpose);
            }
            if let Some(mk) = spec.follow_script {
                let text = mk(purpose, obj_refs);
                let parsed = PayScript::parse(&text).expect("script parses");
                sess.follow = FollowLog::new(true, parsed);
                sess.follow_note_action(purpose);
            }
            return o;
        }
        let pass = buf[..n]
            .iter()
            .position(|&c| matches!(decode(c), Action::Pass))
            .unwrap_or(0);
        o = sess.apply_native(&dec, pass as u16).expect("advance");
    }
    panic!("seat 0 never had the target activation");
}

fn run_activate(
    board: &[(u32, u16)],
    src_idx: usize,
    ability_idx: u8,
    pay_trace: bool,
    follow_script: Option<ScriptFn<'_>>,
) -> ActRun {
    let book = FlexActBook::new();
    let filler = vec![CARD_FILLER; 20];
    let empty_cmd: Vec<u16> = Vec::new();
    let seat = |name| SeatDeck {
        file_name: name,
        main: &filler,
        commanders: &empty_cmd,
        expanded: &filler,
    };
    let seats = [
        seat("s0.txt"),
        seat("s1.txt"),
        seat("s2.txt"),
        seat("s3.txt"),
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
        record_trace: true,
        pay_trace,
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
    let o = start_engine(&mut g, &mut d, &mut x, &book, &mut rng, &cfg).expect("start_engine");
    let (sg, refs) = snapshot_deal(&mut g, 0, cfg.seed, &seats, 40).expect("snapshot");
    let mut sess = test_session(
        &mut g,
        &mut d,
        &mut x,
        &book,
        CanonKind::Fixed,
        true,
        None,
        sg,
        refs,
    );
    if pay_trace {
        sess.pay.enable();
    }
    let (slots, obj_refs) = create_board(&mut sess, &book, board);
    let o = sess.keep_all_mulligans(o).expect("mulligans");
    let spec = ActSpec {
        slot: slots[src_idx],
        obj_ref: obj_refs[src_idx],
        ability_idx,
        pay_trace,
        follow_script,
    };
    let mut o = trigger_activation(&mut sess, o, &spec, &obj_refs);

    let mut returned_priority = false;
    for _ in 0..64 {
        let Outcome::Decision(dec) = o else {
            panic!("unexpected outcome during activation: {o:?}");
        };
        if dec.kind == DecisionKind::Priority {
            returned_priority = true;
            break;
        }
        o = sess.handle_decision(dec).expect("handle decision");
        if sess.stopped {
            break;
        }
    }
    let r = EmitStore::regions(sess.g);
    let tapped = slots
        .iter()
        .map(|&sl| r.slots[usize::from(sl)].status & status::TAPPED != 0)
        .collect();
    let life0 = r.seats[0].life;
    let on_stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len();
    ActRun {
        trace: std::mem::take(&mut sess.out.trace),
        tapped,
        life0,
        on_stack,
        returned_priority,
        stopped: sess.stopped,
    }
}

fn choose_records(trace: &str) -> Vec<u32> {
    trace
        .lines()
        .filter_map(|l| match parse_line(l) {
            Ok(Record::Decision(r)) if r.kind == kind::CHOOSE => Some(r.k),
            _ => None,
        })
        .collect()
}

fn m_lines(trace: &str) -> Vec<&str> {
    trace.lines().filter(|l| l.starts_with("M\t")).collect()
}

fn x_lines(trace: &str) -> Vec<&str> {
    trace.lines().filter(|l| l.starts_with("X\t")).collect()
}

#[test]
fn phyrexian_activation_with_red_source_settles_without_choose_num() {
    let run = run_activate(
        &[(300, CARD_PHYREXIAN_ACT), (301, CARD_RED_LAND)],
        0,
        0,
        true,
        None,
    );
    assert!(!run.stopped, "unexpected stop:\n{}", run.trace);
    assert!(run.returned_priority, "must return to priority");
    assert_eq!(run.on_stack, 1, "ability must be on the stack");
    assert!(
        choose_records(&run.trace).is_empty(),
        "Phyrexian activation must settle by payment, not pose CHOOSE NUM:\n{}",
        run.trace
    );
    assert!(run.tapped[1], "red land must be tapped to pay {{R/P}}");
    assert_eq!(run.life0, 40, "paid mana, not life");
    let m = m_lines(&run.trace);
    assert_eq!(m.len(), 1, "expected one M record:\n{}", run.trace);
    let rec = parse_pay(m[0]).expect("M record parses");
    assert_eq!(rec.cost, "00/000100", "locked cost {{R}}");
}

#[test]
fn phyrexian_activation_without_mana_source_pays_life_without_choose_num() {
    let run = run_activate(&[(300, CARD_PHYREXIAN_ACT)], 0, 0, true, None);
    assert!(!run.stopped, "unexpected stop:\n{}", run.trace);
    assert!(run.returned_priority, "must return to priority");
    assert_eq!(run.on_stack, 1, "ability must be on the stack");
    assert!(
        choose_records(&run.trace).is_empty(),
        "life-only Phyrexian activation must not pose CHOOSE NUM:\n{}",
        run.trace
    );
    assert_eq!(run.life0, 38, "paid 2 life for {{R/P}}");
}

#[test]
fn follower_settles_hybrid_activation_from_leader_m_record() {
    let mk = |purpose: u64, refs: &[u16]| {
        let steps = format!("{:04x}/000010,{:04x}/000010", refs[1], refs[2]);
        format!("M\t0\t0\t0\t{purpose:016x}\t0\t{steps}\t01/000010\t000000\n")
    };
    let run = run_activate(
        &[
            (300, CARD_HYBRID_ACT),
            (301, CARD_DUAL_LAND),
            (302, CARD_DUAL_LAND),
        ],
        0,
        0,
        false,
        Some(&mk),
    );
    assert!(
        !run.stopped && x_lines(&run.trace).is_empty(),
        "follower must not stop:\n{}",
        run.trace
    );
    assert!(run.returned_priority, "must return to priority");
    assert!(
        choose_records(&run.trace).is_empty(),
        "hybrid activation must not pose CHOOSE NUM:\n{}",
        run.trace
    );
    assert!(run.tapped[1] && run.tapped[2], "both duals tapped");
}

#[test]
fn x_plus_phyrexian_activation_poses_x_but_settles_flex_pip() {
    let run = run_activate(
        &[
            (300, CARD_X_PHYREXIAN_ACT),
            (301, CARD_RED_LAND),
            (302, CARD_RED_LAND),
        ],
        0,
        0,
        true,
        None,
    );
    assert!(!run.stopped, "unexpected stop:\n{}", run.trace);
    assert!(run.returned_priority, "must return to priority");
    assert_eq!(run.on_stack, 1, "ability must be on the stack");
    assert_eq!(
        choose_records(&run.trace).len(),
        1,
        "only X announce may pose CHOOSE NUM; the {{R/P}} pip must settle:\n{}",
        run.trace
    );
}

#[test]
fn follower_settles_hybrid_activation_on_second_ability_ordinal() {
    let mk = |purpose: u64, refs: &[u16]| {
        let steps = format!("{:04x}/000010,{:04x}/000010", refs[1], refs[2]);
        format!("M\t0\t0\t0\t{purpose:016x}\t0\t{steps}\t01/000010\t000000\n")
    };
    let run = run_activate(
        &[
            (300, CARD_TWO_ACT),
            (301, CARD_DUAL_LAND),
            (302, CARD_DUAL_LAND),
        ],
        0,
        1,
        false,
        Some(&mk),
    );
    assert!(
        !run.stopped && x_lines(&run.trace).is_empty(),
        "follower on ordinal 1 must match M record:\n{}",
        run.trace
    );
    assert!(run.returned_priority, "must return to priority");
    assert!(
        choose_records(&run.trace).is_empty(),
        "second-ability hybrid activation must not pose CHOOSE NUM:\n{}",
        run.trace
    );
    assert!(run.tapped[1] && run.tapped[2], "both duals tapped");
}

/// Turning a permanent face up pays a hybrid symbol as an activation does: no
/// `CHOOSE` for which colour (CR 116.2b, 107.4e, 702.168d).
#[test]
fn turning_face_up_settles_a_hybrid_symbol_without_choose_num() {
    let run = run_activate(
        &[
            (300, CARD_HIDDEN),
            (301, CARD_DUAL_LAND),
            (302, CARD_DUAL_LAND),
        ],
        0,
        0,
        false,
        None,
    );
    assert!(!run.stopped, "unexpected stop:\n{}", run.trace);
    assert!(run.returned_priority, "must return to priority");
    assert!(
        choose_records(&run.trace).is_empty(),
        "the payment settles the symbol:\n{}",
        run.trace
    );
    assert_eq!(
        run.tapped,
        [false, true, true],
        "{{1}}{{R/G}} from two lands"
    );
}
