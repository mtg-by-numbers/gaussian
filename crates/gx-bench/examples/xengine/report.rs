//! The run totals and the one-line JSON summary `xengine` prints after a run
//! (`xengine.rs` `run`). Split out so the driver file stays inside its line
//! budget.

use crate::{Args, Kinds, format_report_view};

#[derive(Default)]
pub(crate) struct RunTotals {
    pub(crate) turns: u64,
    pub(crate) decisions: u64,
    pub(crate) canon: u64,
    pub(crate) native: u64,
    pub(crate) elided: u64,
    pub(crate) stalls: u64,
    pub(crate) lands: u64,
    pub(crate) casts: u64,
    pub(crate) attackers: u64,
    /// `M` records written, and those with an unnamed part (`--pay-trace`).
    pub(crate) pay: u64,
    pub(crate) pay_unknown: u64,
    /// `--pay-follow`: windows whose leader set differs from gaussian's own
    /// canonical set (a policy count, never an `X`; design §4.3 step 5).
    pub(crate) pay_policy_diff: u64,
    /// XPAY5: windows whose leader *offered* a different source set than this
    /// window does (report-only; design §2 option (c)).
    pub(crate) pay_offer_diff: u64,
}

pub(crate) fn print_report(
    a: &Args,
    games: u64,
    tot: &RunTotals,
    cpu: &str,
    fold: u64,
    kinds: Option<&Kinds>,
) {
    let view_json = format_report_view(a.view);
    let canon_json = if a.policy.is_canon() {
        let nk = kinds.map_or_else(String::new, Kinds::totals_json_field);
        format!(
            ",\"canonical_decisions\":{},\"native_decisions\":{},\"elided\":{},\"trace_hash\":\"{fold:016x}\"{nk}",
            tot.canon, tot.native, tot.elided
        )
    } else {
        String::new()
    };
    let kinds_json = if a.kinds {
        kinds.map_or_else(String::new, Kinds::json_field)
    } else {
        String::new()
    };
    // XPAY2a: `M` records written, and those with a part the record could not
    // name (`~unknown`).
    let pay_json = if a.pay_trace {
        format!(
            ",\"pay_records\":{},\"pay_unknown\":{}",
            tot.pay, tot.pay_unknown
        )
    } else {
        String::new()
    };
    // XPAY2b: how often gaussian's own canonical payment set was not the
    // leader's. A statistic of the run, never a difference.
    let diff_json = if a.pay_follow.is_some() {
        format!(
            ",\"pay_policy_diff\":{},\"pay_offer_diff\":{}",
            tot.pay_policy_diff, tot.pay_offer_diff
        )
    } else {
        String::new()
    };
    // `--ops`: the copy, fork and undo totals (`xe_ops.rs`); empty without it.
    let ops = crate::xe_ops::json();
    println!(
        "{{\"engine\":\"gaussian\",\"policy\":\"{}\"{view_json},\"games\":{games},\"turns\":{},\"decisions\":{}{cpu}{ops},\"stalls\":{},\"lands\":{},\"casts\":{},\"attackers\":{}{canon_json}{kinds_json}{pay_json}{diff_json}}}",
        a.policy.name(),
        tot.turns,
        tot.decisions,
        tot.stalls,
        tot.lands,
        tot.casts,
        tot.attackers
    );
}
