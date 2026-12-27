//! `gx-front::lower::cast_filter`: the `Cast` object filter inside a spell filter: "spells you cast
//! from your graveyard" or "spells you cast from anywhere other than your hand" (CR 601.2a, 601.2f,
//! 402.1, 404.1, 108.3).
//!
//! The filter says where the spell was cast from, so it lowers to [`Filter::CastFrom`] (the
//! zone), and for a hand or graveyard of "your" (or of the spell's caster when the enclosing
//! cost modifier is restricted to the ability's controller, CR 112.2, 601.2i) an owner test
//! beside it (a card in a hand or a graveyard is its owner's, CR 404.1, 108.3). `by` is absent
//! or the ability's controller, as for the source's own test (`super::flow::cast_from`); no
//! zone is refused by name (`shape:cast filter without a zone`), since "was cast" holds of every
//! spell a cost is set for and of none elsewhere. Compile accepts the atom only at a cost
//! modifier's spell filter.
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
    let zone =
        cast_from_of_with(a, caster_is_you)?.ok_or_else(|| shape("cast filter without a zone"))?;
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

/// Whether `cast` is `ObjectFilter::Cast` with `from` naming the caster's hand,
/// graveyard, or (when `allow_library`) library and `by` permitted
/// (`allow_you_by`: null or `One(AbilityController)`, else null only).
fn is_supported_caster_of_cast(v: &Value, allow_you_by: bool, allow_library: bool) -> bool {
    if kind(v) != Some("Cast") {
        return false;
    }
    let a = args(v);
    let by = a.get("by").unwrap_or(&Value::Null);
    let by_ok = matches!(by, Value::Null) || (allow_you_by && is_you_players(by));
    if !by_ok {
        return false;
    }
    let Some(p) = a.get("from").and_then(|f| f.get("Players")) else {
        return false;
    };
    let zone_ok = match p.get("zone").and_then(Value::str) {
        Some("Hand" | "Graveyard") => true,
        Some("Library") => allow_library,
        _ => false,
    };
    zone_ok && p.get("players").is_some_and(is_caster_of_candidate)
}

/// Counts `CasterOf(Candidate)` casts supported inside a cost-modifier spell filter.
fn count_cost_filter_casts(v: &Value) -> u32 {
    match kind(v) {
        Some("Cast") => u32::from(is_supported_caster_of_cast(v, true, false)),
        Some("Not") => count_cost_filter_casts(args(v)),
        Some("AllOf" | "AnyOf") => args(v)
            .arr()
            .unwrap_or(&[])
            .iter()
            .map(count_cost_filter_casts)
            .sum(),
        _ => 0,
    }
}

/// Unwraps `Cast` or `Not(Cast)` inside a cast trigger's spell filter.
fn trigger_cast_inner(v: &Value) -> Option<&Value> {
    match kind(v) {
        Some("Cast") => Some(v),
        Some("Not") if kind(args(v)) == Some("Cast") => Some(args(v)),
        _ => None,
    }
}

/// Counts `CasterOf(Candidate)` casts supported in a trigger event `ev` (bare
/// `Spell`, `Filtered`, or `AnyOf` arms of a `Triggered` ability; never `EventHistory`).
fn count_trigger_event_casts(ev: &Value) -> u32 {
    if let Some(arms) = ev.get("AnyOf").and_then(Value::arr) {
        return arms.iter().map(count_trigger_event_casts).sum();
    }
    if let Some(f) = ev.get("Filtered") {
        return count_trigger_event_casts(f.get("event").unwrap_or(&Value::Null));
    }
    let Some(p) = ev.get("Spell") else {
        return 0;
    };
    if p.get("event").and_then(Value::str) != Some("Cast") {
        return 0;
    }
    let spells = p.get("spells").unwrap_or(&Value::Null);
    if let Some(inner) = trigger_cast_inner(spells) {
        return u32::from(is_supported_caster_of_cast(inner, false, true));
    }
    if kind(spells) == Some("AllOf") {
        let arms = args(spells).arr().unwrap_or(&[]);
        let casts: Vec<&Value> = arms.iter().filter_map(trigger_cast_inner).collect();
        if let [one] = casts.as_slice() {
            return u32::from(is_supported_caster_of_cast(one, false, true));
        }
    }
    0
}

/// Counts `CasterOf(Candidate)` casts supported on a source `ObjectMatches`
/// condition (`Cast`, `Not(Cast)`, or `AllOf` with `Cast`).
fn count_source_matches_casts(a: &Value) -> u32 {
    if kind(a.get("object").unwrap_or(&Value::Null)) != Some("Source") {
        return 0;
    }
    let f = a.get("filter").unwrap_or(&Value::Null);
    match kind(f) {
        Some("Cast") => u32::from(is_supported_caster_of_cast(f, true, false)),
        Some("Not") => u32::from(is_supported_caster_of_cast(args(f), true, false)),
        Some("AllOf") => args(f)
            .arr()
            .unwrap_or(&[])
            .iter()
            .filter(|x| is_supported_caster_of_cast(x, true, false))
            .count() as u32,
        _ => 0,
    }
}

/// Exempts `PlayerRef::CasterOf` and `ObjectRef::Candidate` inside an ability
/// `a` when every `CasterOf` and every `Candidate` in `a` sits at one of the
/// lowered caster-zone sites: a cast trigger event (positive or negated, any
/// caster set, hand/graveyard/library), a controller-only spell-cost modifier, a count of the
/// spells cast this turn or a source cast condition (CR 601.2a, 601.2f, 401.1, 402.1, 404.1, 112.2).
pub fn exempt(a: &Value, k: &str) -> bool {
    if !matches!(k, "PlayerRef::CasterOf" | "ObjectRef::Candidate") {
        return false;
    }
    fn walk(v: &Value, n: &mut [u32; 3]) {
        if let Some(items) = v.arr() {
            items.iter().for_each(|x| walk(x, n));
            return;
        }
        let Some(members) = v.obj() else { return };
        match kind(v) {
            Some("CasterOf") => n[0] += 1,
            Some("Candidate") => n[1] += 1,
            Some("Triggered") => {
                n[2] += count_trigger_event_casts(args(v).get("event").unwrap_or(&Value::Null));
            }
            Some("Static") => {
                let s = args(v);
                let you = kind(s) == Some("Ordinary")
                    && s.get("affected")
                        .and_then(|af| af.get("Players"))
                        .is_some_and(is_you_players);
                if you {
                    for c in s.get("changes").and_then(Value::arr).unwrap_or(&[]) {
                        if kind(c) == Some("PlayerRule")
                            && let Some(sp) = args(c).get("SpellCost").and_then(|r| r.get("spells"))
                        {
                            n[2] += count_cost_filter_casts(sp);
                        }
                    }
                }
            }
            // A watch reads each spell as its caster would (`super::history`).
            Some("EventHistory") => {
                let of = args(v)
                    .get("event")
                    .and_then(|e| e.get("Spell")?.get("spells"));
                n[2] += of.map_or(0, count_cost_filter_casts);
            }
            Some("ObjectMatches") => {
                n[2] += count_source_matches_casts(args(v));
            }
            _ => {}
        }
        members.iter().for_each(|(_, x)| walk(x, n));
    }
    let mut n = [0; 3];
    walk(a, &mut n);
    n[0] > 0 && n[2] == n[0] && n[1] == n[0]
}
