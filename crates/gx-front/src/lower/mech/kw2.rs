//! Wrong-compile branches for the dies and enters keyword lowerings
//! (`gx_front::toggle`, test-only): Afterlife (CR 702.135a), Soulshift
//! (CR 702.46a) and Living weapon (CR 702.92a).

use crate::toggle;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::keyword::Keyword;
use gx_ir::tokens::CreateTokens;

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

/// The Living weapon effect (CR 702.92a): create the Germ, "then attach this
/// Equipment to it"; the wrong compile only creates it.
pub(super) fn living_weapon_effect(tokens: CreateTokens) -> Effect {
    if toggle::on("living-weapon-attach-dropped") {
        return Effect::CreateTokens(Box::new(tokens));
    }
    Effect::CreateTokenAndAttach(Box::new(tokens))
}
