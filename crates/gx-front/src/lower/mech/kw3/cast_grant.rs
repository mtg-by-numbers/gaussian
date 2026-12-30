//! Cascade, storm or demonstrate granted to the spells a permanent's controller casts, by a static over the
//! stack's spells (CR 702.85a, 702.40a, 702.144a, 113.10, 613.1f): "Sliver spells you cast have cascade".
//!
//! The grant is one triggered ability of the spell itself, as the printed keyword is (CR 113.7):
//! when its controller casts a spell that passes the static's filter, the keyword's body with the
//! event's spell in place of the source ([`TriggerEvent::CastGiven`], the row the given-cascade
//! static uses). The test "you cast it" of the filter holds of every spell this fires for, so it
//! is dropped (a copy is not cast, CR 707.10); "the first spell you cast each turn" is the
//! row's count. A zone it names, another mechanic or another change keep their refusals (`None`). The grant works from the moment the
//! spell is cast (CR 601.2i, 603.2). Wrong lowerings (scenario mutants): every player's
//! casts, or every spell. [`next_spell`] is the same keyword promised to the next spell.

use super::{cascade, own_cast, trig};
use crate::json::Value;
use crate::lower::{Refusal, args, filter::filter, kind, null};
use crate::toggle;
use gx_ir::ability::{Ability, DelayedTrigger, TriggerEvent};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::rule::Rule;

/// Whether `f` is the zoneless "you cast it" (`Cast { by: you, from: null }`).
fn is_cast_by_you(f: &Value) -> bool {
    let a = args(f);
    kind(f) == Some("Cast")
        && null(a.get("from"))
        && a.get("by")
            .is_some_and(|w| kind(w) == Some("One") && kind(args(w)) == Some("AbilityController"))
}

/// The spells' filter of a static's stack scope, less its "you cast it".
fn spells(f: &Value) -> Option<Result<Filter, Refusal>> {
    if is_cast_by_you(f) {
        return Some(Ok(Filter::Any));
    }
    // CR 601.2i: "the first spell you cast each turn" is one you cast.
    if kind(f) == Some("NthCast") {
        return Some(filter(f));
    }
    let parts = (kind(f) == Some("AllOf"))
        .then(|| args(f).arr())
        .flatten()?;
    if parts.iter().filter(|p| is_cast_by_you(p)).count() != 1 {
        return None;
    }
    let rest: Result<Vec<_>, _> = parts
        .iter()
        .filter(|p| !is_cast_by_you(p))
        .map(filter)
        .collect();
    Some(rest.map(Filter::AllOf))
}

/// The abilities of a static giving cascade to spells (a player rule, [`super::cascade_given`])
/// or giving cascade or storm to the stack's spells ([`abilities`]), or `None`.
pub fn given(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    super::cascade_given::abilities(a).or_else(|| abilities(a))
}

/// The abilities a printed static granting cascade or storm to the spells its controller casts
/// lowers to, or `None` when `a` is not one.
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    if kind(a) != Some("Static") {
        return None;
    }
    let x = args(a);
    if x.get("kind").and_then(Value::str) != Some("Ordinary") {
        return None;
    }
    let objs = x.get("affected")?.get("Objects")?;
    let z = args(objs);
    let stack = kind(objs) == Some("Zone")
        && z.get("kind").and_then(Value::str) == Some("Spell")
        && z.get("scope")
            .and_then(|s| s.get("Shared"))
            .and_then(Value::str)
            == Some("Stack");
    let [c] = x.get("changes")?.arr()? else {
        return None;
    };
    if !stack {
        return None;
    }
    let body = keyword_body(c)?;
    let sp = spells(z.get("filter")?)?;
    // Wrong lowerings (scenario mutants): every player's casts, or every spell.
    let players = if toggle::on("cast-grant-any-caster") {
        PlayerSet::All
    } else {
        PlayerSet::One(PlayerRef::You)
    };
    if let Err(r) = crate::lower::statics::check_keys(x, &["kind", "affected", "changes"]) {
        return Some(Err(r));
    }
    Some(sp.map(|spells| {
        let spells = if toggle::on("cast-grant-any-spell") {
            Filter::Any
        } else {
            spells
        };
        let given = |spells| TriggerEvent::CastGiven { players, spells };
        let event = match spells {
            // Wrong lowering (scenario mutant): only the casts heard since the permanent came count.
            Filter::NthCast(spells, 1) if toggle::on("cast-grant-first-since-it-came") => {
                TriggerEvent::OnceEachTurn(Box::new(given(*spells)))
            }
            // CR 603.2: the row counts the casts of the turn, those before the permanent came too.
            Filter::NthCast(spells, n) => TriggerEvent::NthEachTurn(Box::new(given(*spells)), n),
            spells => given(spells),
        };
        vec![Ability::Triggered { event, body }]
    }))
}

/// The body of the cascade or storm that the change `c` gives a spell, or `None` for any other
/// change. The ability is the spell's own (CR 113.7), so its source is the spell; the event's
/// spell is the same object, named as the given cascade does.
fn keyword_body(c: &Value) -> Option<Body> {
    let m = args(c)
        .get("args")
        .filter(|_| kind(c) == Some("GrantAbility") && kind(args(c)) == Some("Mechanic"))?;
    if !["amount", "cost", "filter"].iter().all(|k| null(m.get(k))) {
        return None;
    }
    let of = ObjRef::EventSubject;
    match m.get("mechanic").and_then(Value::str)? {
        "Cascade" => Some(cascade::body(of)),
        "Storm" => Some(trig::storm_body(of)),
        // CR 702.144a: each copy is of the spell that has it.
        "Demonstrate" => Some(own_cast::demonstrate(of)),
        _ => None,
    }
}

/// Cascade of every spell `each` names that you cast this turn (CR 702.85a, 611.2c): a delayed trigger
/// that hears each such cast. The zone it is cast from is a condition of the trigger (CR 603.4).
pub fn cascade_this_turn(each: &Value) -> Result<Effect, Refusal> {
    let mut parts = match filter(each)? {
        Filter::AllOf(parts) => parts,
        one => vec![one],
    };
    let mut body = cascade::body(ObjRef::EventSubject);
    // Wrong lowering (scenario mutant): a spell cast from anywhere has it.
    let anywhere = toggle::on("turn-cascade-from-anywhere");
    parts.retain(|p| {
        let Filter::CastFrom(z) = p else {
            return true;
        };
        if !anywhere {
            let at = Effect::Intervening(Cond::OnEvent(Box::new(Cond::SpellCastFrom(*z))));
            body.effects.insert(0, at);
        }
        false
    });
    Ok(you_cast(Filter::AllOf(parts), body, false))
}

/// `body`, an ability of the spell, as you cast a spell of `spells` this turn: the first, or (`once`
/// false) each.
fn you_cast(spells: Filter, body: Body, once: bool) -> Effect {
    Effect::DelayedTrigger(Box::new(DelayedTrigger {
        event: TriggerEvent::CastGiven {
            players: PlayerSet::One(PlayerRef::You),
            spells,
        },
        body,
        subject: None,
        once,
        next: false,
        hold: None,
        player: None,
        number: None,
        first: false,
        waits: None,
        combat: false,
    }))
}

/// Cascade or storm promised to one later cast of the turn: the keyword does one thing, as
/// that spell is cast (CR 702.85a, 702.40a), so it is a delayed trigger on the next such cast of
/// the turn (CR 603.7b). `None` for a change that is no keyword of a cast: another part of the
/// spell reads it.
pub fn next_spell(a: &Value) -> Option<Result<Effect, Refusal>> {
    let [c] = a.get("changes")?.arr()? else {
        return None;
    };
    let n = a.get("subject")?.get("Next")?;
    let shield = kind(c) == Some("CantBeCountered") && null(c.get("args"));
    let body = if shield { None } else { Some(keyword_body(c)?) };
    // CR 702.85a: the ability is the caster's, and a delayed trigger is its maker's (CR 603.7d).
    if n.get("player").and_then(kind) != Some("AbilityController")
        || !matches!(n.get("this_turn"), Some(Value::Bool(true)))
        || !matches!(n.get("from_hand"), Some(Value::Bool(false)))
    {
        return Some(Err(crate::lower::shape("next spell of another player")));
    }
    Some(
        filter(n.get("spells").unwrap_or(&Value::Null)).map(|spells| {
            // CR 101.2, 601.2i: no ability of the spell's, but a rule the cast uses up.
            let Some(body) = body else {
                return Effect::TurnRule(Rule::SpellsCantBeCountered(spells, true));
            };
            you_cast(spells, body, true)
        }),
    )
}
