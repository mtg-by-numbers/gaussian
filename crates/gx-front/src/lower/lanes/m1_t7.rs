//! `gx-front::lower::lanes::m1_t7`: the M1T-7 lane's lowering (CR 601.3,
//! 611.2a).
//!
//! A resolving ability that lets its controller cast one card from its
//! graveyard until end of turn (a tap ability to cast a target Zombie card
//! from it) is one `CreateContinuousEffect`
//! over the controller with one `PlayerRule::PlayPermission` of `CastSpell`
//! for exactly one target card (or the ability's own source card), `filter` `Any`, `origins` `["Graveyard"]`,
//! `duration` `EndOfTurn` and source the ability's itself. It lowers to
//! [`Effect::MayCastThisTurn`]: the permission names one designated object,
//! so both readings of the effect (live and snapshot) name the same card
//! (CR 611.2c) and both take it.
//!
//! A play permission over the cards in exile linked to the source
//! (`ExiledWith(Source)`, alone or with `OwnedBy(you)`, from exile) lowers to
//! [`Library::MayPlayLinked`] under link 0 (CR 607.2a, 305.1, 601.3): the
//! cards linked as it resolves are marked. A card the source exiles later in
//! the same window is not (a live reading, CR 611.2a, would take it too).
//!
//! The shared lowering refuses this shape twice — a live effect on a player
//! set as `EffectEvaluation::LiveObjects`, and any player subject as
//! `EffectSubjects::Players` — so this lane answers before either. Every
//! other permission (another action, another set of cards, another origin
//! zone) refuses under this lane's one name, `shape:cast permission`; a
//! shape that is not a permission at all keeps today's lowering and
//! today's refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::super::{args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjRef, ObjSet};
use gx_ir::library::{Library, PlayUntil};
use gx_ir::rule::Rule;

/// The parser kinds this lane lowers (joined to `lower::lowered`). Every kind
/// it meets is already lowered by the shared families; this lane adds one
/// *shape* of `Operation`, not a new kind.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: `CreateContinuousEffect` over one cast permission.
pub const HOOKS: Hooks = Hooks {
    effect: Some(cast_permit),
    ..Hooks::NONE
};

/// The change's one `PlayPermission` argument, when `c` is a `PlayerRule`
/// whose body is exactly that permission.
fn permission(c: &Value) -> Option<&Value> {
    if kind(c) != Some("PlayerRule") {
        return None;
    }
    match args(c).obj()? {
        [(k, p)] if k == "PlayPermission" && crate::lower::play::bare(p) => Some(p),
        _ => None,
    }
}

/// Whether `affected` is the ability's controller alone (CR 109.5).
fn controller(affected: &Value) -> bool {
    let Some([(k, players)]) = affected.obj() else {
        return false;
    };
    k == "Players"
        && kind(players) == Some("One")
        && kind(args(players)) == Some("AbilityController")
}

/// The duration of a play permission this lane lowers: end of this turn, or
/// end of the controller's next turn (CR 611.2a).
fn play_until(d: &Value) -> Option<PlayUntil> {
    if d.str() == Some("EndOfTurn") {
        return Some(PlayUntil::ThisTurn);
    }
    if let Some(who) = d.get("UntilEndOfNextTurn")
        && kind(who) == Some("AbilityController")
        && who.get("args").is_none_or(Value::is_null)
    {
        return Some(PlayUntil::EndOfYourNextTurn);
    }
    None
}

/// The whole effect's frame, up to but not including the permission itself:
/// end of turn (or end of controller's next turn), made by the ability's
/// source, over the controller, with one `PlayerRule::PlayPermission` change
/// and a reading of one designated object. `None` for any other effect, which
/// keeps the shared lowering.
fn frame(a: &Value) -> Option<(PlayUntil, &Value)> {
    let until = play_until(a.get("duration").unwrap_or(&Value::Null))?;
    if kind(a.get("source").unwrap_or(&Value::Null)) != Some("Source") {
        return None;
    }
    // CR 611.2c: a live reading and a snapshot one name the same card.
    match a.get("evaluation").and_then(Value::str) {
        Some("Snapshot" | "LiveObjects") => {}
        _ => return None,
    }
    if !controller(a.get("affected").unwrap_or(&Value::Null)) {
        return None;
    }
    let [change] = a.get("changes").and_then(Value::arr)? else {
        return None;
    };
    permission(change).map(|p| (until, p))
}

/// A play permission over one card exiled from the top of a library
/// (`ObjRef::Exiled`, CR 406.1, 601.3, 611.2a).
fn exiled_card(p: &Value, until: PlayUntil) -> Option<Effect> {
    super::super::statics::check_keys(p, &["action", "cards", "filter", "origins"]).ok()?;
    let cast_only = match p.get("action").and_then(Value::str) {
        Some("CastSpell") => true,
        Some("Either") => false,
        _ => return None,
    };
    if kind(p.get("filter").unwrap_or(&Value::Null)) != Some("Any") {
        return None;
    }
    if !matches!(
        p.get("origins").and_then(Value::arr),
        Some([Value::Str(z)]) if z == "Exile"
    ) {
        return None;
    }
    let cards = p.get("cards").unwrap_or(&Value::Null);
    if kind(cards) != Some("One") {
        return None;
    }
    match super::super::filter::set(cards) {
        Ok(ObjSet::One(card @ ObjRef::Exiled(_))) => {
            Some(Effect::Library(Box::new(Library::MayPlayUntil {
                card,
                until,
                cast_only,
            })))
        }
        _ => None,
    }
}

/// The permission's one target card, when every part is the shape this lane
/// lowers (CR 601.2c, 601.3); anything else is this lane's shape refusal.
fn target_card(p: &Value) -> Result<ObjRef, String> {
    let deny = || shape("cast permission");
    // TC1-I363: a key this lane does not read would lower a broader
    // permission, so it refuses by shape instead.
    super::super::statics::check_keys(p, &["action", "cards", "filter", "origins"])
        .map_err(|_| deny())?;
    if p.get("action").and_then(Value::str) != Some("CastSpell")
        || kind(p.get("filter").unwrap_or(&Value::Null)) != Some("Any")
    {
        return Err(deny());
    }
    // CR 601.3: a card cast from the graveyard it lies in.
    if !matches!(
        p.get("origins").and_then(Value::arr),
        Some([Value::Str(z)]) if z == "Graveyard"
    ) {
        return Err(deny());
    }
    let cards = p.get("cards").unwrap_or(&Value::Null);
    if kind(cards) != Some("One") {
        return Err(deny());
    }
    // CR 611.2c: exactly one designated card, never a set of them: a target,
    // or the ability's own source card ("cast it from your graveyard", CR 113.6b).
    match super::super::filter::set(cards) {
        Ok(ObjSet::One(o @ (ObjRef::Target(_) | ObjRef::Source))) => Ok(o),
        _ => Err(deny()),
    }
}

/// Whether `p` is the controller's graveyard as a `Zone` object set:
/// `cards` is `Zone(Card, Players(One(Affected | AbilityController), Graveyard))`,
/// `action` is `CastSpell`, and `origins` is `["Graveyard"]` (CR 601.3, 611.2a,
/// 611.2c). Lowers to [`Effect::TurnRule`] with [`Rule::CastFromGraveyard`],
/// combining the card-set filter and the permission filter.
fn graveyard_set(a: &Value, p: &Value) -> Option<Result<Effect, String>> {
    if p.get("action").and_then(Value::str) != Some("CastSpell")
        || !matches!(
            p.get("origins").and_then(Value::arr),
            Some([Value::Str(z)]) if z == "Graveyard"
        )
    {
        return None;
    }
    let cards = p.get("cards")?;
    if kind(cards) != Some("Zone") {
        return None;
    }
    if let Err(e) = super::super::statics::check_keys(
        a,
        &[
            "kind",
            "affected",
            "changes",
            "duration",
            "evaluation",
            "source",
        ],
    ) {
        return Some(Err(e));
    }
    if super::super::statics::check_keys(p, &["action", "cards", "filter", "origins"]).is_err() {
        return None;
    }
    let z = args(cards);
    if kind(z) != Some("Card")
        || super::super::statics::check_keys(z, &["kind", "scope", "filter"]).is_err()
    {
        return None;
    }
    let [(sk, sv)] = z.get("scope")?.obj()? else {
        return None;
    };
    if sk != "Players"
        || super::super::statics::check_keys(sv, &["players", "zone"]).is_err()
        || sv.get("zone").and_then(Value::str) != Some("Graveyard")
    {
        return None;
    }
    let players = sv.get("players")?;
    if kind(players) != Some("One")
        || !matches!(kind(args(players)), Some("Affected" | "AbilityController"))
    {
        return None;
    }
    let cf = super::super::filter::filter(z.get("filter").unwrap_or(&Value::Null));
    let pf = super::super::filter::filter(p.get("filter").unwrap_or(&Value::Null));
    let filter = match (cf, pf) {
        (Ok(Filter::Any), Ok(f)) | (Ok(f), Ok(Filter::Any)) => f,
        (Ok(l), Ok(r)) => Filter::AllOf(vec![l, r]),
        (Err(e), _) | (_, Err(e)) => return Some(Err(e)),
    };
    Some(Ok(Effect::TurnRule(Rule::CastFromGraveyard(filter))))
}

/// A play permission over the cards in exile linked to the source (CR 607.2a,
/// 305.1, 601.3, 611.2a): `cards` is the shared exile's cards passing
/// `ExiledWith(Source)`, alone or beside `OwnedBy(you)`, from exile, `filter`
/// `Any`.
fn linked_cards(p: &Value, until: PlayUntil) -> Option<Effect> {
    super::super::statics::check_keys(p, &["action", "cards", "filter", "origins"]).ok()?;
    let cast_only = match p.get("action").and_then(Value::str) {
        Some("CastSpell") => true,
        Some("Either") => false,
        _ => return None,
    };
    if kind(p.get("filter").unwrap_or(&Value::Null)) != Some("Any")
        || !matches!(
            p.get("origins").and_then(Value::arr),
            Some([Value::Str(z)]) if z == "Exile"
        )
    {
        return None;
    }
    let cards = p.get("cards")?;
    let z = args(cards);
    if kind(cards) != Some("Zone")
        || kind(z) != Some("Card")
        || z.get("scope").and_then(|s| s.get("Shared")).and_then(Value::str) != Some("Exile")
    {
        return None;
    }
    let f = z.get("filter")?;
    let linked = |f: &Value| kind(f) == Some("ExiledWith") && kind(args(f)) == Some("Source");
    let yours = |f: &Value| {
        kind(f) == Some("OwnedBy")
            && kind(args(f)) == Some("One")
            && kind(args(args(f))) == Some("AbilityController")
    };
    let owned = match (kind(f), args(f).arr()) {
        _ if linked(f) => false,
        (Some("AllOf"), Some([l, r])) if linked(l) && yours(r) || yours(l) && linked(r) => true,
        _ => return None,
    };
    Some(Effect::Library(Box::new(Library::MayPlayLinked {
        link: 0,
        until,
        cast_only,
        owned,
    })))
}

/// One `Operation` by kind: `CreateContinuousEffect` over one cast
/// permission is this lane's, else today's lowering and refusal.
fn cast_permit(k: &str, a: &Value) -> Answer<Effect> {
    if k != "CreateContinuousEffect" {
        return None;
    }
    let (until, p) = frame(a)?;
    if let Some(e) = exiled_card(p, until) {
        return Some(Ok(e));
    }
    if let Some(e) = linked_cards(p, until) {
        return Some(Ok(e));
    }
    if until != PlayUntil::ThisTurn {
        return None;
    }
    if let Some(res) = graveyard_set(a, p) {
        return Some(res);
    }
    Some(target_card(p).map(Effect::MayCastThisTurn))
}
