//! `gx-front::lower::lanes::m1_r7`: the M1R-7 lane's lowering, an activated
//! ability's "activate only if you control N or more <permanents> with the
//! same name" (CR 602.5b, 201.2) onto [`ActCond::SharedName`].
//!
//! The release writes it as a `Compare` of a `LargestSharedGroup` over a zone
//! of permanents, by their `Names`, with a constant (`GreaterOrEqual`). The
//! counted filter follows the same rules as a `Controls` condition (the
//! controller and "permanent" leaves are the engine leg's own; only a card
//! type, a subtype or a fixed power remain), and any property other than
//! `Names` refuses `shape:activation limits`. [`super::m1_t2`] hands the
//! shape over from its `Compare` reading; this lane sets no hook of its own.
//! Its [`KINDS`] name the two kinds of that shape, so the census's kind walk
//! does not refuse a face for them; every other reader of an
//! `Expr::LargestSharedGroup` still refuses it by name.

use super::super::filter::{filter, scope};
use super::Hooks;
use super::m1_t2::{counted, field};
use crate::json::Value;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::ActCond;
use gx_ir::filter::Zone;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["Expr::LargestSharedGroup", "DistinctProperty::Names"];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks::NONE;

/// The condition of a `LargestSharedGroup` `left` (the node, `n` the
/// constant it is compared with): `n` permanents of the zone's filter that
/// share one name (CR 201.2).
pub(super) fn shared_name(left: &Value, n: u8) -> Result<ActCond, Refusal> {
    let x = args(left);
    let prop = field(x, "property");
    if prop.str().or_else(|| kind(prop)) != Some("Names") {
        return Err(shape("activation limits"));
    }
    let set = field(x, "objects");
    if kind(set) != Some("Zone") {
        return Err(shape("activation limits"));
    }
    let za = args(set);
    if kind(za) != Some("Permanent")
        || !matches!(scope(field(za, "scope"))?, (Zone::Battlefield, None))
    {
        return Err(shape("activation limits"));
    }
    let f = filter(field(za, "filter"))?;
    Ok(ActCond::SharedName {
        n,
        filter: counted(f)?,
    })
}
