//! XPAY2a: `--pay-trace` writes one `M` record per mana window gaussian pays
//! through (design `xpar-payment-design-1204.md` §4.1, §4.4; D13).
//!
//! The fixtures are invented two-land boards built the way
//! [`super::with_edge_cast`] builds every window: the spell is cast from seat
//! 0's hand, the lands are created untapped, and the driver answers the cast's
//! mana window. The `M` record's steps are the mana each `Action::Mana` really
//! made, read from the pool before and after it.

use gx_oracle::canon::{act, owner_flag, pack};
use gx_oracle::trace::parse_pay;

use super::*;

/// What one payment window wrote: the trace, the board's canonical refs, and
/// the report's `(payments, payments with an unnamed part)`.
struct PayRun {
    trace: String,
    refs: Vec<u16>,
    counts: (u32, u32),
}

/// Runs the cast's mana window with the payment log on or off.
fn run_pay(spell: u16, board: &[(u32, u16)], pay: bool) -> PayRun {
    with_edge_cast(
        spell,
        board,
        false,
        true,
        |sess, _, _| {
            if pay {
                sess.pay.enable();
            }
        },
        move |sess, mut o, b| {
            // The same Grain Rule 10 code the cast's `D` record carries (the
            // fixture applies the cast directly, so it names it here).
            let purpose = pack(act::CAST, b.refs[0], 0, 0, owner_flag(Some(0)));
            sess.pay_note_action(purpose);
            for _ in 0..64 {
                let Outcome::Decision(dec) = o else {
                    panic!("unexpected outcome during payment: {o:?}");
                };
                if dec.kind == DecisionKind::Priority {
                    break;
                }
                o = sess.handle_decision(dec).expect("handle mana");
            }
            PayRun {
                trace: std::mem::take(&mut sess.out.trace),
                refs: b.refs.clone(),
                counts: sess.pay.counts(),
            }
        },
    )
}

/// The `M` lines of a trace.
fn m_lines(trace: &str) -> Vec<&str> {
    trace.lines().filter(|l| l.starts_with("M\t")).collect()
}

#[test]
fn a_cast_paid_from_two_lands_writes_one_m_record() {
    let PayRun { trace, refs, .. } =
        run_pay(CARD_TIDE, &[(300, CARD_ISLE), (301, CARD_ISLE)], true);
    let m = m_lines(&trace);
    assert_eq!(m.len(), 1, "expected exactly one M line:\n{trace}");
    let rec = parse_pay(m[0]).expect("the M line parses");
    assert_eq!(rec.seat, 0);
    assert_eq!(rec.n, 0, "the first payment at this k is ordinal 0");
    assert_eq!(
        rec.purpose,
        pack(act::CAST, refs[0], 0, 0, owner_flag(Some(0))),
        "a cast's window carries the cast's Grain Rule 10 purpose"
    );
    assert_eq!(rec.cost, "01/010000", "the locked cost {{1}}{{U}}");
    assert_eq!(rec.pool, "000000", "both units were spent");

    let steps: Vec<&str> = rec.steps.split(',').collect();
    assert_eq!(steps.len(), 2, "two lands, two steps: {}", rec.steps);
    let mut order = Vec::new();
    for s in &steps {
        let (obj, counts) = s.split_once('/').expect("a mana step is RRRR/WUBRGC");
        assert_eq!(counts, "010000", "each land made one blue: {s}");
        order.push(u16::from_str_radix(obj, 16).expect("a hex ref"));
    }
    let mut want = refs.clone();
    want.sort_unstable();
    assert_eq!(order, want, "steps in activation order (ascending ref)");
}

#[test]
fn a_two_mana_source_leaves_its_surplus_in_the_pool_record() {
    let PayRun { trace, .. } = run_pay(CARD_G_BOLT, &[(300, CARD_PAIR)], true);
    let m = m_lines(&trace);
    assert_eq!(m.len(), 1, "expected exactly one M line:\n{trace}");
    let rec = parse_pay(m[0]).expect("the M line parses");
    assert_eq!(rec.cost, "00/000010", "the locked cost {{G}}");
    let steps: Vec<&str> = rec.steps.split(',').collect();
    assert_eq!(steps.len(), 1, "one activation pays the whole cost");
    assert!(
        steps[0].ends_with("/000020"),
        "the step made two green: {}",
        steps[0]
    );
    assert_eq!(
        rec.pool, "000010",
        "one green of the two is left after the payment"
    );
}

#[test]
fn a_branchy_source_is_written_unknown_and_counted() {
    // The conditional land's ability adds through a branch, so the amount is
    // not settled before it runs: the record says `~unknown` rather than
    // dropping the step or guessing a count.
    let PayRun { trace, counts, .. } = run_pay(CARD_G_BOLT, &[(300, CARD_COND)], true);
    let m = m_lines(&trace);
    assert_eq!(m.len(), 1, "expected exactly one M line:\n{trace}");
    let rec = parse_pay(m[0]).expect("the M line parses");
    assert_eq!(rec.steps, "~unknown", "the unnamed part is never dropped");
    assert_eq!(rec.cost, "00/000010", "the locked cost {{G}}");
    assert_eq!(counts, (1, 1), "one payment, one with an unnamed part");
}

#[test]
fn no_m_record_without_the_flag() {
    let board: &[(u32, u16)] = &[(300, CARD_ISLE), (301, CARD_ISLE)];
    let off = run_pay(CARD_TIDE, board, false).trace;
    let on = run_pay(CARD_TIDE, board, true).trace;
    assert!(
        m_lines(&off).is_empty(),
        "without --pay-trace the run writes no M record:\n{off}"
    );
    assert_eq!(m_lines(&on).len(), 1, "the flag is what writes it:\n{on}");
    // The flag adds the `M` bytes and changes nothing else: no answer, no
    // sync point, no exception.
    let stripped: String = on
        .lines()
        .filter(|l| !l.starts_with("M\t"))
        .map(|l| format!("{l}\n"))
        .collect();
    assert_eq!(
        stripped, off,
        "the trace without its M lines must equal the run without the flag"
    );
}

#[test]
fn a_hybrid_announce_is_answered_unposed_without_the_flag() {
    // The hybrid pip's split is settled by the payment (G2), with the payment
    // log off as well: no `unsupported cast announce` stop.
    let board: &[(u32, u16)] = &[(300, CARD_DUAL), (301, CARD_DUAL)];
    let run = run_pay(CARD_HYBRID, board, false);
    assert!(
        !run.trace.contains("unsupported cast announce"),
        "{}",
        run.trace
    );
    assert!(
        run.trace.lines().all(|l| !l.starts_with("X\t")),
        "{}",
        run.trace
    );
}

#[test]
fn a_hybrid_announce_with_one_listed_way_is_answered_unposed() {
    // A board of green alone lists only the `{G}` way of the `{R/G}` pip
    // (option 1): the leader takes the first way listed, not option 0, so the
    // cast is not stopped as `unsupported cast announce` (#3437).
    let run = run_pay(CARD_HYBRID, &[(300, CARD_PAIR)], false);
    assert!(
        run.trace.lines().all(|l| !l.starts_with("X\t")),
        "{}",
        run.trace
    );
}

// XPAY2b: the follower. The same fixtures, driven by a leader's `M` record
// instead of the canonical plan (design §4.3).

/// What one following window did: the trace, the board's refs, whether the run
/// stopped, and the run's `pay_policy_diff`.
struct FollowRun {
    trace: String,
    refs: Vec<u16>,
    tapped: Vec<bool>,
    stopped: bool,
    policy_diff: u32,
    /// XPAY5: the offered-set statistic and its side lines.
    offer_diff: u32,
    offer_lines: Vec<String>,
}

/// One `M` line for the fixture's first payment: game 0, seat 0, ordinal 0, at
/// the `k` the fixture's window is posed under (the driver poses no canonical
/// decision before it, so `k` is 0).
fn m_line(purpose: u64, steps: &str, cost: &str, pool: &str) -> String {
    format!("M\t0\t0\t0\t{purpose:016x}\t0\t{steps}\t{cost}\t{pool}\n")
}

/// Runs the cast's mana window as a follower of the script `script` builds from
/// the board (so it can name the board's refs). `tap` taps board slots before
/// the cast, so a source the record names is not offered.
fn run_follow<F>(spell: u16, board: &[(u32, u16)], tap: &[usize], script: F) -> FollowRun
where
    F: Fn(u64, &EdgeBoard) -> String,
{
    let tap = tap.to_vec();
    with_edge_cast(
        spell,
        board,
        false,
        true,
        move |sess, _, b| {
            for &i in &tap {
                let slot = b.slots[i];
                EmitStore::regions(sess.g).slots[usize::from(slot)].status |= status::TAPPED;
            }
        },
        move |sess, mut o, b| {
            // The cast's own Grain Rule 10 code, as the leader's `M` record
            // carries it.
            let purpose = sess.cast_purpose();
            let text = script(purpose, b);
            let parsed = PayScript::parse(&text).expect("the script parses");
            assert_eq!(parsed.len(), 1, "one payment in the fixture: {text}");
            sess.follow = FollowLog::new(true, parsed);
            sess.follow_note_action(purpose);
            for _ in 0..64 {
                let Outcome::Decision(dec) = o else {
                    panic!("unexpected outcome during payment: {o:?}");
                };
                if dec.kind == DecisionKind::Priority {
                    break;
                }
                o = sess.handle_decision(dec).expect("handle mana");
            }
            let r = EmitStore::regions(sess.g);
            let tapped = b
                .slots
                .iter()
                .map(|&sl| r.slots[usize::from(sl)].status & status::TAPPED != 0)
                .collect();
            FollowRun {
                trace: std::mem::take(&mut sess.out.trace),
                refs: b.refs.clone(),
                tapped,
                stopped: sess.stopped,
                policy_diff: sess.follow.policy_diff(),
                offer_diff: sess.follow.offer_diff(),
                offer_lines: sess.follow.offer_lines().to_vec(),
            }
        },
    )
}

/// The `X` records of a trace, as their `detail` field.
fn x_details(trace: &str) -> Vec<String> {
    trace
        .lines()
        .filter(|l| l.starts_with("X\t"))
        .map(|l| l.split('\t').nth(4).unwrap_or("").to_owned())
        .collect()
}

/// The mana step naming `aref` that made one unit of type `t`.
fn step_of(aref: u16, t: usize) -> String {
    let mut counts = [0u8; unit::TYPES];
    counts[t] = 1;
    let s: String = counts.iter().map(|n| format!("{n:x}")).collect();
    format!("{aref:04x}/{s}")
}

#[test]
fn a_source_only_the_leader_offers_is_counted() {
    // XPAY5: the leader's window offered a third land (it had one the follower
    // had tapped, CR 302.6), so the two sides disagree about which other
    // sources could have paid. The window still follows the record exactly, so
    // there is no `X`: a wrongly offered source is a report line and a count,
    // never a class, and the follower must not stop for it (design §2 option
    // (c), §6).
    let res = run_follow(
        CARD_TIDE,
        &[(300, CARD_ISLE), (301, CARD_ISLE), (302, CARD_ISLE)],
        &[2],
        |purpose, b| {
            let steps = format!("{},{}", step_of(b.refs[0], 1), step_of(b.refs[1], 1));
            // The leader offered all three lands' blue; the third was tapped on
            // this side before the window opened.
            let mut all = b.refs.clone();
            all.sort_unstable();
            let offer = format!("{:04x}:U,{:04x}:U,{:04x}:U", all[0], all[1], all[2]);
            format!("M\t0\t0\t0\t{purpose:016x}\t0\t{steps}\t01/010000\t000000\toffer={offer}\n")
        },
    );
    assert!(
        !res.stopped,
        "a report-only difference must not stop the run: {:?}",
        x_details(&res.trace)
    );
    assert!(
        x_details(&res.trace).is_empty(),
        "report-only: no X record at all, got {:?}",
        x_details(&res.trace)
    );
    assert_eq!(res.offer_diff, 1, "one window, one offered-set difference");
    assert_eq!(res.offer_lines.len(), 1, "{:?}", res.offer_lines);
    let want = format!("0\t0\t0\t{:04x}:U\t-", res.refs[2]);
    assert_eq!(
        res.offer_lines[0], want,
        "the line names both sides' extras"
    );
}

#[test]
fn a_follower_taps_the_leaders_sources_not_its_own() {
    // Three blue sources. The canonical plan takes the two lowest refs; the
    // leader's record names the two highest, and the follower repeats that.
    let res = run_follow(
        CARD_TIDE,
        &[(300, CARD_ISLE), (301, CARD_ISLE), (302, CARD_ISLE)],
        &[],
        |purpose, b| {
            let steps = format!("{},{}", step_of(b.refs[2], 1), step_of(b.refs[1], 1));
            m_line(purpose, &steps, "01/010000", "000000")
        },
    );
    assert!(
        !res.stopped,
        "the follower must not stop: {:?}",
        x_details(&res.trace)
    );
    assert!(
        x_details(&res.trace).is_empty(),
        "{:?}",
        x_details(&res.trace)
    );
    assert_eq!(
        res.tapped,
        vec![false, true, true],
        "the leader's two sources are tapped and the lowest ref is left alone"
    );
}

#[test]
fn a_source_the_follower_does_not_offer_stops_with_follow_not_offered() {
    // The record names a land the leader tapped before this window: gaussian
    // does not offer it, so the payment cannot be followed.
    let res = run_follow(
        CARD_TIDE,
        &[(300, CARD_ISLE), (301, CARD_ISLE)],
        &[0],
        |purpose, b| {
            let steps = format!("{},{}", step_of(b.refs[0], 1), step_of(b.refs[1], 1));
            m_line(purpose, &steps, "01/010000", "000000")
        },
    );
    assert!(res.stopped, "the run must stop");
    let x = x_details(&res.trace);
    assert_eq!(x.len(), 1, "{x:?}");
    assert!(
        x[0].starts_with(&format!("not-offered {:04x}", res.refs[0])),
        "{x:?}"
    );
}

#[test]
fn a_wrong_locked_cost_stops_with_follow_cost() {
    // The record's cost is not the cost gaussian locked at 601.2f.
    let res = run_follow(
        CARD_TIDE,
        &[(300, CARD_ISLE), (301, CARD_ISLE)],
        &[],
        |purpose, b| {
            let steps = format!("{},{}", step_of(b.refs[0], 1), step_of(b.refs[1], 1));
            m_line(purpose, &steps, "02/010000", "000000")
        },
    );
    assert!(res.stopped, "the run must stop");
    let x = x_details(&res.trace);
    assert_eq!(x.len(), 1, "{x:?}");
    assert!(x[0].starts_with("cost "), "{x:?}");
}

#[test]
fn a_pool_mismatch_stops_with_follow_pool() {
    // The steps and the cost are the leader's, but the pool the record leaves
    // is not the pool this payment leaves.
    let res = run_follow(
        CARD_TIDE,
        &[(300, CARD_ISLE), (301, CARD_ISLE)],
        &[],
        |purpose, b| {
            let steps = format!("{},{}", step_of(b.refs[0], 1), step_of(b.refs[1], 1));
            m_line(purpose, &steps, "01/010000", "000010")
        },
    );
    assert!(res.stopped, "the run must stop");
    assert_eq!(x_details(&res.trace), vec!["pool".to_owned()]);
}

#[test]
fn the_policy_difference_is_counted_not_reported() {
    // The leader's set differs from gaussian's own canonical set: the old G5
    // noise, now a statistic of the run and never an `X`.
    let res = run_follow(
        CARD_TIDE,
        &[(300, CARD_ISLE), (301, CARD_ISLE), (302, CARD_ISLE)],
        &[],
        |purpose, b| {
            let steps = format!("{},{}", step_of(b.refs[2], 1), step_of(b.refs[1], 1));
            m_line(purpose, &steps, "01/010000", "000000")
        },
    );
    assert!(!res.stopped, "{:?}", x_details(&res.trace));
    assert_eq!(res.policy_diff, 1, "one window, one different set");
}

#[test]
fn a_follower_answers_the_flex_announce_from_the_row_cost() {
    // A hybrid {R/G} pip: the record's cost paid red, so the follower announces
    // red — announced green, the locked cost would not be the leader's and the
    // window would stop with `follow cost`.
    let res = run_follow(
        CARD_HYBRID,
        &[(300, CARD_DUAL), (301, CARD_DUAL)],
        &[],
        |purpose, b| {
            let steps = format!("{},{}", step_of(b.refs[0], 3), step_of(b.refs[1], 3));
            m_line(purpose, &steps, "01/000100", "000000")
        },
    );
    assert!(
        !res.stopped,
        "the follower must not stop: {:?}",
        x_details(&res.trace)
    );
    assert!(
        x_details(&res.trace).is_empty(),
        "{:?}",
        x_details(&res.trace)
    );
    assert!(res.tapped[0] && res.tapped[1], "{:?}", res.tapped);
}

#[test]
fn a_window_the_leader_never_paid_stops_with_follow_no_script() {
    // The trace's only record is another game's, so this window has no script.
    let res = run_follow(
        CARD_TIDE,
        &[(300, CARD_ISLE), (301, CARD_ISLE)],
        &[],
        |purpose, b| {
            let steps = format!("{},{}", step_of(b.refs[0], 1), step_of(b.refs[1], 1));
            format!("M\t9\t0\t0\t{purpose:016x}\t0\t{steps}\t01/010000\t000000\n")
        },
    );
    assert!(res.stopped, "the run must stop");
    let x = x_details(&res.trace);
    assert_eq!(x.len(), 1, "{x:?}");
    assert!(x[0].starts_with("no-script"), "{x:?}");
}

#[test]
fn a_window_under_another_purpose_stops_with_script_mismatch() {
    // The leader recorded this window for a different cast or activation.
    let res = run_follow(
        CARD_TIDE,
        &[(300, CARD_ISLE), (301, CARD_ISLE)],
        &[],
        |purpose, b| {
            let steps = format!("{},{}", step_of(b.refs[0], 1), step_of(b.refs[1], 1));
            m_line(purpose ^ 1, &steps, "01/010000", "000000")
        },
    );
    assert!(res.stopped, "the run must stop");
    let x = x_details(&res.trace);
    assert_eq!(x.len(), 1, "{x:?}");
    assert!(x[0].starts_with("script-mismatch"), "{x:?}");
}
