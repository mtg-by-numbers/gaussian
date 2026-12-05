//! `gx-compile::routine::library`: library instructions (CR 701.23, 701.24, 400.6) as routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Search { max, exact, filter }` | `LOAD rK, #max \| min << 8`; `SEARCH rK, #filter, ctx.controller` | 701.23 |
//! | `Shuffle(players)` | `SHUFFLE p` per player | 701.24a |
//! | `Put { Selected, Battlefield, tapped }` | `BATCH_OPEN`; `FOR_EACH_IN r, s0, #end`; `PUT_ONTO_BATTLEFIELD r, ctx.controller, #tapped`; `NEXT`; `BATCH_CLOSE` | 400.6, 614.1d |
//! | `Put { Selected, Hand \| Graveyard }` | `MOVE_SET s0, #zone, #0` | 400.6 |
//! | `Scry(You, n)` | `SCRY ctx.controller, #n, ctx.controller`; `SET_OP s0, s0, #0` | 701.22 |
//! | `Surveil(You, n)` | `SURVEIL ctx.controller, #n`; `SET_OP s0, s0, #0` | 701.25 |
//! | `LookTake`, `RevealUntil`, `RevealFound` | [`look`]'s | 701.20, 401.4 |
//! | `Hideaway` | [`hidden`]'s (brief M1T-10) | 702.75a |
//!
//! `SEARCH`'s counts ride in its result register (`max | min << 8`, loaded
//! just before): the filter operand is a constant offset and the op has no
//! third value slot. `min` is `max` for an exact search with no stated
//! quality (CR 701.23d), else 0: a search for a quality may find fewer (CR
//! 701.23b). The found cards land in set register `s0`. A body holds one
//! search (`engine:two searches`); a `Put` before any search refuses
//! `compile:selected without search`; a search in a mana ability refuses
//! `engine:search in a mana ability` (a mana ability resolves in its
//! activation, where no choice is posed).
//!
//! `SCRY` and `SURVEIL` answer in set register `s0` (the cards picked, then
//! each position of an order), so the routine asks for one set register
//! through the `SET_OP s0, s0, #0` that clears it after the op. They take
//! a constant amount of 0 to 6 for you (`engine:scry amount`), and never
//! follow a search in the same body (`engine:scry after search`: they would
//! overwrite the found cards in `s0`).

pub(in crate::routine) mod look;

use super::{Compiled, Text, each_obj, each_seat, filter_ref_regs, hidden, player};
use crate::filter::Refusal;
use gx_ir::effect::{Destination, Target};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::value::Value;

/// Whether `f` guarantees that every matching object is owned by `You`.
fn filter_owner_you(f: &Filter) -> bool {
    match f {
        Filter::Owner(Relation::You) => true,
        Filter::AllOf(parts) => parts.iter().any(filter_owner_you),
        _ => false,
    }
}

/// Whether `controller` is guaranteed to equal each moved object's owner
/// (CR 400.3; `gx-core::exec::library` only supports owner-controlled
/// `PUT_ONTO_BATTLEFIELD`).
fn owner_matches_controller(set: &ObjSet, controller: &PlayerRef, targets: &[Target]) -> bool {
    match (set, controller) {
        (ObjSet::One(a), PlayerRef::OwnerOf(b)) => a == b,
        (ObjSet::One(ObjRef::Target(i)), PlayerRef::You) => targets
            .get(usize::from(*i))
            .is_some_and(|tg| filter_owner_you(&tg.filter)),
        (
            ObjSet::Zone {
                zone: Zone::Hand | Zone::Graveyard | Zone::Library,
                players: Some(PlayerSet::One(p)),
                ..
            },
            c,
        ) => p == c,
        (ObjSet::Zone { filter, .. }, PlayerRef::You) => filter_owner_you(filter),
        _ => false,
    }
}

/// Whether the routine so far holds a search: a `SEARCH` that is not a
/// look's choice (`look`).
pub(in crate::routine) fn searched(t: &Text<'_>) -> bool {
    t.lines.iter().any(|l| l.starts_with("SEARCH ")) && !look::looked(t)
}

/// Compiles a library instruction `x` into `t`.
pub(super) fn line(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match x {
        Library::Search {
            searcher,
            owner,
            filter,
            max,
            exact,
            into,
        } => {
            if *owner != PlayerRef::You {
                return Err("engine:search another library".into());
            }
            if *into != 0 {
                return Err("engine:search result".into());
            }
            if look::looked(t) {
                return Err("engine:two library sets".into());
            }
            if searched(t) {
                return Err("engine:two searches".into());
            }
            if !c.adds.is_empty() {
                return Err("engine:search in a mana ability".into());
            }
            let min = if *exact && *filter == Filter::Any {
                *max
            } else {
                0
            };
            let f = filter_ref_regs(c, filter, t)?;
            let who = player(searcher, t)?;
            let k = t.reg()?;
            c.library = true;
            t.lines.push(format!(
                "LOAD r{k}, #{}",
                u16::from(*max) | u16::from(min) << 8
            ));
            t.lines.push(format!("SEARCH r{k}, {f}, {who}"));
        }
        Library::Shuffle(p) => {
            c.library = true;
            each_seat(p, true, t, |s| format!("SHUFFLE {s}"))?;
        }
        Library::Put {
            from: Chosen::Selected(0),
            to,
            tapped,
            controller,
        } => {
            if !searched(t) {
                return Err("compile:selected without search".into());
            }
            c.library = true;
            let who = match to {
                Dest::Battlefield => player(controller, t)?,
                Dest::Zone(_) => String::new(),
            };
            put_found(*to, *tapped, &who, None, t)?;
        }
        Library::Put {
            from: Chosen::Set(set),
            to: Dest::Battlefield,
            tapped,
            controller,
        } => {
            if !owner_matches_controller(set, controller, t.targets) {
                return Err("engine:put under another controller".into());
            }
            let who = player(controller, t)?;
            let tap = u8::from(*tapped);
            c.library = true;
            each_obj(set, t.batched, true, t, c, |o| {
                format!("PUT_ONTO_BATTLEFIELD {o}, {who}, #{tap}")
            })?;
        }
        Library::Put { .. } => return Err("engine:put of a set".into()),
        Library::Scry(who, n) => look(who, n, "SCRY", c, t)?,
        Library::Surveil(who, n) => look(who, n, "SURVEIL", c, t)?,
        Library::LookTake { .. } => look::take(x, c, t)?,
        Library::RevealUntil { .. } => look::until(x, c, t)?,
        Library::RevealFound(into) => look::found(*into, c, t)?,
        Library::Hideaway { n, link } => hidden::hideaway(*n, *link, c, t)?,
        // M1P-0b (seam M1P): the impulse, look and reveal lanes build these.
        Library::ExilePlayable {
            player,
            n,
            choose_one,
            until,
        } => super::m1p::impulse::line(player, n, *choose_one, *until, c, t)?,
        Library::LookArrange { .. } | Library::RevealArrange { .. } => {
            super::m1p::look::arrange(x, c, t)?;
        }
        Library::PutFoundOnTop(n) => super::m1p::look::found_on_top(*n, c, t)?,
        Library::RevealUntilRest { .. } => super::m1p::reveal::until_rest(x, c, t)?,
    }
    Ok(())
}

/// The found cards of set register `s0` to `to` (CR 400.6): onto the
/// battlefield (`tapped`, CR 614.1d) under `who`'s control, one batch, the
/// loop in register `r` (a new one when `None`); or to your hand or
/// graveyard by one `MOVE_SET`.
pub(in crate::routine) fn put_found(
    to: Dest,
    tapped: bool,
    who: &str,
    r: Option<u8>,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    match to {
        Dest::Battlefield => {
            let r = match r {
                Some(r) => r,
                None => t.reg()?,
            };
            t.lines.push("BATCH_OPEN".into());
            let head = t.pc();
            t.lines.push(String::new());
            t.lines.push(format!(
                "PUT_ONTO_BATTLEFIELD r{r}, {who}, #{}",
                u8::from(tapped)
            ));
            t.lines.push(format!("NEXT #{head}"));
            let end = t.pc();
            t.lines.push("BATCH_CLOSE".into());
            if let Some(l) = t.lines.get_mut(head) {
                *l = format!("FOR_EACH_IN r{r}, s0, #{end}");
            }
        }
        Dest::Zone(Destination::Hand) => t.lines.push("MOVE_SET s0, #1, #0".into()),
        Dest::Zone(Destination::Graveyard) => t.lines.push("MOVE_SET s0, #3, #0".into()),
        Dest::Zone(_) => return Err("engine:put zone".into()),
    }
    Ok(())
}

/// The most cards one scry or surveil looks at (`gx-core::exec::library`).
const LOOK_MAX: i32 = 6;

/// Compiles a `SCRY` or `SURVEIL` of `n` for `who` (CR 701.22, 701.25).
fn look(
    who: &PlayerRef,
    n: &Value,
    op: &str,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let name = op.to_lowercase();
    let Value::Fixed(k) = n else {
        return Err(format!("engine:{name} amount"));
    };
    if !(0..=LOOK_MAX).contains(k) || *who != PlayerRef::You {
        return Err(format!("engine:{name} amount"));
    }
    if !c.adds.is_empty() {
        return Err(format!("engine:{name} in a mana ability"));
    }
    if searched(t) {
        return Err(format!("engine:{name} after search"));
    }
    if look::looked(t) {
        return Err("engine:two library sets".into());
    }
    c.library = true;
    t.lines.push(if op == "SCRY" {
        format!("SCRY ctx.controller, #{k}, ctx.controller")
    } else {
        format!("SURVEIL ctx.controller, #{k}")
    });
    t.lines.push("SET_OP s0, s0, #0".into());
    Ok(())
}
