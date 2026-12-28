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
use gx_ir::filter::{Designation, Filter, Relation, Zone};
use gx_ir::flow::Cond;
use std::cell::Cell;

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The filter `spells` of a cast trigger's spell, refused where it asks for a "prepared spell", one
/// cast as a prepare spell (CR 723.3d). The filter of that state is the designation of a permanent
/// (CR 723.3a), which no spell has, so it would never pass.
pub(super) fn cast(spells: &Value) -> Result<Filter, Refusal> {
    fn asks(f: &Filter) -> bool {
        match f {
            Filter::Designated(d) => *d == Designation::Prepared,
            Filter::Not(x) => asks(x),
            Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(asks),
            _ => false,
        }
    }
    let spells = super::filter::filter(spells)?;
    match asks(&spells) {
        true => Err(shape("prepared spell")),
        false => Ok(spells),
    }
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

/// The zone a `Cast` object filter's arguments `a` name (CR 601.2a): `by` is
/// absent or the ability's controller, and `from` is [`cast_zone_with`].
pub(super) fn cast_from_of_with(a: &Value, caster_is_you: bool) -> Result<Option<Zone>, Refusal> {
    match field(a, "by") {
        Value::Null => {}
        by if is_you_players(by) => {}
        _ => return Err(shape("cast by another player")),
    }
    cast_zone_with(field(a, "from"), caster_is_you)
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
    let z = cast_from_of_with(a, true)?;
    if let Some(z) = z
        && cast_has_caster_of(a)
        && !crate::toggle::on("not-cast-from-hand-accepts-copy")
    {
        return Ok(Cond::All(vec![
            Cond::SourceCast(None),
            Cond::Not(Box::new(Cond::SourceCast(Some(z)))),
        ]));
    }
    Ok(Cond::Not(Box::new(Cond::SourceCast(z))))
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
    let Some(zone) = cast_from_of_with(a, caster_is_you)? else {
        // CR 601.2a: the fact does not say who cast it, so "you cast" is read only where the
        // trigger's event already names your object (`lanes::evsubj_ref`).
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
