//! `gx-front::lower::lanes::m1_t10`: the M1T-10 lane's lowering (CR 702.75a,
//! 607.2a, 305.3, 118.9). `Hideaway N` itself is the keyword's arm in
//! `lower::mech`; this lane lowers the one `PlayCards` shape that plays the
//! card hidden with it.
//!
//! `Operation::PlayCards` with `action: Either` over exactly the card exiled
//! with the source (`cards: One(Query{index: 0, objects: Zone{Card,
//! Exile, filter: ExiledWith(Source)}})`) lowers to
//! `Effect::PlayHidden { link: 0 }`: the face's first link id. Any other
//! `Either`, and every other action, keeps the shared refusal
//! `shape:play cards action` (CR 118.9, 305.2).
//!
//! The `ObjectFilter::ExiledWith` kind is exempted inside the one ability
//! that carries this play ([`exempt`]) because the census walks the
//! `PlayCards` operands before this lowering absorbs them: the query is not
//! a filter the engine runs, so no `Filter::ExiledWith` exists. A card with
//! that filter anywhere else is still refused.

use super::super::{args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::effect::Effect;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["CardPlayAction::Either"];

/// This lane's hooks: `PlayCards` with the hidden card's query.
pub const HOOKS: Hooks = Hooks {
    effect: Some(play_hidden),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// Whether `v` holds this lane's hidden-card `PlayCards`.
fn holds_hidden(v: &Value) -> bool {
    if kind(v) == Some("PlayCards") {
        let a = args(v);
        return a.get("action").and_then(Value::str) == Some("Either") && hidden_card(a);
    }
    match v {
        Value::Arr(xs) => xs.iter().any(holds_hidden),
        Value::Obj(m) => m.iter().any(|(_, x)| holds_hidden(x)),
        _ => false,
    }
}

/// Exempt the `ExiledWith` query kind inside the one ability this lane
/// absorbs it from (CR 607.2a); any other ability keeps today's refusal.
fn exempt(a: &Value, k: &str) -> bool {
    k == "ObjectFilter::ExiledWith" && holds_hidden(a)
}

/// The one `PlayCards` argument object this lane lowers: an `Either` over
/// the card exiled with the source, cast free, exactly one, not into exile.
pub(super) fn hidden_card(a: &Value) -> bool {
    if !crate::lower::play::plain_terms(a)
        .is_some_and(|(cost, exile)| cost.str() == Some("Free") && exile == &Value::Bool(false))
    {
        return false;
    }
    let actor = a.get("actor").unwrap_or(&Value::Null);
    if kind(actor) != Some("One") || kind(args(actor)) != Some("AbilityController") {
        return false;
    }
    let count = a.get("count").unwrap_or(&Value::Null);
    let one = count
        .get("Exactly")
        .is_some_and(|c| kind(c) == Some("Constant") && args(c).int() == Some(1));
    if !one {
        return false;
    }
    let cards = a.get("cards").unwrap_or(&Value::Null);
    if kind(cards) != Some("One") || kind(args(cards)) != Some("Query") {
        return false;
    }
    let q = args(args(cards));
    if q.get("index").and_then(Value::int) != Some(0) {
        return false;
    }
    let set = q.get("objects").unwrap_or(&Value::Null);
    if kind(set) != Some("Zone") {
        return false;
    }
    let sa = args(set);
    if sa.get("kind").and_then(Value::str) != Some("Card")
        || sa
            .get("scope")
            .and_then(|s| s.get("Shared"))
            .and_then(Value::str)
            != Some("Exile")
    {
        return false;
    }
    let f = sa.get("filter").unwrap_or(&Value::Null);
    kind(f) == Some("ExiledWith") && kind(args(f)) == Some("Source")
}

/// One `Operation` by kind: `PlayCards` with `action: Either` is this
/// lane's hidden-card play, else today's lowering and refusal.
fn play_hidden(k: &str, a: &Value) -> Answer<Effect> {
    if k != "PlayCards" || a.get("action").and_then(Value::str) != Some("Either") {
        return None;
    }
    if hidden_card(a) {
        crate::lower::play::read_terms(a);
        Some(Ok(Effect::PlayHidden { link: 0 }))
    } else {
        Some(Err(shape("play cards action")))
    }
}
