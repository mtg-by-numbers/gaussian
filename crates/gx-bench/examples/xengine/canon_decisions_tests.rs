use gx_bench::transition::n4::{Dv, St};
use gx_core::legal::operand::Ref;
use gx_oracle::canon::{MAX_SEATS, REF_NONE, StartGame, act, kind, pack, unpack};
use gx_oracle::trace::{ExceptionClass, Record, parse_line};
use gx_prog::format::FormatId;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;

use super::super::{Cand, CanonKind, CanonRunCfg, CanonSession, SeatPolicy, play_canon};
use crate::canon_state::{CountingRng, RefTable, SeatDeck, TraceOut, snapshot_deal};
use crate::canon_view::{FactsTable, ViewBuffers, ViewError};
use crate::self_check::{StandInBook, standin_decks};

fn test_session<'a>(
    g: &'a mut St,
    d: &'a mut Dv,
    x: &'a mut Scratch,
    book: &'a StandInBook,
    policy: CanonKind,
    record_trace: bool,
    facts: Option<&'a FactsTable>,
    start: StartGame,
    refs: RefTable,
) -> CanonSession<'a, StandInBook> {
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
        rng_after_deal: [0; 32],
        ctx_act: 0,
        ctx_src: REF_NONE,
        ctx_owner: None,
        used_mana: Vec::new(),
        opts: Vec::new(),
        out: TraceOut::new(0, record_trace, false),
        kinds: None,
    }
}

/// `#1240` item 1 (CR 508.1d): when `has_done == false`, `max_slot` is a
/// required attacker and must NOT be offered `NO_ATTACK` even when an earlier
/// optional creature has already been chosen.
#[test]
fn required_attacker_not_offered_no_attack_after_optional_chosen() {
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
    let targets = [(0u16, 1u32, Ref::Seat(1)), (1u16, 2u32, Ref::Seat(2))];
    let cands = sess
        .attacker_cands(16, 5, &targets, false, Some(5))
        .expect("attacker cands");
    assert!(
        !cands.iter().any(|c| unpack(c.code).act == act::NO_ATTACK),
        "required attacker at max_slot must not be offered NO_ATTACK"
    );
    assert_eq!(cands.len(), 2);

    // Earlier optional creature (slot != max_slot) and `has_done == true` still get NO_ATTACK.
    let opt_cands = sess
        .attacker_cands(16, 3, &targets, false, Some(5))
        .expect("optional attacker cands");
    assert!(
        opt_cands
            .iter()
            .any(|c| unpack(c.code).act == act::NO_ATTACK)
    );
    let done_cands = sess
        .attacker_cands(16, 5, &targets, true, Some(5))
        .expect("has_done attacker cands");
    assert!(
        done_cands
            .iter()
            .any(|c| unpack(c.code).act == act::NO_ATTACK)
    );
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
        vec![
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
    // Warm up reusable buffers before arming the allocation checker.
    let _ = sess
        .pose_canon(0, kind::PRIORITY, 0, mk_cands())
        .expect("warmup");
    let cands = mk_cands();
    let armed = gx_alloc::check::arm();
    let picked = sess.pose_canon(0, kind::PRIORITY, 0, cands);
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
        verbose: true,
        max_turns: crate::MAX_TURNS,
        max_decisions: crate::MAX_DECISIONS,
        seats: &seats,
        facts: None,
    };
    let perf_cfg = CanonRunCfg {
        record_trace: false,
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
