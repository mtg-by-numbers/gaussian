//! `gx-scenario::run::engine::mutant::cr_608_copy_token`: deliberately wrong
//! engines for CR 608.3f, 608.2g and 707.10f (a resolving copy of a permanent
//! spell becomes a token; a resolution cast during resolution takes one card).
//! Only this group's hooks run while one of its mutations is active.

use super::{Before, hooks::Hooks};
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::zone::{self, status};
use std::any::Any;

group! {
    Cr608CopyToken;
    /// A copy of a permanent spell that resolves keeps its copy status and is no token, CR 608.3f.
    CopyKeepsSpellStatus,
    /// A resolution cast takes every candidate of its set instead of asking
    /// its controller which one (CR 608.2g): the `ONE` flag is dropped.
    SetTakesAll,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[(M::CopyKeepsSpellStatus, &["608.3f", "707.10f"])];

/// Claim-scoped wrong engines of this group, each with its CR ids and the
/// scenario stems it must kill on an `[expect]` fact: `SetTakesAll` breaks
/// only a resolution cast that has two or more candidates to choose from
/// (CR 608.2g), so the other 608.2g scenarios are not its to kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::SetTakesAll,
    &["608.2g"],
    &["a-resolution-casts-a-card-without-paying"],
)];

/// Clears the `ONE` bit (64) of every `CAST` op's flags operand in routine
/// assembly text `t`, so a set of two or more castable cards is cast whole
/// (CR 608.2g: one spell, chosen by its caster).
fn clear_cast_one(t: &str) -> Option<String> {
    let ops: Vec<&str> = t
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let mut out = Vec::with_capacity(ops.len());
    let mut changed = false;
    for op in ops {
        if let Some(rest) = op.strip_prefix("CAST ") {
            let mut parts = rest.split(',').map(str::trim);
            if let (Some(set), Some(flags_s), Some(cap), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
                && let Some(raw) = flags_s.strip_prefix('#')
                && let Ok(flags) = raw.parse::<u16>()
                && flags & 64 != 0
            {
                out.push(format!("CAST {set}, #{}, {cap}", flags & !64));
                changed = true;
                continue;
            }
        }
        out.push(op.to_string());
    }
    changed.then(|| out.join("; "))
}

impl Hooks for M {
    /// [`M::SetTakesAll`]: every `CAST` op loses its `ONE` flag, so a
    /// resolution cast takes the whole set (CR 608.2g).
    fn text(self, t: &str) -> Option<String> {
        if self == M::SetTakesAll {
            return clear_cast_one(t);
        }
        None
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if self != M::CopyKeepsSpellStatus {
            return Ok(());
        }
        let n = g.n();
        let stack = zone::stack(n);
        let bf = zone::battlefield(n);
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = g.g.regions().slots.get(i).copied() else {
                continue;
            };
            if old.zone == stack && old.status & status::COPY != 0 && now.zone == bf {
                g.write_slot(i, |s| s.status &= !status::TOKEN);
            }
        }
        Ok(())
    }
}
