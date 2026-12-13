//! `gx-front::lower::dedup`: ability pushing and redundant-keyword
//! deduplication (CR 702.9b, 702.21a, 113.2c).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, ability, anyof, mech, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::keyword::Keyword;

/// Whether a second equal instance of keyword `k` is redundant and dropped
/// (CR 702.9b and the like). Not for ward, flanking or exalted, whose every
/// instance triggers (CR 702.21a, 702.25b, 702.83b, 113.2c), nor toxic, whose
/// instances add up (CR 702.164b).
pub(crate) fn keyword_redundant(k: &Keyword) -> bool {
    !matches!(
        k,
        Keyword::Ward(_)
            | Keyword::WardLife(_)
            | Keyword::Toxic(_)
            | Keyword::Exalted
            | Keyword::Flanking
            | Keyword::Annihilator(_)
    )
}

/// The abilities one printed ability `a` lowers to when it is one of the
/// families that split it, `None` otherwise: a replacement on several events
/// (CR 614.1, 614.6), several statics under one condition (CR 611.3a), a
/// counter band (CR 722.2), a partner ability at deck construction
/// (CR 702.124a).
fn split(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    super::replace::abilities(a)
        .or_else(|| super::statics::conditional_list(a))
        .or_else(|| super::stages::abilities(a))
        .or_else(|| super::cmdr::deck_rule(a).map(|r| r.map(|ab| vec![ab])))
}

/// Lowers one printed ability `a` and appends it to `card.abilities`,
/// rejecting spell abilities on permanents, duplicate spell abilities, and
/// dropping redundant equal keyword instances.
pub(crate) fn push_ability(card: &mut Card, one_shot: bool, a: &Value) -> Result<(), Refusal> {
    // A Saga's chapters, one triggered ability each (CR 715.2).
    if let Some(r) = super::saga::push(card, one_shot, a) {
        return r;
    }
    // A family that splits one printed ability into several (CR 603.2).
    if let Some(abs) = super::gift::abilities(a, one_shot) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    if let Some(abs) = super::kicker_branch::abilities(a, one_shot, &card.abilities) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    // Bushido: two triggers of one printed ability (CR 702.45a).
    if let Some(abs) = mech::kw3::bushido::abilities(a) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    // Cascade given to the spells a player casts: one cast trigger for each
    // instance (CR 702.85a, 702.85c).
    if let Some(abs) = mech::kw3::cascade_given::abilities(a) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    // Graft: entry counters and an enters trigger (CR 702.58a).
    if let Some(abs) = mech::kw3::graft::abilities(a) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    // Evoke: an alternative cost and an enters trigger (CR 702.74a).
    if let Some(abs) = mech::kw2::evoke::abilities(a) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    // Dash and blitz: an alternative cost and its rider (CR 702.109a, 702.152a).
    if let Some(abs) = mech::kw2::dash::abilities(a) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    // Buyback: an optional additional cost and its rider (CR 702.27a).
    if let Some(abs) = mech::kw2::buyback::abilities(a) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    // Squad: an optional repeatable cost and an enters trigger that makes
    // token copies (CR 702.157a).
    if let Some(abs) = mech::kw2::squad::abilities(a) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    // Offspring: an optional cost and an enters trigger that makes a 1/1 token
    // copy (CR 702.175a).
    if let Some(abs) = mech::kw2::offspring::abilities(a) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    // Modular: entry counters and a dies trigger (CR 702.43a).
    if let Some(abs) = mech::kw3::kw4::modular::abilities(a) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    if let Some(abs) = anyof::abilities(a) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    if let Some(abs) = split(a) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    let ab = mech::ability(a).unwrap_or_else(|| ability::ability(a))?;
    match &ab {
        Ability::Spell(_) if !one_shot => return Err(shape("spell ability on a permanent")),
        Ability::Spell(_)
            if card
                .abilities
                .iter()
                .any(|a| matches!(a, Ability::Spell(_))) =>
        {
            return Err(shape("two spell abilities"));
        }
        // CR 702.85c, 702.108b: each cascade or prowess instance triggers
        // separately.
        Ability::Triggered { .. }
            if (crate::toggle::on("cascade-instances-merged")
                || crate::toggle::on("prowess-instances-merged"))
                && card.abilities.contains(&ab) =>
        {
            return Ok(());
        }
        Ability::Keyword(k) if keyword_redundant(k) && card.abilities.contains(&ab) => {
            return Ok(());
        }
        _ => {}
    }
    card.abilities.push(ab);
    Ok(())
}
