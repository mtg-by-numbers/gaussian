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
