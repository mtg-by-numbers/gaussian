//! The driver's output files: the per-game digest, `--start-out`,
//! `--facts-out`, the trace with its header (and the `--pay-follow` offer side
//! file beside it), and the `--lslog` answer log with its footer (D13).
//!
//! Split out of `xengine.rs`, which carries the flags and the game loop.

use std::path::Path;

use gx_oracle::trace::{Header, PayRole as TracePayRole, ViewMode as TraceViewMode};
use gx_policy::ViewMode;

use crate::Args;
use crate::canon_adapter::{FOOTER, LEADER_EXTRA, STATUS_NAMES, STATUSES, Script};
use crate::canon_view::FactsTable;
use crate::self_check::sha256_hex;

pub(crate) fn write_outputs(
    a: &Args,
    digest: &str,
    start_buf: &str,
    facts: Option<&FactsTable>,
    trace_body: &str,
    offer_body: &str,
) -> Result<(), String> {
    let commit = std::env::var("XENGINE_ENGINE_COMMIT").unwrap_or_else(|_| "unknown".into());
    if let Some(p) = &a.digest {
        std::fs::write(p, digest).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    if let Some(p) = &a.start_out {
        std::fs::write(p, start_buf).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    if let Some(p) = &a.facts_out
        && let Some(f) = facts
    {
        std::fs::write(p, f.format(&commit)).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    if let Some(p) = &a.trace {
        let start_sha = sha256_hex(start_buf.as_bytes());
        let mut out = String::with_capacity(trace_body.len() + 160);
        let hdr = Header {
            engine: "gaussian",
            commit: &commit,
            policy: a.policy.name(),
            view: match a.view {
                ViewMode::Masked => TraceViewMode::Masked,
                ViewMode::Clairvoyant => TraceViewMode::Clairvoyant,
            },
            start: &start_sha,
            seats: a.seats as u8,
            // XPAY2a: `--pay-trace` names gaussian the leader of each payment
            // window; `--pay-follow` names it the follower of a leader's `M`
            // records, so the header says which role wrote this trace.
            pay: if a.pay_trace {
                Some(TracePayRole::Lead)
            } else {
                a.pay_follow.as_ref().map(|_| TracePayRole::Follow)
            },
            ..Header::default()
        };
        let _ = hdr.write(&mut out);
        out.push('\n');
        out.push_str(trace_body);
        std::fs::write(p, out).map_err(|e| format!("{}: {e}", p.display()))?;
        // XPAY5: the offered-set differences go beside the trace, never into
        // it: they are report data, not a parity record. The header makes the
        // file self-describing even when the two sides agreed everywhere.
        if a.pay_follow.is_some() {
            let side = format!("{}.offer.tsv", p.display());
            let body = format!("#\tg\tk\tseat\tref-only-leader\tref-only-follower\n{offer_body}");
            std::fs::write(&side, body).map_err(|e| format!("{side}: {e}"))?;
        }
    }
    Ok(())
}

/// The run's answer log (`--lslog`): every game's `L` rows, what each status
/// counted, and each game's posed decision count (the script rows past them
/// are `leader-extra`, the decisions no follower reached).
#[derive(Default)]
pub(crate) struct RunLog {
    body: String,
    counts: [u32; STATUSES],
    posed: Vec<u32>,
}

impl RunLog {
    pub(crate) fn new(games: u64) -> Self {
        Self {
            body: String::new(),
            counts: [0; STATUSES],
            posed: Vec::with_capacity(games as usize),
        }
    }

    /// Adds one finished game's rows and counts.
    pub(crate) fn add(&mut self, lines: &str, counts: [u32; STATUSES], posed: u32) {
        self.body.push_str(lines);
        self.posed.push(posed);
        for (dst, src) in self.counts.iter_mut().zip(counts) {
            *dst = dst.saturating_add(src);
        }
    }

    /// Writes the log: the rows, then one `C` footer per status in the gorge
    /// driver's order, so one reader takes both directions.
    pub(crate) fn write(&mut self, path: &Path, script: Option<&Script>) -> Result<(), String> {
        let extra = script.map_or(0, |s| s.unreached(&self.posed));
        let mut body = std::mem::take(&mut self.body);
        for &status in &FOOTER {
            let mut n = self.counts[usize::from(status)];
            if status == LEADER_EXTRA {
                n = n.saturating_add(extra);
            }
            body += &format!("C\t{}\t{n}\n", STATUS_NAMES[usize::from(status)]);
        }
        std::fs::write(path, body).map_err(|e| format!("{}: {e}", path.display()))
    }
}
