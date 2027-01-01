//! `gx-front::lower::modeword`: the words of one mode of a modal spell, spread as
//! an ability's are by the "up to" lane (`total_word`; CR 700.2c, 601.2c, 107.3a).

use super::total_word::{
    Allow, MAX_TARGETS, Var, field_mut, fixed_places, per_player as required, rewrite,
    spread_specs, var_of,
};
use crate::json::Value;
use gx_ir::effect::{TargetCount, TargetRead, TargetTotal, TotalCap, TotalProp};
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
    pub read: Option<TargetRead>,
    /// Whether the word has fewer places than its text allows picks (`SpreadSpecs::cut`).
    pub cut: bool,
}

/// The dynamic "up to N" count of a mode's run word (`CastX` on a triggered mode, or a
/// spell's expression of `AnnouncedX` such as `2 * X`; CR 107.3a, 107.3m, 601.2c, 603.3d).
fn mode_read_expr(t: &Value, any_only: bool) -> Option<&Value> {
    let u = t.get("count")?.get("UpTo")?;
    let k = u.get("kind")?.str()?;
    let ok = match (any_only, k) {
        (true, "CastX") => u.get("args")?.get("kind")?.str() == Some("Source"),
        (false, "Multiply") => {
            let [a, b] = u.get("args")?.arr()? else {
                return None;
            };
            let is_x = |v: &Value| v.get("kind").and_then(Value::str) == Some("AnnouncedX");
            let is_c = |v: &Value| v.get("kind").and_then(Value::str) == Some("Constant");
            (is_c(a) && is_x(b)) || (is_x(a) && is_c(b))
        }
        _ => false,
    };
    ok.then_some(u)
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
        .filter(|&s| {
            var_of(&specs[s], allow).is_none() && mode_read_expr(&specs[s], any_only).is_none()
        })
        .map(|s| fixed_places(specs, s, allow))
        .sum()
}

/// Whether mode announcement `ann` has an "X target", "up to X target",
/// "any number of target", or read-count run word.
pub fn mode_has_word(ann: &Value, any_only: bool) -> bool {
    let allow = Allow {
        per_player: false,
        fixed: true,
        var: true,
        any_only,
        totals: true,
    };
    ann.get("targets").and_then(Value::arr).is_some_and(|ts| {
        ts.iter()
            .any(|t| var_of(t, allow).is_some() || mode_read_expr(t, any_only).is_some())
    })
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
    // Which places of a mode have a player in the game is not asked as the mode is chosen (CR 700.2a).
    if specs.iter().any(|t| required(t).is_some_and(|p| p.1)) {
        return None;
    }
    let allow = Allow {
        per_player,
        fixed: true,
        var: room.is_some(),
        any_only,
        totals,
    };
    let spread = spread_specs(specs, allow, room.unwrap_or(MAX_TARGETS))?;
    // CR 601.2c: a total bounds no count, so "any number" with one that shares the
    // eight places could leave a legal choice unoffered: refuse it here. Targets of different
    // players are at most one a player: seven are one of each opponent at the largest table.
    let short = |(start, places, var): (u8, u8, Var)| {
        let least = |t: &TargetTotal| {
            let a_player = (t.prop, t.cap) == (TotalProp::Controller, TotalCap::Apart);
            MAX_TARGETS - usize::from(a_player)
        };
        let mut own = spread.totals.iter().filter(|t| t.start == start);
        var == Var::Any && own.any(|t| usize::from(places) < least(t))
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
        read: None,
        cut: spread.cut,
    })
}

/// One mode of a modal spell or triggered ability whose last word is a run word (`xrun`,
/// CR 700.2c, 601.2c, 107.3a): "X target", "up to X target", "any number of target" (with a
/// total cap), or "up to N target" read from `CastX` or `2 * X`.
pub fn run_mode(ann: &Value, body: &Value, any_only: bool) -> Option<ModeSpread> {
    use super::xrun;
    let (t, others) = ann.get("targets")?.arr()?.split_last()?;
    let at = u8::try_from(others.len()).ok()?;
    let read_val = mode_read_expr(t, any_only)
        .map(crate::lower::filter::number)
        .transpose()
        .ok()?;
    let (mut spec, (min_x, max_x), total) =
        xrun::own_place(t, i64::from(at), read_val.is_some(), any_only)?;
    if any_only && max_x {
        return None;
    }
    if !others.iter().enumerate().all(|(i, o)| xrun::one(o, i)) {
        return None;
    }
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
    let totals = total
        .into_iter()
        .map(|(prop, cap)| TargetTotal {
            start: at,
            places: 1,
            prop,
            cap,
        })
        .collect();
    let read = read_val.map(|max| TargetRead {
        start: at,
        places: 1,
        max,
    });
    Some(ModeSpread {
        ann,
        body,
        places,
        opps: vec![None; usize::from(at) + 1],
        distinct: Vec::new(),
        word: Some(word),
        totals,
        read,
        cut: false,
    })
}
