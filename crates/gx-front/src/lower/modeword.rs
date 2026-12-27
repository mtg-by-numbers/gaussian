//! `gx-front::lower::modeword`: the words of one mode of a modal spell, spread as
//! an ability's are by the "up to" lane (`lanes::m1_t4`; CR 700.2c, 601.2c, 107.3a).

use super::lanes::m1_t4::{
    Allow, MAX_TARGETS, Var, field_mut, fixed_places, rewrite, spread_specs, var_of, variable_with,
};
use crate::json::Value;
use gx_ir::effect::{TargetCount, TargetTotal};
use gx_ir::filter::Relation;

/// Spread announcement, body, up-to places, per-player seat filters, fixed
/// distinctness ranges, variable word, and total caps of a mode or branch
/// (its places counted from the mode's own first target).
pub struct ModeSpread {
    pub ann: Value,
    pub body: Value,
    pub places: Vec<Option<u8>>,
    pub opps: Vec<Option<Relation>>,
    pub distinct: Vec<(u8, u8)>,
    pub word: Option<TargetCount>,
    pub totals: Vec<TargetTotal>,
}

/// How many targets the words of mode announcement `ann` spread to, a variable
/// word not counted (it takes what the modes leave of eight).
pub fn mode_places(ann: &Value, any_only: bool) -> usize {
    let Some(specs) = ann.get("targets").and_then(Value::arr) else {
        return 0;
    };
    let allow = Allow {
        per_player: false,
        fixed: true,
        var: true,
        any_only,
        totals: true,
    };
    (0..specs.len())
        .filter(|&s| var_of(&specs[s], allow).is_none())
        .map(|s| fixed_places(specs, s, allow))
        .sum()
}

/// Whether mode announcement `ann` has an "X target", "up to X target", or
/// "any number of target" word.
pub fn mode_has_word(ann: &Value, any_only: bool) -> bool {
    let allow = Allow {
        per_player: false,
        fixed: true,
        var: true,
        any_only,
        totals: true,
    };
    ann.get("targets")
        .and_then(Value::arr)
        .is_some_and(|ts| ts.iter().any(|t| var_of(t, allow).is_some()))
}

/// One mode or sub-body (CR 700.2c, 603.12, 702.33d, 702.174m) with multi-target
/// words: its announcement and body with the words spread as for an ability, and
/// each spread target's place, per-player seat filter, distinctness range, count
/// bound, and total cap. `None`: the mode has no word this lane lowers.
pub fn spread_mode(
    ann: &Value,
    body: &Value,
    room: Option<usize>,
    any_only: bool,
    per_player: bool,
    totals: bool,
) -> Option<ModeSpread> {
    let specs = ann.get("targets")?.arr()?;
    let allow = Allow {
        per_player,
        fixed: true,
        var: room.is_some(),
        any_only,
        totals,
    };
    let spread = spread_specs(specs, allow, room.unwrap_or(MAX_TARGETS))?;
    // CR 601.2c: a total bounds no count, so "any number" with one that shares the
    // eight places could leave a legal choice unoffered: refuse it here.
    let short = |(start, places, var): (u8, u8, Var)| {
        var == Var::Any
            && usize::from(places) < MAX_TARGETS
            && spread.totals.iter().any(|t| t.start == start)
    };
    if spread.var.is_some_and(short) {
        return None;
    }
    let (mut ann, mut body) = (ann.clone(), body.clone());
    *field_mut(&mut ann, "targets")? = Value::Arr(spread.specs);
    rewrite(&mut body, &spread.map);
    let word = spread.var.and_then(|(start, places, var)| {
        (var != Var::Any).then_some(TargetCount {
            start,
            places,
            min_x: var == Var::ExactX,
            max_x: true,
        })
    });
    Some(ModeSpread {
        ann,
        body,
        places: spread.places,
        opps: spread.opps,
        distinct: spread.distinct,
        word,
        totals: spread.totals,
    })
}

/// One mode of a modal spell whose last word is "X target" or "up to X target" objects (CR
/// 700.2c, 601.2c, 107.3a), in [`spread_mode`]'s form with the word kept as one place and a
/// run word (`xrun`, design 05 "X-bounded target word past eight places"): its picks follow
/// the body's places, so X is bounded by the legal targets and what can be paid, never by the
/// places the other modes leave. Each spec before the word is one fixed target. `None`: the
/// mode has no such word, and spreads.
pub fn run_mode(ann: &Value, body: &Value) -> Option<ModeSpread> {
    use super::xrun;
    let (t, others) = ann.get("targets")?.arr()?.split_last()?;
    let at = u8::try_from(others.len()).ok()?;
    let (min_x, max_x) = xrun::word(t, i64::from(at)).filter(|w| w.1)?;
    if !others.iter().enumerate().all(|(i, o)| xrun::one(o, i)) {
        return None;
    }
    let mut spec = t.clone();
    *field_mut(&mut spec, "count")? = Value::Null;
    let mut specs = others.to_vec();
    specs.push(spec);
    let (mut ann, mut body) = (ann.clone(), body.clone());
    *field_mut(&mut ann, "targets")? = Value::Arr(specs);
    xrun::rewrite(&mut body, i64::from(at));
    let mut places = vec![None; usize::from(at)];
    places.push(Some(0));
    let word = TargetCount {
        start: at,
        places: 1,
        min_x,
        max_x,
    };
    Some(ModeSpread {
        ann,
        body,
        places,
        opps: vec![None; usize::from(at) + 1],
        distinct: Vec::new(),
        word: Some(word),
        totals: Vec::new(),
    })
}

fn count_any(ann: Option<&Value>, totals: Option<bool>, die_ok: bool) -> usize {
    let ts = ann.and_then(|a| a.get("targets")).and_then(Value::arr);
    ts.map_or(0, |ts| {
        ts.iter()
            .filter(|t| variable_with(t, totals) == Some(Var::Any) || (die_ok && die_total_any(t)))
            .count()
    })
}

/// Whether `t` is an `AnyNumber` object target carrying a `TotalProperty` whose
/// cap is a `DieResult` (lowered inside a reflexive trigger after a die roll).
fn die_total_any(t: &Value) -> bool {
    let plain = |k: &str| t.get(k).is_none_or(|v| v.is_null() || v.arr() == Some(&[]));
    let Some([c]) = t.get("constraints").and_then(Value::arr) else {
        return false;
    };
    let Some(tp) = c.get("TotalProperty") else {
        return false;
    };
    t.get("count").and_then(Value::str) == Some("AnyNumber")
        && t.get("kind").and_then(|k| k.get("Object")).is_some()
        && plain("chooser")
        && plain("distribute")
        && tp.get("comparison").and_then(Value::str) == Some("LessOrEqual")
        && matches!(
            tp.get("property").and_then(Value::str),
            Some("ManaValue" | "Power")
        )
        && tp
            .get("amount")
            .and_then(|a| a.get("kind"))
            .and_then(Value::str)
            == Some("DieResult")
}

fn reflexive_any(v: &Value) -> usize {
    match v {
        Value::Obj(m) => {
            let own = if v.get("kind").and_then(Value::str) == Some("ReflexiveTrigger") {
                count_any(
                    v.get("args").and_then(|a| a.get("announcement")),
                    Some(true),
                    true,
                )
            } else {
                0
            };
            own + m.iter().map(|(_, x)| reflexive_any(x)).sum::<usize>()
        }
        Value::Arr(xs) => xs.iter().map(reflexive_any).sum(),
        _ => 0,
    }
}

/// Counts `AnyNumber` target words in modal options (CR 700.2c), kicker
/// `CostBranch` branches (CR 702.33d), and nested `ReflexiveTrigger`s (CR 603.12).
pub(in crate::lower) fn extra_any_words(mut x: &Value) -> usize {
    while x.get("kind").and_then(Value::str) == Some("WithPresentation") {
        let Some(i) = x.get("args").and_then(|g| g.get("ability")) else {
            return 0;
        };
        x = i;
    }
    let (kind, args) = (x.get("kind").and_then(Value::str), x.get("args"));
    let triggered = kind == Some("Triggered");
    let modal = matches!(kind, Some("Spell" | "Triggered" | "Activated"))
        .then(|| {
            args?
                .get("announcement")?
                .get("modes")?
                .get("options")?
                .arr()
        })
        .flatten()
        .map_or(0, |os| {
            os.iter()
                .map(|o| count_any(o.get("announcement"), Some(triggered), false))
                .sum()
        });
    let is_kick = kind == Some("CostBranch")
        && args.and_then(|g| g.get("keyword")).and_then(Value::str) == Some("Kicker");
    let kicked: usize = if is_kick {
        ["paid", "unpaid"]
            .iter()
            .filter_map(|b| args?.get(b))
            .filter(|s| s.get("kind").and_then(Value::str) == Some("Spell"))
            .map(|s| {
                count_any(
                    s.get("args").and_then(|g| g.get("announcement")),
                    None,
                    false,
                )
            })
            .sum()
    } else {
        0
    };
    modal + kicked + reflexive_any(x)
}
