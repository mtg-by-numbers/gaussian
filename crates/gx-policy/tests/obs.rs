//! Contract tests for `gx_policy::obs`, `Policy::note`, and `answer_with`.

gx_alloc::install!();

#[path = "obs/harness.rs"]
mod harness;

use gx_encode::{Pending, SeatView};
use gx_policy::obs::text::{self, Line, ParseError, ParsedDecision, ParsedShadow};
use gx_policy::obs::{
    ChildRec, Counters, DecisionRec, EvalRec, MAX_ROLLOUT_ANSWERS, NoSink, Note, RolloutRec,
    Sampled, SearchRec, ShadowRec, Sink, Tee, TimingRec, TraceSink, WorkRec,
};
use gx_policy::{Ctx, First, Info, Policy, Random, Tier};
use harness::{N, load, play_plain, play_with};

const OBS_GOLDEN: &str = include_str!("golden/obs_lines.tsv");

#[test]
fn no_sink_is_zero_sized_and_disabled() {
    const {
        assert!(core::mem::size_of::<NoSink>() == 0);
        assert!(!NoSink::ON);
        assert!(!Sampled::<NoSink>::ON);
        assert!(!Tee::<NoSink, NoSink>::ON);
        assert!(Counters::ON);
        assert!(TraceSink::<String>::ON);
        assert!(Sampled::<Counters>::ON);
        assert!(Tee::<NoSink, Counters>::ON);
    }

    // `Policy` remains object safe after adding `fn note(&self) -> Note`.
    let dyn_pol: &dyn Policy = &First;
    assert_eq!(dyn_pol.note(), Note::NONE);
    assert!(dyn_pol.note().is_exact());
    assert!(!dyn_pol.note().has_eval());
}

struct Samples {
    decs: [DecisionRec; 2],
    evals: [EvalRec; 2],
    searches: [SearchRec; 2],
    child: ChildRec,
    work: WorkRec,
    rollouts: [RolloutRec; 2],
    shadows: [ShadowRec; 2],
    timing: TimingRec,
}

fn sample_records() -> Samples {
    let decs = [
        DecisionRec {
            g: 0,
            k: 0,
            seat: 1,
            policy: "heuristic",
            digest: 0x0123_4567_89ab_cdef,
            native: 2,
            n: 5,
            level: 0,
            exact: true,
        },
        DecisionRec {
            g: 1,
            k: 7,
            seat: 2,
            policy: "net-test",
            digest: 0xfedc_ba98_7654_3210,
            native: 0,
            n: 3,
            level: 2,
            exact: false,
        },
    ];
    let evals = [
        EvalRec {
            g: 0,
            k: 0,
            evals: 1,
            batch: 1,
            top: [12_000, -4_500],
            value: [16_384, 16_384, 16_384, 16_384, 0, 0, 0, 0],
            seats: 4,
        },
        EvalRec {
            g: 0,
            k: 1,
            evals: 2,
            batch: 8,
            top: [0, 0],
            value: [0; 8],
            seats: 0,
        },
    ];
    let searches = [
        SearchRec {
            g: 0,
            k: 0,
            budget_sims: 64,
            sims_done: 64,
            nodes: 40,
            max_depth: 6,
            rollout_decisions: 256,
            evals: 32,
            batches: 4,
            truncated: false,
            stop: 0,
            seed: 0x2a,
        },
        SearchRec {
            g: 1,
            k: 3,
            budget_sims: 128,
            sims_done: 19,
            nodes: 14,
            max_depth: 3,
            rollout_decisions: 57,
            evals: 10,
            batches: 2,
            truncated: true,
            stop: 2,
            seed: 0xdead_beef_cafe_babe,
        },
    ];
    let child = ChildRec {
        g: 0,
        k: 0,
        rank: 0,
        option: 2,
        action: 0x3000_1000_0000_0001,
        visits: 48,
        mean_q16: 24_576,
        prior_q16: 32_768,
    };
    let work = WorkRec {
        g: 0,
        k: 0,
        cells: 10_911,
        macs: 244_000,
        kernel_calls: 12,
    };
    let rollouts = [
        RolloutRec::from_slice(0, 0, 0, &[0, 2, 1, 0]),
        RolloutRec::from_slice(0, 0, 1, &[]),
    ];
    let shadows = [
        ShadowRec {
            g: 0,
            k: 0,
            policy: "first",
            chosen: 0,
            value: -128,
            agree: false,
        },
        ShadowRec {
            g: 0,
            k: 1,
            policy: "heuristic",
            chosen: 2,
            value: 16_384,
            agree: true,
        },
    ];
    let timing = TimingRec {
        g: 0,
        k: 0,
        nanos: 42_190,
    };
    Samples {
        decs,
        evals,
        searches,
        child,
        work,
        rollouts,
        shadows,
        timing,
    }
}

#[test]
fn golden_lines_format_and_parse_roundtrip() {
    let s = sample_records();
    let mut out = String::new();
    {
        let mut sink = TraceSink::new(&mut out);
        for d in &s.decs {
            sink.decision(d);
        }
        for e in &s.evals {
            sink.eval(e);
        }
        for q in &s.searches {
            sink.search(q);
        }
        sink.child(&s.child);
        sink.work(&s.work);
        for r in &s.rollouts {
            sink.rollout(r);
        }
        for h in &s.shadows {
            sink.shadow(h);
        }
        sink.write_timing(&s.timing);
        assert!(!sink.failed());
    }

    let golden_lines: Vec<&str> = OBS_GOLDEN
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    let emitted_lines: Vec<&str> = out.lines().collect();
    assert_eq!(emitted_lines, golden_lines, "golden obs_lines.tsv mismatch");

    let expected = [
        Line::Decision(ParsedDecision::from_rec(&s.decs[0])),
        Line::Decision(ParsedDecision::from_rec(&s.decs[1])),
        Line::Eval(s.evals[0]),
        Line::Eval(s.evals[1]),
        Line::Search(s.searches[0]),
        Line::Search(s.searches[1]),
        Line::Child(s.child),
        Line::Work(s.work),
        Line::Rollout(s.rollouts[0]),
        Line::Rollout(s.rollouts[1]),
        Line::Shadow(ParsedShadow::from_rec(&s.shadows[0])),
        Line::Shadow(ParsedShadow::from_rec(&s.shadows[1])),
        Line::Timing(s.timing),
    ];
    assert_eq!(golden_lines.len(), expected.len());

    // Parsing allocates nothing.
    let armed = gx_alloc::check::arm();
    for (line, want) in golden_lines.iter().zip(expected.iter()) {
        assert_eq!(text::parse_line(line), Ok(*want), "line: {line}");
    }
    assert_eq!(armed.disarm(), 0, "parse_line allocated");
}

#[test]
fn parse_line_rejects_malformed_inputs() {
    assert_eq!(text::parse_line(""), Err(ParseError::EmptyLine));
    assert_eq!(text::parse_line("Z\t0\t0"), Err(ParseError::UnknownTag));
    assert_eq!(
        text::parse_line("T\t0\t0"),
        Err(ParseError::WrongFieldCount)
    );
    assert_eq!(
        text::parse_line("T\t0\t0\t1\t2"),
        Err(ParseError::WrongFieldCount)
    );
    assert_eq!(
        text::parse_line("A\t0\t0\tp\t0123456789ABCDEF\t0\t0\t1"),
        Err(ParseError::InvalidHex)
    );
    assert_eq!(
        text::parse_line("A\t0\t0\tp\t0123456789abcdef\t0\t0\t2"),
        Err(ParseError::InvalidBool)
    );
    assert_eq!(
        text::parse_line("V\t0\t0\t1\t1\t0\t0\t1\t2\t3\t4\t5\t6\t7\t8\t9"),
        Err(ParseError::TooManyValues)
    );
    let too_many = format!(
        "R\t0\t0\t0\t{}",
        vec!["0"; MAX_ROLLOUT_ANSWERS + 1].join(",")
    );
    assert_eq!(text::parse_line(&too_many), Err(ParseError::TooManyAnswers));
}

#[test]
fn sampled_is_deterministic_and_hits_expected_rate() {
    const TOTAL: u32 = 10_000;
    const SEED: u64 = 0x1234_5678_9abc_def0;
    const SALT: u64 = 0x7361_6d70_6c65_0000;

    let run = |every: u32| -> (Vec<u32>, Counters) {
        let mut s = Sampled::new(Counters::new(), SEED, every, SALT);
        let mut picked = Vec::new();
        for k in 0..TOTAL {
            if s.takes(k) {
                picked.push(k);
            }
            s.decision(&DecisionRec {
                g: 0,
                k,
                seat: 0,
                policy: "first",
                digest: 0,
                native: 0,
                n: 1,
                level: 0,
                exact: true,
            });
            s.work(&WorkRec {
                g: 0,
                k,
                cells: 10,
                macs: 20,
                kernel_calls: 1,
            });
        }
        (picked, s.inner)
    };

    let (p1, c1) = run(10);
    let (p2, c2) = run(10);
    assert_eq!(p1, p2, "Sampled must choose the exact same decisions");
    assert_eq!(c1, c2);
    assert_eq!(c1.decisions, p1.len() as u64);
    assert_eq!(c1.cells, p1.len() as u64 * 10);
    assert!(
        (900..=1100).contains(&p1.len()),
        "every=10 of {TOTAL} picked {}, expected ~1000",
        p1.len()
    );

    let (p100, _) = run(100);
    assert!(
        (60..=140).contains(&p100.len()),
        "every=100 of {TOTAL} picked {}, expected ~100",
        p100.len()
    );
    assert_eq!(run(1).0.len(), TOTAL as usize);
    assert_eq!(run(0).0.len(), 0);
}

#[test]
fn counters_and_tee_accumulate_records() {
    let s = sample_records();
    let mut text_buf = String::new();
    let mut tee = Tee::new(Counters::new(), TraceSink::new(&mut text_buf));
    for d in &s.decs {
        tee.decision(d);
    }
    for e in &s.evals {
        tee.eval(e);
    }
    for q in &s.searches {
        tee.search(q);
    }
    tee.child(&s.child);
    tee.work(&s.work);
    for r in &s.rollouts {
        tee.rollout(r);
    }
    for h in &s.shadows {
        tee.shadow(h);
    }
    let c = tee.a;
    assert_eq!(c.decisions, 2);
    assert_eq!(c.evals, 3);
    assert_eq!(c.eval_rows, 1 + 16);
    assert_eq!(c.batches, 6);
    assert_eq!(c.sims, 64 + 19);
    assert_eq!(c.nodes, 40 + 14);
    assert_eq!(c.rollout_decisions, 256 + 57);
    assert_eq!(c.truncations, 1);
    assert_eq!(c.cells, 10_911);
    assert_eq!(c.macs, 244_000);
    assert!(!tee.b.failed());
    assert_eq!(text_buf.lines().count(), 12);
}

#[derive(Clone, Copy)]
struct NotedFirst {
    last: Note,
}

static NOTED_INFO: Info = Info {
    name: "noted-first",
    tier: Tier::Experimental,
    needs_autopay: true,
    needs_chars: false,
    memory_bytes: core::mem::size_of::<Note>() as u16,
};

impl Policy for NotedFirst {
    fn info(&self) -> &'static Info {
        &NOTED_INFO
    }

    fn reset(&mut self, _seed: u64, _seat: u8) {
        self.last = Note::NONE;
    }

    fn choose(&mut self, _v: &SeatView<'_>, _p: &Pending<'_>, cx: &Ctx) -> u16 {
        self.last = Note {
            evals: 1,
            batch: 4,
            level: 1,
            value: [16_384, 16_384, 16_384, 16_384, 0, 0, 0, 0],
            seats: 4,
            top: [cx.ordinal as i32, 0],
            has: Note::HAS_EVAL,
        };
        0
    }

    fn note(&self) -> Note {
        self.last
    }
}

#[test]
fn answer_with_matches_answer_on_real_game_and_counts() {
    let c = load();
    let seed = 11;

    let plain = play_plain(&c, seed, &mut [Random; N]);
    assert!(plain.order.len() > 4, "expected a real game");

    let mut no_sink = NoSink;
    let with_no_sink = play_with(&c, seed, &mut [Random; N], &mut no_sink);
    assert_eq!(
        with_no_sink, plain,
        "answer_with::<NoSink> must match answer bit for bit"
    );

    let mut counters = Counters::new();
    let with_counters = play_with(&c, seed, &mut [Random; N], &mut counters);
    assert_eq!(with_counters, plain);
    assert_eq!(counters.decisions, plain.order.len() as u64);
    assert_eq!(counters.evals, 0);
    assert_eq!(counters.eval_rows, 0);

    // A policy reporting a `Note` with `HAS_EVAL` triggers `sink.eval` too.
    let mut noted_counters = Counters::new();
    let mut pols = [NotedFirst { last: Note::NONE }; N];
    let noted = play_with(&c, seed, &mut pols, &mut noted_counters);
    let n = noted.order.len() as u64;
    assert!(n > 4);
    assert_eq!(noted_counters.decisions, n);
    assert_eq!(noted_counters.evals, n);
    assert_eq!(noted_counters.eval_rows, n * 4);
}
