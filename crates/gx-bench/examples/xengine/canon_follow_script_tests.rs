//! The `M` script a follower reads (XPAY2b; design §4.1, §4.2).
//!
//! The parser is the other half of the leader writer (`canon_follow.rs`): what
//! `write_pay` writes, `PayScript::parse` has to read back into the same steps,
//! locked cost and pool, and the window lookup has to find it by the key the
//! design names, `(g, k, seat, purpose, n)`.

use super::*;

const PURPOSE: u64 = 0x3000_0000_0014_0001;

fn line(k: u32, seat: u8, purpose: u64, n: u16, steps: &str, cost: &str, pool: &str) -> String {
    format!("M\t3\t{k}\t{seat}\t{purpose:016x}\t{n}\t{steps}\t{cost}\t{pool}\n")
}

#[test]
fn a_record_parses_into_its_steps_cost_and_pool() {
    let text = line(
        12,
        2,
        PURPOSE,
        0,
        "0114/010000,~life:2",
        "01/000100",
        "000000,r000100",
    );
    let script = PayScript::parse(&text).expect("parses");
    assert_eq!(script.len(), 1);
    let row = script.row(0).expect("one row");
    let steps = row.steps();
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].kind, STEP_MANA);
    assert_eq!(steps[0].arg, 0x0114);
    assert_eq!(steps[0].mana, [0, 1, 0, 0, 0, 0]);
    assert_eq!(steps[1].kind, STEP_LIFE, "a life part names its amount");
    assert_eq!(steps[1].arg, 2);
    assert_eq!(
        row.cost,
        [0, 0, 0, 1, 0, 0, 0, 1],
        "{{1}}{{R}} in the Pips layout"
    );
    assert_eq!(row.free, [0; 6]);
    assert_eq!(
        row.held,
        [0, 0, 0, 1, 0, 0],
        "the restricted group is kept apart"
    );
}

#[test]
fn the_window_lookup_uses_the_designed_key() {
    let text = [
        line(12, 0, PURPOSE, 0, "-", "00/000000", "000000"),
        line(12, 0, PURPOSE, 1, "-", "00/000000", "000000"),
        line(13, 0, PURPOSE, 0, "-", "00/000000", "000000"),
    ]
    .concat();
    let script = PayScript::parse(&text).expect("parses");
    assert_eq!(script.len(), 3);
    assert!(matches!(script.find(3, 12, 0, PURPOSE, 0), Found::Row(0)));
    assert!(matches!(script.find(3, 12, 0, PURPOSE, 1), Found::Row(1)));
    assert!(matches!(script.find(3, 13, 0, PURPOSE, 0), Found::Row(2)));
    // A window the leader never paid is `no-script`; the same window under
    // another purpose is `script-mismatch`.
    assert!(matches!(script.find(3, 14, 0, PURPOSE, 0), Found::None));
    assert!(matches!(script.find(3, 12, 1, PURPOSE, 0), Found::None));
    assert!(matches!(
        script.find(3, 12, 0, PURPOSE ^ 1, 0),
        Found::Purpose(p) if p == PURPOSE
    ));
    // The announce finds its payment by the cast alone: the window's `k` is not
    // known before the payment.
    assert_eq!(
        script.by_purpose(3, 0, PURPOSE).map(|r| r.cost),
        Some([0; 8])
    );
}

#[test]
fn a_malformed_step_is_refused() {
    let bad = line(12, 0, PURPOSE, 0, "0114/01000", "00/000000", "000000");
    assert!(PayScript::parse(&bad).is_err());
    let bad = line(12, 0, PURPOSE, 0, "12345/010000", "00/000000", "000000");
    assert!(PayScript::parse(&bad).is_err());
    let bad = line(12, 0, PURPOSE, 0, "~burn:2", "00/000000", "000000");
    assert!(PayScript::parse(&bad).is_err());
}
