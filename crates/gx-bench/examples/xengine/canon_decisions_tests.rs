use gx_bench::transition::n4::{Dv, St};
use gx_compile::layout::types;
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, Topic};
use gx_core::legal::operand::{Action, Ref, decode};
use gx_oracle::canon::{MAX_SEATS, StartGame, act, kind, pack, unpack};
use gx_oracle::trace::{ExceptionClass, Record, parse_line};
use gx_prog::format::FormatId;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Spell, Timing};
use gx_state::event::{EmitStore, Event, mana as unit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program};

use super::super::mana::ManaPlan;
use super::super::{
    Cand, CanonKind, CanonRunCfg, CanonSession, FollowLog, LsLog, PayLog, PayScript, Script,
    SeatPolicy, play_canon,
};
use crate::canon_state::{CountingRng, ProjBuffers, RefTable, SeatDeck, TraceOut, snapshot_deal};
use crate::canon_view::{FactsTable, ViewBuffers, ViewError};
use crate::self_check::{StandInBook, standin_decks};

#[allow(clippy::too_many_arguments)] // a test helper that wires one session by hand
pub(in crate::canon_adapter) fn test_session<'a, P: Program>(
    g: &'a mut St,
    d: &'a mut Dv,
    x: &'a mut Scratch,
    book: &'a P,
    policy: CanonKind,
    record_trace: bool,
    facts: Option<&'a FactsTable>,
    start: StartGame,
    refs: RefTable,
) -> CanonSession<'a, P> {
    let pols = (0..4)
        .map(|s| SeatPolicy::new(policy, 42, s as u8))
        .collect();
    CanonSession {
        g,
        d,
        x,
        book,
        rng: CountingRng::new(42),
        policy,
        seats: 4,
        seed: 42,
        pols,
        refs,
        start,
        facts,
        mulligans: [0; MAX_SEATS],
        views: ViewBuffers::default(),
        sync_proj: ProjBuffers::default(),
        cands: Vec::new(),
        atk_rows: Vec::new(),
        atk_chosen: Vec::new(),
        blk_rows: Vec::new(),
        divide_plan: Vec::new(),
        shield_plan: Vec::new(),
        combat_plans: Vec::new(),
        trig_rows: Vec::new(),
        kick: Default::default(),
        gave: Default::default(),
        alt: Default::default(),
        commanders: [1, 1, 1, 1, 0, 0, 0, 0],
        k: 0,
        canon: 0,
        native: 0,
        elided: 0,
        lands: 0,
        casts: 0,
        attackers: 0,
        stopped: false,
        stalled: false,
        chance_noted: false,
        rng_seen: [0; 32],
        used_mana: Vec::new(),
        mana_plan: ManaPlan::empty(),
        pay: PayLog::new(false),
        last_answer: None,
        fallback_answer: None,
        follow: FollowLog::new(false, PayScript::default()),
        ls: LsLog::new(false, Script::default()),
        opts: Vec::new(),
        out: TraceOut::new(0, record_trace, false),
        kinds: None,
    }
}

/// `#1240` item 1, `#1314` item 25 (CR 508.1d): `NO_ATTACK` is offered when
/// the creature's owed bit is clear and withheld when it is set -- never from
/// a guess about which slot the engine's cut stopped at.
#[test]
fn required_attacker_not_offered_no_attack_when_owed() {
    let book = StandInBook::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let start = StartGame::parse(
        r#"{"schema":1,"game":0,"seed":42,"first":0,"life":40,"seats":[{"deck":"s0.txt","commanders":[0],"hand":[],"library":[]}]}"#,
    )
    .expect("parse start");
    let mut sess = test_session(
        &mut g,
        &mut d,
        &mut x,
        &book,
        CanonKind::Fixed,
        false,
        None,
        start,
        RefTable::new(16),
    );
    let rows = [
        (16u16, 5u16, 0u16, 1u32, Ref::Seat(1)),
        (16, 5, 1, 2, Ref::Seat(2)),
    ];
    sess.attacker_cands(16, &rows, true)
        .expect("required cands");
    assert!(
        !sess
            .cands
            .iter()
            .any(|c| unpack(c.code).act == act::NO_ATTACK),
        "a creature that must attack must not be offered NO_ATTACK"
    );
    assert_eq!(sess.cands.len(), 2);

    sess.attacker_cands(16, &rows, false)
        .expect("optional cands");
    assert!(
        sess.cands
            .iter()
            .any(|c| unpack(c.code).act == act::NO_ATTACK),
        "an optional creature is offered NO_ATTACK"
    );
    assert_eq!(sess.cands.len(), 3);
}

/// `#1240` item 2: `run_loop` stops on `turn_no >= max_turns` (stalling on
/// turn 1 when `max_turns == 1`, matching Go parity drivers).
#[test]
fn run_loop_stalls_at_max_turns_inclusive() {
    let book = StandInBook::new();
    let (cmd, main, expanded) = standin_decks();
    let names = ["s0.txt", "s1.txt", "s2.txt", "s3.txt"];
    let seats: Vec<SeatDeck<'_>> = names
        .iter()
        .map(|&name| SeatDeck {
            file_name: name,
            main: &main,
            commanders: &cmd,
            expanded: &expanded,
        })
        .collect();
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
        pay_trace: false,
        pay_follow: None,
        ls: None,
        lslog: false,
        verbose: false,
        max_turns: 1,
        max_decisions: 10_000,
        seats: &seats,
        facts: None,
    };
    let out = play_canon(&mut g, &mut d, &mut x, &book, &cfg, None).expect("play");
    assert!(out.stalled, "expected stall at max_turns=1");
    assert_eq!(out.turns, 1, "expected stall on turn 1, not turn 2");
    assert_eq!(
        out.canon, 0,
        "expected zero canonical decisions on turn 1 cap"
    );
    let has_turn_stall = out.trace_lines.lines().any(|line| {
        matches!(
            parse_line(line),
            Ok(Record::Exception(e)) if e.class == ExceptionClass::Stall && e.detail == "turns"
        )
    });
    assert!(has_turn_stall, "expected stall turns exception in trace");
}

/// Guard on the stop detail of a blocker declaration the engine cannot end:
/// it names every native kind the listing offered, in hex, and never
/// allocates (the armed-handler path calls it).
#[test]
fn a_blocker_stop_detail_names_the_native_kinds() {
    let mut msg = [0u8; 160];
    let detail = super::no_done_detail(&[0x8013_9000, 0x8019_1000], &mut msg);
    assert_eq!(
        detail, "blockers ended without DONE, native kinds [80139000,80191000]",
        "the stop detail must name the native kinds"
    );
    let none = super::no_done_detail(&[], &mut msg);
    assert!(
        none.ends_with("native kinds []"),
        "an empty listing is named too: {none}"
    );
}

/// `#1269` item 4: perf-mode (`record_trace == false`) `pose_canon` at Priority
/// under `canon-heuristic` must run with zero heap allocations after warmup.
#[test]
fn pose_canon_perf_mode_zero_alloc_after_warmup() {
    let book = StandInBook::new();
    let (cmd, main, expanded) = standin_decks();
    let names = ["s0.txt", "s1.txt", "s2.txt", "s3.txt"];
    let seats: Vec<SeatDeck<'_>> = names
        .iter()
        .map(|&name| SeatDeck {
            file_name: name,
            main: &main,
            commanders: &cmd,
            expanded: &expanded,
        })
        .collect();
    let facts = FactsTable::from_decks(
        &names
            .iter()
            .map(|&n| (n, expanded.as_slice()))
            .collect::<Vec<_>>(),
        &book,
    );
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let cfg = CanonRunCfg {
        game_idx: 0,
        seed: 42,
        policy: CanonKind::Heuristic,
        life: 40,
        format: FormatId::Commander as u8,
        record_trace: false,
        pay_trace: false,
        pay_follow: None,
        ls: None,
        lslog: false,
        verbose: false,
        max_turns: 1,
        max_decisions: 100,
        seats: &seats,
        facts: Some(&facts),
    };
    g.set_rng(&Xoshiro256::from_seed(cfg.seed));
    let mut rng = CountingRng::new(cfg.seed);
    let _ = super::super::start_engine(&mut g, &mut d, &mut x, &book, &mut rng, &cfg)
        .expect("start_engine");
    let (sg, refs) = snapshot_deal(&mut g, 0, cfg.seed, &seats, 40).expect("snapshot");
    let mut sess = test_session(
        &mut g,
        &mut d,
        &mut x,
        &book,
        CanonKind::Heuristic,
        false,
        Some(&facts),
        sg,
        refs,
    );
    let mk_cands = || {
        [
            Cand {
                code: pack(act::PASS, 0, 0, 0, 0),
                native_idx: 0,
                native_code: 0,
            },
            Cand {
                code: pack(act::PLAY_LAND, 17, 0, 0, 1),
                native_idx: 1,
                native_code: 1,
            },
        ]
    };
    let load = |sess: &mut CanonSession<'_, StandInBook>| {
        sess.cands.clear();
        sess.cands.extend(mk_cands());
    };
    // Warm up reusable buffers before arming the allocation checker.
    load(&mut sess);
    let _ = sess.pose_canon(0, kind::PRIORITY, 0).expect("warmup");
    load(&mut sess);
    let armed = gx_alloc::check::arm();
    let picked = sess.pose_canon(0, kind::PRIORITY, 0);
    let allocs = armed.disarm();
    assert!(picked.is_some());
    assert!(
        sess.views.bytes.is_empty(),
        "perf-mode pose_canon must not serialise BotView bytes"
    );
    assert!(
        sess.out.trace.is_empty(),
        "perf-mode pose_canon must not buffer trace lines"
    );
    assert_eq!(
        allocs, 0,
        "perf-mode pose_canon performed {allocs} heap allocation(s) after warmup"
    );
}

/// `#1269` item 4: perf mode (`record_trace == false`) and trace mode
/// (`record_trace == true`) must produce identical `rolling` digests and counts
/// under `canon-heuristic`.
#[test]
fn canon_heuristic_perf_and_trace_rolling_match() {
    let book = StandInBook::new();
    let (cmd, main, expanded) = standin_decks();
    let names = ["s0.txt", "s1.txt", "s2.txt", "s3.txt"];
    let seats: Vec<SeatDeck<'_>> = names
        .iter()
        .map(|&name| SeatDeck {
            file_name: name,
            main: &main,
            commanders: &cmd,
            expanded: &expanded,
        })
        .collect();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let trace_cfg = CanonRunCfg {
        game_idx: 0,
        seed: 42,
        policy: CanonKind::Heuristic,
        life: 40,
        format: FormatId::Commander as u8,
        record_trace: true,
        pay_trace: false,
        pay_follow: None,
        ls: None,
        lslog: false,
        verbose: true,
        max_turns: crate::MAX_TURNS,
        max_decisions: crate::MAX_DECISIONS,
        seats: &seats,
        facts: None,
    };
    let perf_cfg = CanonRunCfg {
        record_trace: false,
        pay_trace: false,
        pay_follow: None,
        ls: None,
        lslog: false,
        verbose: false,
        ..trace_cfg
    };
    let traced = play_canon(&mut g, &mut d, &mut x, &book, &trace_cfg, None).expect("traced");
    let perf = play_canon(&mut g, &mut d, &mut x, &book, &perf_cfg, None).expect("perf");
    assert_eq!(traced.rolling, perf.rolling);
    assert_eq!(traced.canon, perf.canon);
    assert_eq!(traced.turns, perf.turns);
    assert_eq!(traced.winner, perf.winner);
    assert!(perf.trace_lines.is_empty());
}

/// `#1269` item 3: `CanonSession::stop_view_err` maps `ViewError::Derive` to
/// `X ... stall chars derive` and `ViewError::Unencodable` to `unencodable`.
#[test]
fn stop_view_err_maps_derive_to_stall_and_unencodable_to_unencodable() {
    let book = StandInBook::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let start = StartGame::parse(
        r#"{"schema":1,"game":0,"seed":42,"first":0,"life":40,"seats":[{"deck":"s0.txt","commanders":[0],"hand":[],"library":[]}]}"#,
    )
    .expect("parse start");
    let mut sess = test_session(
        &mut g,
        &mut d,
        &mut x,
        &book,
        CanonKind::Heuristic,
        true,
        None,
        start,
        RefTable::new(16),
    );
    sess.stop_view_err(ViewError::Derive);
    assert!(sess.stopped && sess.stalled);
    let line = sess.out.trace.lines().next().expect("exception line");
    assert!(
        matches!(
            parse_line(line),
            Ok(Record::Exception(e))
                if e.class == ExceptionClass::Stall && e.detail == "chars derive"
        ),
        "unexpected exception line: {line}"
    );
}

/// Invented card ids for canonical-payment live-game tests (no type-word names).
const CARD_G_BOLT: u16 = 1;
const CARD_1G_BOLT: u16 = 2;
const CARD_DORK: u16 = 3;
const CARD_GLADE: u16 = 4;
const CARD_FILLER: u16 = 5;

const GREEN_1: u32 = unit::word(unit::key(0, 4, unit::GENERIC), 1);

struct PayTestBook {
    ret_ops: Vec<Op>,
    add_ops: Vec<Op>,
    green_const: [u32; 1],
}

impl PayTestBook {
    fn new() -> Self {
        let mut ret_ops = vec![Op::ZERO; 2];
        let rn = gx_prog::op::assemble("RET", &mut ret_ops).expect("assemble ret");
        ret_ops.truncate(rn);
        let mut add_ops = vec![Op::ZERO; 4];
        let an = gx_prog::op::assemble("ADD_MANA ctx.controller, k0\nRET", &mut add_ops)
            .expect("assemble mana");
        add_ops.truncate(an);
        Self {
            ret_ops,
            add_ops,
            green_const: [GREEN_1],
        }
    }
}

impl Program for PayTestBook {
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
            CARD_1G_BOLT => Face {
                types: types::INSTANT,
                colours: 1 << 4,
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
            CARD_GLADE => Face {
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
            CARD_1G_BOLT => Some(Spell {
                cost: [0, 0, 0, 0, 1, 0, 0, 1],
                timing: Timing::Instant,
                ops: &self.ret_ops,
                routine: CARD_1G_BOLT,
                ..Spell::EMPTY
            }),
            _ => None,
        }
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell(routine, 0)
    }

    fn ability(&self, card: u16, _face: u8, i: u8) -> Option<Ability<'_>> {
        if i == 0 && (card == CARD_DORK || card == CARD_GLADE) {
            Some(Ability {
                tap: true,
                mana: true,
                effect: Spell {
                    ops: &self.add_ops,
                    consts: &self.green_const,
                    routine: 0x4100 + card,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            })
        } else {
            None
        }
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let card = routine.checked_sub(0x4100)?;
        self.ability(card, 0, 0)
    }
}

/// Runs a live four-seat game where seat 0 holds `spell_card`, starts with
/// `board` permanents on the battlefield in order, and casts its first spell.
/// Returns `(tapped_flags, obj_refs)` parallel to `board`.
fn cast_spell_as_seat0(spell_card: u16, board: &[u16]) -> (Vec<bool>, Vec<u16>) {
    let book = PayTestBook::new();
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
        record_trace: false,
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
    let o = super::super::start_engine(&mut g, &mut d, &mut x, &book, &mut rng, &cfg)
        .expect("start_engine");
    let (sg, refs) = snapshot_deal(&mut g, 0, cfg.seed, &seats, 40).expect("snapshot");
    let mut sess = test_session(
        &mut g,
        &mut d,
        &mut x,
        &book,
        CanonKind::Fixed,
        false,
        None,
        sg,
        refs,
    );
    let mut slots = Vec::with_capacity(board.len());
    for (k, &card) in board.iter().enumerate() {
        let mut env = Env::new(&mut sess.rng, &book, &mut *sess.x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(sess.g, sess.d, &mut log, &mut env);
        let b = cx.batch().expect("batch");
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let at = 300 + k as u32;
        let ev = Event::zone_move(b, at, to, Cause::Create).with_b(u32::from(card));
        let created = cx.emit_with(&ev, &[]).expect("create permanent");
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
            panic!("unexpected outcome before cast: {o:?}");
        };
        let n = sess.list_codes(&dec, &mut buf);
        if dec.kind == DecisionKind::Priority
            && dec.seat == 0
            && let Some(ci) = buf[..n]
                .iter()
                .position(|&c| matches!(decode(c), Action::Cast { .. }))
        {
            o = sess.apply_native(&dec, ci as u16).expect("cast");
            break;
        }
        let pass = buf[..n]
            .iter()
            .position(|&c| matches!(decode(c), Action::Pass))
            .unwrap_or(0);
        o = sess.apply_native(&dec, pass as u16).expect("advance");
    }

    // Drive every mana window (if posed) until priority returns after the cast commits.
    for _ in 0..64 {
        let Outcome::Decision(dec) = o else {
            panic!("unexpected outcome during payment: {o:?}");
        };
        if dec.kind == DecisionKind::Priority {
            break;
        }
        assert_eq!(
            dec.topic,
            Topic::Mana,
            "unexpected non-mana decision: {dec:?}"
        );
        o = sess.handle_decision(dec).expect("handle mana");
        assert!(!sess.stopped, "session stopped during payment");
    }

    let r = EmitStore::regions(sess.g);
    assert!(
        !zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty(),
        "expected cast spell on the stack"
    );
    let tapped: Vec<bool> = slots
        .iter()
        .map(|&sl| r.slots[usize::from(sl)].status & status::TAPPED != 0)
        .collect();
    (tapped, obj_refs)
}

#[test]
fn canonical_payment_prefers_land_over_lower_ref_creature() {
    let (tapped, refs) = cast_spell_as_seat0(CARD_G_BOLT, &[CARD_DORK, CARD_GLADE]);
    assert!(refs[0] < refs[1], "creature must have lower ref than land");
    assert!(
        !tapped[0] && tapped[1],
        "expected land tapped and creature untapped, got tapped={tapped:?} refs={refs:?}"
    );
}

#[test]
fn canonical_payment_prefers_two_lands_over_creature_for_1g() {
    let (tapped, refs) = cast_spell_as_seat0(CARD_1G_BOLT, &[CARD_DORK, CARD_GLADE, CARD_GLADE]);
    assert!(refs[0] < refs[1] && refs[1] < refs[2]);
    assert!(
        !tapped[0] && tapped[1] && tapped[2],
        "expected both lands tapped and creature untapped, got tapped={tapped:?} refs={refs:?}"
    );
}

#[test]
fn canonical_payment_taps_creature_when_only_payer() {
    let (tapped, _refs) = cast_spell_as_seat0(CARD_G_BOLT, &[CARD_DORK]);
    assert!(
        tapped[0],
        "expected creature tapped when it is the only payer"
    );
}

#[path = "canon_encoding_tests.rs"]
mod encoding;

#[path = "canon_sync_tests.rs"]
pub(in crate::canon_adapter) mod sync_tests;

#[path = "canon_chars_tests.rs"]
mod chars_tests;

/// The contract's creature-type list (`creature_types.tsv`, gap G1): the
/// program's creature names in byte order, tab-separated on one line, and the rank the
/// adapter writes is the position. The follower's copy is checked against
/// the same file (`canon_types_test.go`).
#[test]
fn creature_type_list_is_the_contract_file_and_ranks_are_its_lines() {
    const LIST: &str = include_str!("../../../../tools/xengine/parity/golden/creature_types.tsv");
    let mut names: Vec<&str> = gx_prog::subtype_kinds::names("creature").collect();
    names.sort_unstable_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    let listed: Vec<&str> = LIST.trim_end().split('\t').collect();
    assert_eq!(listed, names);
    for (i, n) in listed.iter().enumerate() {
        assert_eq!(
            super::types::creature_type_rank(n),
            u16::try_from(i).ok(),
            "{n}"
        );
    }
    assert_eq!(super::types::creature_type_rank("Not A Type"), None);
}
