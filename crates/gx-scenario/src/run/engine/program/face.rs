//! `gx-scenario::run::engine::program::face`: `keywords`, `colour`,
//! `protection` and `landwalk` on the def's layer-0 face, as the mutation
//! reads them (02 "Keyword bits"; CR 105.1, 202.2, 702.16a, 702.14a).

use super::super::mutant::{self, FaceCtx, Mutation};
use crate::dsl::FaceWords;
use gx_prog::spell::{Pips, Timing};
use gx_view::ce::part::{Face, attach};

const CREATURE: u16 = gx_compile::layout::types::CREATURE;
const PLANESWALKER: u16 = gx_compile::layout::types::PLANESWALKER;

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
        Mutation::NoLoyaltyCheck => face.types &= !PLANESWALKER,
        Mutation::ToughnessFloor => face.toughness = face.toughness.max(1),
        Mutation::NoncreaturesAttack => face.types |= CREATURE,
        Mutation::SpellCostDropped => face.mana_value = 0,
        Mutation::AuraNotAura if face.attach == attach::AURA => face.attach = attach::NONE,
        Mutation::EquipmentAsAura if face.attach == attach::EQUIPMENT => {
            face.attach = attach::AURA;
        }
        Mutation::SorceryAnyTime | Mutation::CastRestrictionDropped => {
            *timing = Timing::Instant;
        }
        _ => {}
    }
    mutant::cr_1xx_a::face(face, mutation);
    mutant::cr_2_3::face(face, mutation);
    mutant::cr_2xx_3xx_a::face(ctx, face, mutation);
    *timing = mutant::cr_2_3::timing(*timing, orig_types, mutation);
    mutation.ext_row(ctx, face, timing);
}
