//! `gx-front::lower::modeword`: the words of one mode of a modal spell, spread as
//! an ability's are by the "up to" lane (`lanes::m1_t4`; CR 700.2c, 601.2c, 107.3a).

use super::lanes::m1_t4::{
    Allow, MAX_TARGETS, Var, field_mut, fixed_places, rewrite, spread_specs, var_of,
};
use crate::json::Value;
use gx_ir::effect::TargetCount;

/// Spread announcement, body, up-to places, fixed distinctness ranges and the
/// variable word of a mode (its places counted from the mode's own first target).
pub type ModeSpread = (
    Value,
    Value,
    Vec<Option<u8>>,
    Vec<(u8, u8)>,
    Option<TargetCount>,
);

/// How many targets the words of mode announcement `ann` spread to, a variable
/// word not counted (it takes what the modes leave of eight).
pub fn mode_places(ann: &Value) -> usize {
    let Some(specs) = ann.get("targets").and_then(Value::arr) else {
        return 0;
    };
    let allow = Allow {
        per_player: false,
        fixed: true,
        var: true,
        any_only: false,
    };
    (0..specs.len())
        .filter(|&s| var_of(&specs[s], allow).is_none())
        .map(|s| fixed_places(specs, s, allow))
        .sum()
}

/// Whether mode announcement `ann` has an "X target" or "up to X target" word.
pub fn mode_has_word(ann: &Value) -> bool {
    let allow = Allow {
        per_player: false,
        fixed: true,
        var: true,
        any_only: false,
    };
    ann.get("targets").and_then(Value::arr).is_some_and(|ts| {
        ts.iter()
            .any(|t| var_of(t, allow).is_some_and(|v| v != Var::Any))
    })
}

/// One mode of a modal spell (CR 700.2c) with "up to" words: its announcement
/// and body (each a mode option's member) with the words spread as for an
/// ability (module table), and each spread target's place. `room` is how many
/// targets the mode may have in all (the modes' share of eight): a spell's mode
/// may carry one "X target" or "up to X target" word, which takes what its
/// other targets leave (`None`: no variable word is lowered). `None`: the mode
/// has no word this lane lowers, so the family lowers it as it is.
pub fn spread_mode(ann: &Value, body: &Value, room: Option<usize>) -> Option<ModeSpread> {
    let specs = ann.get("targets")?.arr()?;
    let allow = Allow {
        per_player: false,
        fixed: true,
        var: room.is_some(),
        any_only: false,
    };
    let spread = spread_specs(specs, allow, room.unwrap_or(MAX_TARGETS))?;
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
    Some((ann, body, spread.places, spread.distinct, word))
}
