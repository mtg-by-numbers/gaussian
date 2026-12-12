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
use gx_prog::filter::prop;
use gx_prog::spell::{Cond, cond};

/// The zone code + 1 the fact holds for `z`, 0 for any zone.
fn want(z: Option<Zone>) -> i16 {
    // The wrong compile (`CastFromAnyZone`) tests "was cast" for every zone.
    if crate::toggle::on("cast-from-any-zone") {
        return 0;
    }
    z.map_or(0, |z| zone_code(z) as i16 + 1)
}

/// The trigger row's test (CR 603.4): `cond::CAST_FROM`.
pub(in crate::routine) fn row(z: Option<Zone>) -> Cond {
    Cond {
        kind: cond::CAST_FROM,
        value: want(z),
        ..Cond::NONE
    }
}

/// The trigger row's test of the event's spell (CR 601.2a, 603.2):
/// `cond::EVENT_CAST_FROM`, the zone the `CastCommitted` event carries. It is a
/// condition of the event, asked as the spell is cast and not again.
pub(in crate::routine) fn event_row(z: Zone) -> Cond {
    Cond {
        kind: cond::EVENT_CAST_FROM,
        value: zone_code(z) as i16 + 1,
        ..Cond::NONE
    }
}

/// The resolution re-test (CR 603.4): 1 when the source's spell was cast (from
/// `z`), else 0.
pub(in crate::routine) fn test(z: Option<Zone>, t: &mut Text<'_>) -> Result<String, Refusal> {
    let d = t.reg()?;
    t.lines
        .push(format!("GET r{d}, ctx.self, #{}", prop::CAST_FROM));
    match want(z) {
        0 => t.lines.push(format!("NE r{d}, r{d}, #0")),
        n => t.lines.push(format!("EQ r{d}, r{d}, #{n}")),
    }
    Ok(format!("r{d}"))
}
