//! `gx-compile::layout::upto`: the targets of an "up to N target ..." word
//! (CR 115.1, 601.2c) as the row's up-to mask (`Program::up_to_targets`).
//!
//! The front lowers the word as N specs, each `TargetKind::UpTo(base, k)` at
//! its place `k` in the word, every later place filtered to differ from the
//! earlier ones. A spec compiles as its plain base; the row keeps the mask:
//! bit `i` (low byte) when target `i` may be left unchosen, bit `8 + i` when
//! target `i` continues the word of target `i - 1`, so leaving one unchosen
//! leaves the rest of its word unchosen.
//!
//! Cost: one pass over a body's targets at compile time; nothing at run time
//! for a row whose mask is 0.

use gx_ir::effect::{Target, TargetBase, TargetKind};

/// The plain kind of `k`: an up-to target's base, any other kind as it is.
pub(super) fn plain(k: TargetKind) -> TargetKind {
    match k {
        TargetKind::UpTo(TargetBase::Player, _) => TargetKind::Player,
        TargetKind::UpTo(TargetBase::Object(z), _) => TargetKind::Object(z),
        TargetKind::UpTo(TargetBase::Any, _) => TargetKind::Any,
        k => k,
    }
}

/// The up-to mask of target list `ts` (at most 8 targets; see the module).
pub fn mask(ts: &[Target]) -> u16 {
    let mut m = 0u16;
    for (i, t) in ts.iter().enumerate().take(8) {
        if let TargetKind::UpTo(_, k) = t.kind {
            m |= 1 << i;
            if k > 0 {
                m |= 1 << (8 + i);
            }
        }
    }
    m
}

/// Whether `v` is the greatest power among the creatures its caster controls
/// (CR 208.1): the one amount a divided word reads as the spell is cast.
fn max_power_yours(v: &gx_ir::value::Value) -> bool {
    use gx_ir::arith::Expr;
    use gx_ir::filter::{CardType, Filter, ObjSet, Prop, Relation, Zone};
    let gx_ir::value::Value::Expr(e) = v else {
        return false;
    };
    let Expr::Most(
        Prop::Power,
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        },
    ) = &**e
    else {
        return false;
    };
    let mine = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ]);
    *filter == mine.clone() || *filter == Filter::AllOf(vec![Filter::Permanent, mine])
}

/// The amount `b` divides among its targets at 601.2d (CR 601.2d): the
/// constant total of its divided word, at least one to each of its targets;
/// 0 for a body with none. A share read with no division, a total that is
/// not constant, or one smaller than the targets, refuses.
pub(super) fn divide(b: &gx_ir::effect::Body) -> Result<u16, crate::filter::Refusal> {
    use gx_ir::effect::TargetForm;
    use gx_ir::value::Value;
    let total = match &b.divided {
        None if crate::routine::targets::share_mask(&b.effects) == 0 => return Ok(0),
        None => return Err("compile:share without division".into()),
        // CR 601.2d: a total read as the spell is cast; the engine caps the
        // targets at it, so no target count is checked here.
        Some(TargetForm::Divided { up_to, total, .. })
            if up_to == total && max_power_yours(total) =>
        {
            return Ok(gx_prog::spell::DIVIDE_MAX_POWER);
        }
        Some(TargetForm::Divided {
            total: Value::Fixed(n),
            ..
        }) => u16::try_from(*n).ok(),
        Some(_) => None,
    };
    total
        .filter(|&n| n >= 1 && usize::from(n) >= b.targets.len())
        .ok_or_else(|| "compile:divided total".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_ir::arith::Expr;
    use gx_ir::effect::{Body, Players, TargetForm};
    use gx_ir::filter::{CardType, Filter, ObjSet, Prop, Relation, Zone};
    use gx_ir::value::Value;

    fn most_power(f: Filter) -> Value {
        Value::Expr(Box::new(Expr::Most(
            Prop::Power,
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: f,
            },
        )))
    }

    fn body(total: Value) -> Body {
        let t = Target {
            kind: TargetKind::Any,
            filter: Filter::Any,
            players: Players::All,
        };
        Body {
            targets: vec![t.clone(); 4],
            effects: vec![],
            divided: Some(TargetForm::Divided {
                spec: t,
                up_to: total.clone(),
                total,
            }),
            ..Default::default()
        }
    }

    /// CR 601.2d: the greatest power among the caster's creatures is a total
    /// read as the spell is cast, whatever the number of its targets; any
    /// other read total refuses.
    #[test]
    fn a_total_read_at_cast_is_kept_for_the_engine() {
        let mine = Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
        ]);
        let b = body(most_power(mine));
        assert_eq!(divide(&b), Ok(gx_prog::spell::DIVIDE_MAX_POWER));
        let theirs = Filter::Controller(Relation::Opponent);
        assert!(divide(&body(most_power(theirs))).is_err());
    }
}
