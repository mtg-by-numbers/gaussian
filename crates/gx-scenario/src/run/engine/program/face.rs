//! `gx-scenario::run::engine::program::face`: `keywords`, `colour`,
//! `protection` and `landwalk` on the def's layer-0 face, as the mutation
//! reads them (02 "Keyword bits"; CR 105.1, 202.2, 702.16a, 702.14a).

use super::super::mutant::{self, FaceCtx, Mutation};
use super::statics::STATIC_ROUTINES;
use crate::dsl::FaceWords;
use gx_prog::spell::{Pips, Timing};
use gx_view::ce::part::{Face, Filter, Op, Part, Static, attach, layer};
use gx_view::chars::ch_flag;

const CREATURE: u16 = gx_compile::layout::types::CREATURE;
const PLANESWALKER: u16 = gx_compile::layout::types::PLANESWALKER;
const LEGENDARY: u8 = 1 << 1;

/// Colour mask from coloured mana symbols in `cost` (CR 202.2).
pub(in crate::run::engine) fn pips_colours(cost: &Pips) -> u8 {
    cost.iter()
        .take(5)
        .enumerate()
        .filter(|(_, p)| **p > 0)
        .fold(0u8, |m, (i, _)| m | (1 << i))
}

/// Writes the unmutated layer-0 face's keywords, colours, protection and
/// landwalk from DSL words (`mutate` applies all face mutations afterwards).
pub(super) fn build(face: &mut Face, w: &FaceWords, cost: &Pips) {
    face.keywords = w.keywords;
    // Colours come from coloured mana symbols in the cost (CR 202.2) OR any
    // colour indicator (`colour` word, CR 204.2); devoid overrides to colourless
    // (CR 702.114a, 604.3).
    let cost_colours = pips_colours(cost);
    face.colours = if face.keywords & gx_view::chars::kw::DEVOID != 0 {
        0
    } else {
        w.colours | cost_colours
    };
    face.protection = w.protection;
    face.landwalk = w.landwalk;
    face.trample_over_planeswalkers = w.trample_over_planeswalkers;
    face.toxic = w.toxic;
}

/// Applies every face-and-timing mutation that acts on a compiled [`Face`] and
/// [`Timing`], shared by both DSL defs (`ScenarioProgram`) and real cards
/// (`OracleBook`).
pub(in crate::run::engine) fn mutate(
    mutation: Mutation,
    ctx: &FaceCtx<'_>,
    face: &mut Face,
    timing: &mut Timing,
) {
    if mutation == Mutation::None {
        return;
    }
    let orig_types = face.types;
    face.keywords &= !mutation.dropped_keywords();
    match mutation {
        Mutation::DevoidIgnored if face.colours == 0 => {
            face.colours = ctx.unmasked_colours;
        }
        // Under `IndicatorIgnored`, only the indicator is dropped so
        // overlapping mana-cost colours stay intact, and devoid stays
        // colourless (CR 204.2, 202.2e, 702.114a).
        Mutation::IndicatorIgnored if face.keywords & gx_view::chars::kw::DEVOID == 0 => {
            face.colours = ctx.cost_colours;
        }
        Mutation::ProtectionEverythingIgnored => {
            face.protection &= !gx_view::chars::PROTECTION_EVERYTHING;
        }
        Mutation::LandwalkIgnored => {
            face.landwalk = 0;
        }
        Mutation::NoProtection => {
            face.protection = 0;
            face.keywords &= !gx_view::chars::kw::PROTECTION;
        }
        Mutation::NoLegendRule => face.supertypes &= !LEGENDARY,
        Mutation::NoLoyaltyCheck => face.types &= !PLANESWALKER,
        Mutation::ToughnessFloor => face.toughness = face.toughness.max(1),
        Mutation::NoncreaturesAttack => face.types |= CREATURE,
        Mutation::ManaCostFree | Mutation::SpellCostDropped => face.mana_value = 0,
        Mutation::AuraNotAura if face.attach == attach::AURA => face.attach = attach::NONE,
        Mutation::EquipmentAsAura if face.attach == attach::EQUIPMENT => {
            face.attach = attach::AURA;
        }
        Mutation::SorceryAnyTime
        | Mutation::NonInstantAnyTime
        | Mutation::CastRestrictionDropped => *timing = Timing::Instant,
        _ => {}
    }
    mutant::cr_702b::face(face, mutation);
    mutant::cr_1xx_a::face(face, mutation);
    mutant::cr_2_3::face(face, mutation);
    mutant::cr_2xx_3xx_a::face(ctx, face, mutation);
    *timing = mutant::cr_2_3::timing(*timing, orig_types, mutation);
    mutation.ext_row(ctx, face, timing);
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
