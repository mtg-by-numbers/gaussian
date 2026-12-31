//! `gx-compile::routine::flow::row::cast`: [`Cond::SourceCast`](gx_ir::flow::Cond::SourceCast),
//! "if you cast it (from your hand)" (CR 601.2a, 603.4).
//!
//! The trigger row tests `cond::CAST_FROM` when the event occurs ([`row`]):
//! the source's `facts` word names the zone its spell was cast from + 1,
//! carried to the permanent it became (0 for a copy or an object put onto the
//! battlefield, CR 707.10, 400.7). The resolution re-test ([`test`]) reads the
//! same word through `GET #CAST_FROM`, held for a source that has left (CR 608.2h).

use crate::filter::{Refusal, zone_code};
use crate::routine::Text;
use gx_ir::filter::Zone;
use gx_ir::flow::Cond as IrCond;
use gx_prog::filter::{cmp, prop};
use gx_prog::spell::{Cond, cond};

/// The zone code + 1 the fact holds for `z`, 0 for any zone.
fn want(z: Option<Zone>) -> i16 {
    // The wrong compile (`CastFromAnyZone`) tests "was cast" for every zone.
    if crate::toggle::on("cast-from-any-zone") {
        return 0;
    }
    z.map_or(0, |z| zone_code(z) as i16 + 1)
}

/// The trigger row's test (CR 603.4): `cond::CAST_FROM`, negated for "if you didn't".
pub(in crate::routine) fn row(z: Option<Zone>, by_you: bool, negated: bool) -> Cond {
    // Wrong compile (scenario mutant): "if you didn't" is read as "if you did".
    let negated = negated && !crate::toggle::on("not-cast-from-is-cast-from");
    let mut value = want(z);
    if by_you {
        value |= cond::CAST_FROM_BY_YOU;
    }
    Cond {
        kind: cond::CAST_FROM,
        cmp: if negated { cmp::NE } else { cmp::EQ },
        value,
        ..Cond::NONE
    }
}

/// The trigger row's test of the event's spell (CR 601.2a, 603.2, 108.3):
/// `cond::EVENT_CAST_FROM`, the zone the `CastCommitted` event carries, with
/// optional caster-ownership check (`EVENT_CAST_CASTER_OWNS`) and negation
/// (`cmp::NE`). Asked as the spell is cast and not again.
fn event_row(z: Zone, caster_owns: bool, negated: bool) -> Cond {
    let mut value = zone_code(z) as i16 + 1;
    if caster_owns {
        value |= cond::EVENT_CAST_CASTER_OWNS;
    }
    Cond {
        kind: cond::EVENT_CAST_FROM,
        cmp: if negated { cmp::NE } else { cmp::EQ },
        value,
        ..Cond::NONE
    }
}

/// Compiles `SpellCastFrom`, `SpellCastFromCaster`, or `Not(...)` of either
/// inside `Cond::OnEvent` into `cond::EVENT_CAST_FROM` (CR 601.2a, 603.2).
pub(in crate::routine) fn event_row_of(k: &IrCond) -> Option<Cond> {
    match k {
        IrCond::SpellCastFrom(z) => Some(event_row(*z, false, false)),
        IrCond::SpellCastFromCaster(z) => Some(event_row(*z, true, false)),
        IrCond::Not(inner) => match &**inner {
            IrCond::SpellCastFrom(z) => Some(event_row(*z, false, true)),
            IrCond::SpellCastFromCaster(z) => Some(event_row(*z, true, true)),
            _ => None,
        },
        _ => None,
    }
}

/// The first line of a spell or activated ability that asks how its own object was cast after it
/// moved that object: `GET rK, ctx.self, #CAST_FROM`, held for the whole body (CR 608.2h: the
/// facts of the cast as the object last had them, and no instruction changes them). A triggered
/// ability needs none: it holds its source's last-known row.
pub(in crate::routine) fn prologue(
    b: &gx_ir::effect::Body,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // The wrong compile (`CastForgottenAsItMoves`) reads the object that is gone.
    if t.trigger
        || !crate::routine::targets::asks_cast_after_move(b)
        || crate::toggle::on("cast-forgotten-as-it-moves")
    {
        return Ok(());
    }
    let r = t.reg()?;
    t.lines
        .push(format!("GET r{r}, ctx.self, #{}", prop::CAST_FROM));
    t.cast_from = Some(r);
    Ok(())
}

/// The resolution re-test (CR 603.4): 1 when the source's spell was cast (from
/// `z`, and by its controller when `by_you`), else 0.
pub(in crate::routine) fn test(
    z: Option<Zone>,
    by_you: bool,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let d = t.reg()?;
    let from = if !by_you && let Some(r) = t.cast_from {
        r
    } else {
        let p = u16::from(prop::CAST_FROM) | (u16::from(by_you) << 8);
        t.lines.push(format!("GET r{d}, ctx.self, #{p}"));
        d
    };
    match want(z) {
        0 => t.lines.push(format!("NE r{d}, r{from}, #0")),
        n => t.lines.push(format!("EQ r{d}, r{from}, #{n}")),
    }
    Ok(format!("r{d}"))
}
