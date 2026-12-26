//! Wrong-compile branches for keyword lowerings
//! (`gx_front::toggle`, test-only): Afterlife (CR 702.135a), Soulshift
//! (CR 702.46a), Living weapon (CR 702.92a), Prowess (CR 702.108a)
//! and Reinforce (CR 702.77a); in [`echo`] the echo lowering (CR 702.30a),
//! in [`evoke`] the evoke lowering (CR 702.74a), in [`dash`] the dash,
//! blitz and warp lowerings (CR 702.109a, 702.152a, 702.185a), in [`buyback`]
//! the buyback lowering (CR 702.27a), in [`spectacle`] the spectacle lowering
//! (CR 702.137a), in [`freerunning`] the freerunning lowering (CR 702.173a),
//! and in [`squad`] (through [`kickcopy`]) the squad lowering (CR 702.157a).

use super::{Refusal, args, kind, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::keyword::Keyword;
use gx_ir::tokens::CreateTokens;

pub mod buyback;
pub mod dash;
pub(super) mod echo;
pub mod evoke;
pub mod freerunning;
pub mod impending;
pub mod kickcopy;
pub mod offspring;
pub mod spectacle;
pub mod splice;
pub mod squad;
pub mod surge;
pub mod undaunted;

/// The abilities of an Afterlife Spirit token: flying (CR 702.135a); the
/// wrong compile makes the token without it.
pub(super) fn afterlife_token_abilities() -> Vec<Ability> {
    if toggle::on("afterlife-token-no-flying") {
        return Vec::new();
    }
    vec![Ability::Keyword(Keyword::Flying)]
}

/// The mana value bound of a Soulshift N return (CR 702.46a: N or less); the
/// wrong compile reads one over.
pub(super) fn soulshift_bound(n: i32) -> i32 {
    if toggle::on("soulshift-bound-one-over") {
        return n + 1;
    }
    n
}

/// Where a Soulshift return puts the card (CR 702.46a: to its owner's hand);
/// the wrong compile (`cr_702_real_a`) exiles it.
pub(super) fn soulshift_to() -> gx_ir::effect::Destination {
    if toggle::on("soulshift-to-exile") {
        return gx_ir::effect::Destination::Exile;
    }
    gx_ir::effect::Destination::Hand
}

/// The Living weapon effect (CR 702.92a): create the Germ, "then attach this
/// Equipment to it"; the wrong compile only creates it.
pub(super) fn living_weapon_effect(tokens: CreateTokens) -> Effect {
    if toggle::on("living-weapon-attach-dropped") {
        return Effect::CreateTokens(Box::new(tokens));
    }
    Effect::CreateTokenAndAttach(Box::new(tokens))
}

/// The spells a prowess trigger hears: noncreature spells (CR 702.108a); the
/// wrong compile hears every spell.
pub(super) fn prowess_spells() -> gx_ir::filter::Filter {
    use gx_ir::filter::{CardType, Filter};
    if toggle::on("prowess-hears-creature-spells") {
        return Filter::Any;
    }
    Filter::Not(Box::new(Filter::Type(CardType::Creature)))
}

/// The +1/+1 counters a reinforce N ability puts (CR 702.77a: N); the wrong
/// compile puts one more.
pub(super) fn reinforce_count(n: i32) -> i32 {
    if toggle::on("reinforce-one-extra-counter") {
        return n + 1;
    }
    n
}

/// The `Toxic` arm of [`super::mechanic`] (CR 702.164a): printed `toxic N`
/// with a constant `1 <= N <= 255`.
pub(super) fn toxic(x: &Value, refused: &dyn Fn() -> Refusal) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("filter")) {
        return Err(refused());
    }
    let n = x
        .get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| u8::try_from(v).ok())
        .filter(|&v| v >= 1)
        .ok_or_else(refused)?;
    Ok(Ability::Keyword(Keyword::Toxic(n)))
}

/// The constant amount of a soulshift N (CR 702.46a): zero or more.
pub(super) fn soulshift_amount(x: &Value) -> Option<i32> {
    x.get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| i32::try_from(v).ok())
        .filter(|&v| v >= 0)
}

/// CR 702.52a: `Dredge N` with a constant N from 1 to 255 (the compile keeps N
/// in one byte); any other amount refuses `engine:dredge amount`.
pub(super) fn dredge(x: &Value) -> Result<Ability, Refusal> {
    let n = x
        .get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| u8::try_from(v).ok())
        .filter(|&v| v >= 1)
        .ok_or_else(|| Refusal::from("engine:dredge amount"))?;
    Ok(Ability::Keyword(Keyword::Dredge(n)))
}

/// The `Annihilator` arm of [`super::mechanic`] (CR 702.86a): printed or
/// granted `annihilator N` with a constant `1 <= N <= 127`.
pub(super) fn annihilator(x: &Value, refused: &dyn Fn() -> Refusal) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("filter")) {
        return Err(refused());
    }
    let n = x
        .get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| u8::try_from(v).ok())
        .filter(|&v| (1..=127).contains(&v))
        .ok_or_else(refused)?;
    Ok(Ability::Keyword(Keyword::Annihilator(n)))
}
