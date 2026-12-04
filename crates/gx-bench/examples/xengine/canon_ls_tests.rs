//! D13, gaussian side: `--script` makes gaussian the follower of a leader
//! trace's `D` records and `--lslog` says what it followed (`ls_script.rs`).
//!
//! The fixture is the stand-in book of `self_check.rs`: two plain creatures
//! attack, and each of those decisions is multi-option (one option per
//! defender, plus `NO_ATTACK`), so one script row can name the option the
//! policy did not take while the other decision is left out entirely.

use gx_oracle::canon::options_hash;
use gx_oracle::trace::{DecisionRec, Record, parse_line};

use super::*;

use crate::canon_adapter::{LsLog, NO_ROW, OPTIONS, STATUSES, Script};

/// What one attackers declaration wrote.
struct AttackRun {
    /// The trace's ATTACK-kind `D` records: `(k, chosen action)`.
    posed: Vec<(u32, u64)>,
    trace: String,
    /// The `L` rows, one per posed decision.
    ls: String,
    counts: [u32; STATUSES],
}

/// Runs seat 0's attackers declaration with `script` as the leader's answer
/// script; the log is on either way, as `--lslog` alone turns it on.
fn run_attackers(script: &str) -> AttackRun {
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
        max_turns: 2,
        max_decisions: 10_000,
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
    sess.out.verbose = true;
    sess.ls = LsLog::new(true, Script::parse(script).expect("the script parses"));
    let o = sess.keep_all_mulligans(o).expect("mulligans");
    let first = EmitStore::regions(sess.g).header.seat_fields[1];
    for at in [300u32, 301] {
        create_permanent(&mut sess, CARD_PLAIN, first, at);
    }
    sess.refs.sync_created(sess.g);
    let dec = advance_to(&mut sess, o, |_, d| {
        d.kind == DecisionKind::DeclareAttackers && d.answerer == first
    });
    let _ = sess.handle_attackers(dec).expect("handle attackers");
    let posed = decisions_of(&sess.out.trace, kind::ATTACK);
    AttackRun {
        posed,
        trace: std::mem::take(&mut sess.out.trace),
        ls: sess.ls.lines().to_owned(),
        counts: sess.ls.counts(),
    }
}

/// The trace's `D` record for decision `k`.
fn decision_of(trace: &str, k: u32) -> DecisionRec {
    for line in trace.lines() {
        if let Ok(Record::Decision(r)) = parse_line(line)
            && r.k == k
        {
            return r;
        }
    }
    panic!("no D record for k={k}");
}

/// The log's `L` rows as `(k, submitted action, status)`.
fn l_rows(ls: &str) -> Vec<(u32, u64, String)> {
    ls.lines()
        .filter(|l| l.starts_with("L\t"))
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            assert_eq!(f.len(), 11, "an L row has 11 fields: {l:?}");
            (
                f[2].parse().expect("a k"),
                u64::from_str_radix(f[7], 16).expect("a hex action"),
                f[9].to_owned(),
            )
        })
        .collect()
}

/// A row whose `n` is not ours is a different option set: the leader's action
/// code is submitted, and the log says `options`.
#[test]
fn a_script_row_with_another_option_set_answers_the_leaders_code() {
    let free = run_attackers("");
    let (k, chosen) = *free.posed.last().expect("both attackers are posed");
    let opts = options_of(&free.trace, k);
    assert!(
        opts.len() > 1,
        "a posed decision offers options: {opts:016x?}"
    );
    let other = *opts
        .iter()
        .find(|&&c| c != chosen)
        .expect("the option the policy did not take");
    let d = decision_of(&free.trace, k);
    assert_eq!((d.n as usize), opts.len(), "the `D` record's own count");
    let script = format!(
        "D\t0\t{k}\t{}\t{}\t{:016x}\t{}\t{:016x}\t0\t{other:016x}\n",
        d.seat,
        d.kind,
        d.purpose,
        d.n + 1,
        options_hash(&opts),
    );
    let followed = run_attackers(&script);
    let answered = followed
        .posed
        .iter()
        .find(|&&(kk, _)| kk == k)
        .expect("the decision is still posed")
        .1;
    assert_eq!(
        answered, other,
        "the leader's code is submitted, not the policy's:{}\n{}",
        followed.ls, followed.trace
    );
    let rows = l_rows(&followed.ls);
    let at: Vec<&(u32, u64, String)> = rows.iter().filter(|r| r.0 == k).collect();
    assert_eq!(at.len(), 1, "one L row per posed decision: {}", followed.ls);
    assert_eq!(at[0].1, other, "the row names the submitted action");
    assert_eq!(at[0].2, "options", "{}", followed.ls);
    assert_eq!(followed.counts[usize::from(OPTIONS)], 1, "{}", followed.ls);
}

/// A decision the leader did not pose falls through to the policy: the answer
/// is the one an unfollowed run makes, the log says `no-row`, and the trace is
/// byte-identical.
#[test]
fn a_decision_the_leader_did_not_pose_is_no_row_and_keeps_the_policy_answer() {
    let free = run_attackers("");
    let followed = run_attackers("");
    assert_eq!(
        followed.trace, free.trace,
        "an empty script leaves the game untouched"
    );
    assert_eq!(followed.posed, free.posed, "the same answers");
    let rows = l_rows(&followed.ls);
    assert_eq!(
        rows.len(),
        free.posed.len() + 1,
        "every posed decision logs one L row (the priority ask first): {}",
        followed.ls
    );
    assert!(rows.iter().all(|r| r.2 == "no-row"), "{}", followed.ls);
    assert_eq!(
        followed.counts[usize::from(NO_ROW)],
        rows.len() as u32,
        "{}",
        followed.ls
    );
    assert_eq!(followed.counts[usize::from(OPTIONS)], 0);
}

/// A script written for another deal stops by name instead of playing a
/// different game, and a script with no header has nothing to compare.
#[test]
fn a_script_of_another_deal_is_refused_by_name() {
    let text = format!(
        "# engine=other commit=x policy=canon-fixed view=masked start={} seats=4 trace=2\n\
         D\t0\t0\t0\t{}\t{:016x}\t2\t0000000000000000\t0\t0000000000000000\n",
        "0".repeat(64),
        kind::ATTACK,
        0u64
    );
    let script = Script::parse(&text).expect("the script parses");
    let err = script
        .verify(&"1".repeat(64), 4)
        .expect_err("another start must stop the run");
    assert!(err.contains("another deal"), "{err}");
    let err = script
        .verify(&"0".repeat(64), 2)
        .expect_err("another seat count");
    assert!(err.contains("seats"), "{err}");
    assert!(script.verify(&"0".repeat(64), 4).is_ok());
    assert!(
        Script::parse("").expect("empty").verify("", 2).is_ok(),
        "a bare D-record file has no start to compare"
    );
}

/// The reader is strict about everything but a truncated last row: a repeated
/// `(game, k)` and a malformed D row are refusals, never a silent guess.
#[test]
fn the_reader_refuses_a_repeated_decision_and_a_malformed_row() {
    let row = format!(
        "D\t0\t0\t0\t{}\t0000000000000000\t2\t0000000000000000\t0\t0000000000000000\n",
        kind::ATTACK
    );
    let err = Script::parse(&(row.clone() + &row)).expect_err("a repeat is refused");
    assert!(err.contains("appears twice"), "{err}");
    let good = format!(
        "D\t0\t3\t0\t{}\t0000000000000000\t2\t0000000000000000\t0\t0000000000000000\n",
        kind::ATTACK
    );
    let bad = "D\t0\t4\t0\tnothex\n".to_owned();
    let err = Script::parse(&(bad + &good)).expect_err("a bad row is refused");
    assert!(err.contains("not a decision record"), "{err}");
    // A trace cut off mid-row loses only that row.
    let script = Script::parse(&(good.clone() + "D\t0\t4\t0\t0x")).expect("a truncated tail");
    assert!(script.find(0, 3).is_some());
    assert!(script.find(0, 4).is_none());
}
