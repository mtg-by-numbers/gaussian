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
    /// A token that entered from the stack takes the card's front face
    /// instead of the face its spell was showing, so the copy of a
    /// double-faced permanent spell is no longer double-faced (CR 707.10g).
    SpellCopyFrontFace,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::CopyKeepsSpellStatus, &["608.3f", "707.10f"]),
    (M::SpellCopyFrontFace, &["707.10g"]),
];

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
        match self {
            M::CopyKeepsSpellStatus => copy_keeps_spell_status(g, b),
            M::SpellCopyFrontFace => spell_copy_front_face(g, b),
            _ => {}
        }
        Ok(())
    }
}

/// The `CopyKeepsSpellStatus` fixture (CR 608.3f): a copied spell that entered
/// the battlefield keeps its copy status and is no token.
fn copy_keeps_spell_status<G: Layout>(g: &mut Game<G>, b: &Before) {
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
}

/// The `SpellCopyFrontFace` fixture (CR 707.10g): a token that entered the
/// battlefield from the stack showing a back face is put onto the card's
/// front face, as if the copy never had the other face.
fn spell_copy_front_face<G: Layout>(g: &mut Game<G>, b: &Before) {
    let n = g.n();
    let (stack, bf) = (zone::stack(n), zone::battlefield(n));
    let front: Vec<usize> = {
        let r = g.g.regions();
        b.slots
            .iter()
            .zip(r.slots.iter())
            .enumerate()
            .filter(|(_, (was, is))| {
                was.zone == stack
                    && is.zone == bf
                    && is.status & status::TOKEN != 0
                    && is.face != 0
            })
            .map(|(i, _)| i)
            .collect()
    };
    for si in front {
        g.write_slot(si, |s| {
            let patch = gx_view::ce::part::copy_val::patch(s.base);
            s.face = 0;
            s.base = gx_view::ce::part::copy_val::pack(s.card, 0, patch);
        });
    }
}
