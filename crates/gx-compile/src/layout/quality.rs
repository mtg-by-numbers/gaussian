//! The filter of a target that is a player of some quality (CR 115.1, 601.2c): "another target
//! player", "target player who controls more creatures than they do".
//!
//! | IR | Filter |
//! |---|---|
//! | `Not(SameObject(Target(k)))` | `TARGET_REF NE k`, as for an object |
//! | `Player(quality)` | one `SEAT_QUALITY` atom; a count's own filter stands beside it |
//!
//! Two counts in one filter refuse: it holds one.

use gx_ir::filter::{Filter, ObjRef, PlayerRef};
use gx_ir::flow::Measure;
use gx_ir::players::{Quality, Than};
use gx_prog::filter::{self as pf, Atom, atom, atom::seat_quality as q, cmp};

use crate::filter::{Site, Subtypes, cmp_code, compile_with, fills};
use crate::layout::Refusal;

/// Compiles the filter `f` of a target that is a player.
pub(super) fn filter(f: &Filter, site: Site, st: &Subtypes) -> Result<pf::Filter, Refusal> {
    let parts = match f {
        Filter::AllOf(v) => v.as_slice(),
        one => std::slice::from_ref(one),
    };
    let refuse = || Refusal::from("compile:player target filter");
    let mut out = pf::Filter::ANY;
    let mut atoms = Vec::new();
    for p in parts {
        let mut add = |kind, cmp, value| {
            atoms.push(Atom {
                kind,
                cmp,
                value,
                clauses: 0xff,
            })
        };
        match p {
            Filter::Not(x) => match **x {
                Filter::SameObject(ObjRef::Target(k)) if usize::from(k) < pf::MAX_TARGET_REFS => {
                    add(atom::TARGET_REF, cmp::NE, i16::from(k))
                }
                _ => return Err(refuse()),
            },
            Filter::Player(x) => match &**x {
                Quality::Not(PlayerRef::OwnerOf(ObjRef::Source)) => {
                    add(atom::SEAT_QUALITY, cmp::EQ, q::NOT_OWNER)
                }
                Quality::Not(p) => add(atom::SEAT_QUALITY, cmp::EQ, q::NOT | other(*p)?),
                Quality::Than(x) => {
                    let value;
                    (value, out) = than(x, out, site, st)?;
                    add(atom::SEAT_QUALITY, cmp_code(x.cmp), value)
                }
                Quality::Active => add(atom::SEAT_QUALITY, cmp::EQ, q::ACTIVE),
                Quality::Attacked => add(atom::SEAT_QUALITY, cmp::EQ, q::ATTACKED),
                Quality::LostLife => add(atom::SEAT_QUALITY, cmp::EQ, q::LOST_LIFE),
                Quality::DamagedBySource(false) => add(atom::SEAT_QUALITY, cmp::EQ, q::DAMAGED),
                Quality::DamagedBySource(true) => {
                    add(atom::SEAT_QUALITY, cmp::EQ, q::COMBAT_DAMAGED)
                }
            },
            _ => return Err(refuse()),
        }
    }
    for a in atoms {
        *(out.atoms.get_mut(usize::from(out.atoms_n))).ok_or_else(refuse)? = a;
        out.atoms_n += 1;
    }
    Ok(out.with_reads())
}

/// A comparison with another player: its `value`, and `out` with what it counts by, unless that is
/// life. One target counts by one filter.
fn than(
    x: &Than,
    out: pf::Filter,
    site: Site,
    st: &Subtypes,
) -> Result<(i16, pf::Filter), Refusal> {
    let (what, counted) = match &x.by {
        Measure::Life => (q::LIFE, out),
        Measure::Count(_) if !out.is_any() => return Err("compile:player target filter".into()),
        Measure::Count(f) => (q::COUNT, compile_with(f, site, st, fills::TARGET)?),
    };
    let once = if x.announced { q::ANNOUNCED } else { 0 };
    let value = what | other(x.other)? | once | q::with_lead(x.lead);
    Ok((value, counted))
}

/// The other player of a quality: the controller, or the one the event names (CR 603.2).
fn other(p: PlayerRef) -> Result<i16, Refusal> {
    match p {
        PlayerRef::You => Ok(0),
        PlayerRef::EventSubject => Ok(q::EVENT),
        _ => Err("compile:player target of another player".into()),
    }
}
