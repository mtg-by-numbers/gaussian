//! `gx-front::lower::cast_filter`: the `Cast` object filter inside a spell filter: "spells you cast
//! from your graveyard" or "spells you cast from anywhere other than your hand" (CR 601.2a, 601.2f,
//! 402.1, 404.1, 108.3).
//!
//! The filter says where the spell was cast from, so it lowers to [`Filter::CastFrom`] (the
//! zone), and for a hand or graveyard of "your" (or of the spell's caster when the enclosing
//! cost modifier is restricted to the ability's controller, CR 112.2, 601.2i) an owner test
//! beside it (a card in a hand or a graveyard is its owner's, CR 404.1, 108.3). `by` is absent
//! or the ability's controller, as for the source's own test (`super::flow::cast_from`).
//! Compile accepts `CastFrom` only at a cost modifier's spell filter. With no zone and no `by`
//! it is [`Filter::WasCast`], the fact of a spell or permanent (CR 601.2a, 707.10); with no zone
//! and `by` it is refused (`shape:cast filter without a zone`), since the fact does not say who
//! cast it.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::filter::{Filter, Relation, Zone};
use gx_ir::flow::Cond;
use std::cell::Cell;

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The filter `spells` of a cast trigger's spell (CR 601.2a, 723.3d).
/// `Filter::Designated(Designation::Prepared)` on a cast trigger tests whether the cast spell is a
/// prepared spell (a cast copy of a preparation card's prepare spell, face 1, CR 723.3d).
pub(super) fn cast(spells: &Value) -> Result<Filter, Refusal> {
    super::filter::filter(spells)
}

/// The zone a `Cast` filter's `from` member names (CR 601.2a): none for null,
/// else exile, or a hand or graveyard of the caster or of every player.
pub(super) fn cast_zone_with(from: &Value, caster_is_you: bool) -> Result<Option<Zone>, Refusal> {
    if matches!(from, Value::Null) {
        return Ok(None);
    }
    if from.get("Shared").and_then(Value::str) == Some("Exile") {
        return Ok(Some(Zone::Exile));
    }
    let Some(p) = from.get("Players") else {
        return Err(shape("cast from zone"));
    };
    let who = field(p, "players");
    let mine = is_you_players(who) || (caster_is_you && is_caster_of_candidate(who));
    if !mine && kind(who) != Some("All") {
        return Err(shape("cast from another player's zone"));
    }
    match field(p, "zone").str() {
        Some("Hand") => Ok(Some(Zone::Hand)),
        Some("Graveyard") => Ok(Some(Zone::Graveyard)),
        _ => Err(shape("cast from zone")),
    }
}

/// The zone and `by_you` flag of a `Cast` object filter's arguments `a` (CR 601.2a, 603.4):
/// `by` is absent (`false`) or the ability's controller (`true`), and `from` is [`cast_zone_with`].
pub(super) fn cast_from_of_with(
    a: &Value,
    caster_is_you: bool,
) -> Result<(Option<Zone>, bool), Refusal> {
    let by_you = match field(a, "by") {
        Value::Null => false,
        by if is_you_players(by) => true,
        _ => return Err(shape("cast by another player")),
    };
    Ok((cast_zone_with(field(a, "from"), caster_is_you)?, by_you))
}

std::thread_local! {
    /// Whether the enclosing spell-cost modifier applies only to the ability's
    /// controller (`Who::You`), so `PlayerRef::CasterOf(Candidate)` is the
    /// ability's controller (CR 112.2, 601.2i).
    static CASTER_IS_YOU: Cell<bool> = const { Cell::new(false) };
}

/// Runs `f` with [`CASTER_IS_YOU`] set to `yes`, restoring the previous value
/// when dropped.
pub(super) fn with_caster_is_you<R>(yes: bool, f: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            CASTER_IS_YOU.with(|c| c.set(self.0));
        }
    }
    let _restore = Restore(CASTER_IS_YOU.with(|c| c.replace(yes)));
    f()
}

/// Whether `who` is `One(AbilityController)`.
pub(super) fn is_you_players(who: &Value) -> bool {
    kind(who) == Some("One") && kind(args(who)) == Some("AbilityController")
}

/// Whether `who` is `One(CasterOf(Candidate))`: the player who cast the tested
/// spell (CR 601.2a, 112.2).
pub(super) fn is_caster_of_candidate(who: &Value) -> bool {
    kind(who) == Some("One")
        && kind(args(who)) == Some("CasterOf")
        && kind(args(args(who))) == Some("Candidate")
}

/// Whether `f` is "you cast it", with no zone named.
pub(super) fn cast_by_you(f: &Value) -> bool {
    let a = args(f);
    kind(f) == Some("Cast")
        && matches!(a.get("from"), Some(Value::Null) | None)
        && a.get("by").is_some_and(is_you_players)
}

/// Lowers `Not(Cast)` on the source permanent or spell (CR 601.2a, 707.10).
/// When the zone names `CasterOf(Candidate)` ("cast from anywhere other than
/// its caster's hand"), requires `SourceCast(None)` beside the negation so an
/// uncast copy or permanent put onto the battlefield fails.
pub(super) fn source_not_cast(inner: &Value) -> Result<Cond, Refusal> {
    let a = args(inner);
    let (z, by_you) = cast_from_of_with(a, true)?;
    let cast = |z| {
        if by_you {
            Cond::SourceCastByYou(z)
        } else {
            Cond::SourceCast(z)
        }
    };
    if let Some(z) = z
        && cast_has_caster_of(a)
        && !crate::toggle::on("not-cast-from-hand-accepts-copy")
    {
        return Ok(Cond::All(vec![
            cast(None),
            Cond::Not(Box::new(cast(Some(z)))),
        ]));
    }
    Ok(Cond::Not(Box::new(cast(z))))
}

/// Whether a `Cast` filter's arguments `a` name `One(CasterOf(Candidate))` as
/// the owner of its `from` zone.
fn cast_has_caster_of(a: &Value) -> bool {
    a.get("from")
        .and_then(|f| f.get("Players"))
        .and_then(|p| p.get("players"))
        .is_some_and(is_caster_of_candidate)
}

/// The filter of a `Cast` object filter whose arguments are `a`.
pub fn filter(a: &Value) -> Result<Filter, Refusal> {
    let caster_is_you = CASTER_IS_YOU.with(Cell::get);
    let (Some(zone), _) = cast_from_of_with(a, caster_is_you)? else {
        // CR 601.2a: the fact does not say who cast it outside the entering-controller case
        // (`lanes::evsubj_ref` lowers `by: You` to `Filter::WasCastByYou`).
        return match field(a, "by") {
            Value::Null => Ok(Filter::WasCast),
            _ => Err(shape("cast filter without a zone")),
        };
    };
    let from = a.get("from").unwrap_or(&Value::Null);
    let mine = from
        .get("Players")
        .and_then(|p| p.get("players"))
        .is_some_and(|w| is_you_players(w) || (caster_is_you && is_caster_of_candidate(w)));
    let at = Filter::CastFrom(zone);
    Ok(if mine {
        Filter::AllOf(vec![at, Filter::Owner(Relation::You)])
    } else {
        at
    })
}
