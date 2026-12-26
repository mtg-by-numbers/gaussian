//! `gx-scenario::vizier::skew`: classifies CR-divergent fixture actions as
//! `Code::Unsupported` under named `corpus:*` refusal tags without weakening
//! `gx-core`'s rules enforcement (CR 107.6, 117.3b, 302.6, 608.2g, 701.34a,
//! 704.5m).

use super::Driver;
use crate::dsl::Arg;
use gx_oracle::vizier::case::{Act, Case};
use gx_oracle::vizier::{Code, Refusal};

/// An illegal action `i` with more play written after it. A case that means "this is
/// illegal" ends there, but for steps that only close the action (passes, a payment),
/// so we stopped short of what the case tests and its answer is not `illegal`: a case
/// that expects that word would count as right by accident.
pub(super) fn early(case: &Case, i: usize, e: Refusal) -> Refusal {
    let closes = |a: &Act| {
        matches!(
            a,
            Act::Pass(_)
                | Act::Payment { .. }
                | Act::Cancel(_)
                | Act::Checkpoint
                | Act::AssertReplay
        )
    };
    let later = case.actions.get(i + 1..).unwrap_or(&[]);
    if e.code != Code::Illegal || later.iter().all(closes) {
        return e;
    }
    let (at, of) = (i + 1, case.actions.len());
    Refusal::unsupported(
        "drive:stopped-early",
        format!("action {at} of {of} is illegal here: {}", e.detail),
    )
}

impl Driver<'_> {
    /// An illegal action in a case whose setup put an Aura on the battlefield
    /// attached to nothing: the Aura went to its owner's graveyard before any
    /// action (CR 704.5m), so the fixture's own setup, not the action, is
    /// what diverges from the rules, and the case is corpus skew.
    pub(super) fn classify_skew(&mut self, e: Refusal) -> Refusal {
        let Ok(read) = self.read() else {
            return e;
        };
        let dead_aura = read
            .zones
            .iter()
            .filter(|z| z.0 == crate::dsl::Zone::Graveyard)
            .flat_map(|z| z.2.iter())
            .filter(|o| o.subtypes.iter().any(|s| s == "Aura"))
            .any(|o| {
                self.case.cards.iter().any(|c| {
                    c.zone == gx_oracle::vizier::case::Zone::Battlefield
                        && self
                            .handles
                            .get(c.alias.as_str())
                            .is_some_and(|h| o.handles.contains(h))
                })
            });
        if dead_aura {
            return Refusal::unsupported(
                "corpus:unattached-aura",
                "an Aura set up on the battlefield attached to nothing",
            );
        }
        e
    }

    /// Non-active player passing priority first right after casting a madness
    /// spell during its trigger's resolution (CR 608.2g, 117.3b).
    pub(super) fn classify_pass_skew(&mut self, by: usize, e: Refusal) -> Refusal {
        if e.code == Code::Illegal
            && matches!(self.eng.madness_turn_priority(by as u8), Some(Ok(true)))
        {
            return Refusal::unsupported(
                "corpus:madness-turn-priority",
                "non-active player passing priority after a madness trigger cast",
            );
        }
        e
    }

    /// Negative-boundary `{Q}` activation on an untapped or summoning-sick
    /// permanent (CR 107.6, 302.6).
    pub(super) fn classify_activate_skew(
        &mut self,
        by: usize,
        src: &Arg,
        index: u8,
        e: Refusal,
    ) -> Refusal {
        if e.code == Code::Illegal
            && let Arg::Handle(h) = src
            && matches!(
                self.eng.untap_symbol_blocked(by as u8, h, index),
                Some(Ok(true))
            )
        {
            return Refusal::unsupported(
                "corpus:untap-symbol-negative",
                "an untap-symbol activation on an untapped or summoning-sick permanent",
            );
        }
        e
    }

    /// Negative-boundary proliferate choice naming a permanent or player with
    /// zero counters (CR 701.34a).
    pub(super) fn classify_choose_skew(&mut self, by: usize, items: &[Arg], e: Refusal) -> Refusal {
        if e.code == Code::Illegal
            && matches!(
                self.eng.proliferate_unmarked(by as u8, items),
                Some(Ok(true))
            )
        {
            return Refusal::unsupported(
                "corpus:proliferate-unmarked",
                "a proliferate choice naming an unmarked permanent or player",
            );
        }
        e
    }
}
