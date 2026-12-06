//! `gx-scenario::run::engine::program::face`: `keywords`, `colour`,
//! `protection` and `landwalk` on the def's layer-0 face, as the mutation
//! reads them (02 "Keyword bits"; CR 105.1, 202.2, 702.16a, 702.14a).

use super::super::mutant::Mutation;
use super::statics::STATIC_ROUTINES;
use crate::dsl::FaceWords;
use gx_prog::spell::Pips;
use gx_view::ce::part::{Face, Filter, Op, Part, Static, layer};
use gx_view::chars::ch_flag;

/// Writes the face's keywords, colours, protection and landwalk.
pub(super) fn build(face: &mut Face, w: &FaceWords, cost: &Pips, mutation: Mutation) {
    face.keywords = w.keywords & !mutation.dropped_keywords();
    // Colours come from coloured mana symbols in the cost (CR 202.2) OR any
    // colour indicator (`colour` word, CR 204.2); devoid overrides to colourless
    // (CR 702.114a, 604.3). Under `IndicatorIgnored`, only the indicator is
    // dropped so overlapping mana-cost colours stay intact (CR 204.2, 202.2e).
    let cost_colours = cost
        .iter()
        .take(5)
        .enumerate()
        .filter(|(_, p)| **p > 0)
        .fold(0u8, |m, (i, _)| m | (1 << i));
    let indicator = if mutation == Mutation::IndicatorIgnored {
        0
    } else {
        w.colours
    };
    face.colours = if face.keywords & gx_view::chars::kw::DEVOID != 0 {
        0
    } else {
        indicator | cost_colours
    };
    face.protection = if mutation == Mutation::ProtectionEverythingIgnored {
        w.protection & !gx_view::chars::PROTECTION_EVERYTHING
    } else {
        w.protection
    };
    face.landwalk = if mutation == Mutation::LandwalkIgnored {
        0
    } else {
        w.landwalk
    };
    face.trample_over_planeswalkers = w.trample_over_planeswalkers;
    face.toxic = w.toxic;
    if mutation == Mutation::NoProtection {
        face.protection = 0;
        face.keywords &= !gx_view::chars::kw::PROTECTION;
    }
}

/// Under `LandwalkAlways`, a landwalker gets a `CANT_BE_BLOCKED` rule static
/// on itself so it can't be blocked even when the defending player controls
/// no matching land (CR 702.14c).
pub(super) fn landwalk_always(
    w: &FaceWords,
    row: usize,
    k: usize,
    mutation: Mutation,
) -> Result<Option<(Static, Part)>, String> {
    if mutation != Mutation::LandwalkAlways || w.landwalk == 0 {
        return Ok(None);
    }
    let routine = u16::try_from(row * 8 + k)
        .ok()
        .filter(|_| k < 8)
        .and_then(|r| STATIC_ROUTINES.checked_add(r))
        .ok_or_else(|| format!("at most 8 static abilities, not {}", k + 1))?;
    Ok(Some((
        Static {
            routine,
            parts: 1,
            ..Static::default()
        },
        Part {
            ext: 0,
            layer: layer::RULES,
            op: Op::Rule,
            arg: u64::from(ch_flag::CANT_BE_BLOCKED >> ch_flag::RULE_SHIFT),
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        },
    )))
}
