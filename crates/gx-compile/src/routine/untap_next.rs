//! `gx-compile::routine::untap_next`: "doesn't untap during its controller's
//! next untap step" and "during your next untap step" (CR 502.3, 611.2a, 109.5).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Effect::SkipNextUntap(One(o))`, `o` the source or a target | `DESIGNATE o, #OBJ_SKIP_UNTAP, #0` | 502.3, 611.2a |
//! | `Effect::SkipYourNextUntap(One(o))` | `DESIGNATE o, #OBJ_SKIP_YOUR_UNTAP, ctx.controller` | 109.5, 502.3 |
//! | either one `EventGroup`, in a trigger body | the same op with the event's object, by `evmember::each` | 603.2, 608.2h |
//! | `Effect::SkipNextUntap` of a `Zone` set ("each attacking creature") or of the group an earlier effect acted on (`Affected`) | the first op in a loop over the set | 611.2c, 608.2c |
//! | `Effect::SkipNextUntapLive` or `SkipSeatsNextUntap` of the permanents of some card types that one player controls | `DESIGNATE player, #DESIGNATE_UNTAP_SKIP, #types` | 502.3, 611.2c |
//! | `Effect::SkipSeatsNextUntap` of every player's | the same with bit 15 of `types` | 502.3, 611.2c |
//! | any other set read in the step | refused `engine:untap next live set` | 611.2c |
//! | any other set | refused `engine:untap next set` | |
//!
//! The engine keeps a one-shot controller-following "skip untapping it" bit on
//! the permanent (`gx-core::exec::status`, stored as `SKIP_UNTAP_BIT` in
//! `EXERT_LINK`): whichever player controls the permanent at their next untap
//! step leaves it tapped and consumes the bit (CR 502.3, 611.2a). "Your" is
//! the ability's controller instead: that seat's bit of the same record, used
//! up by that seat's next untap step whoever controls the permanent. A gone or
//! phased-out object is left unmarked (CR 608.2b, 702.26b).

use super::{Compiled, Refusal, Text, resolve_obj};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, Relation, Zone};

/// The `DESIGNATE` object id of the controller-following "skip the next untap"
/// mark: `gx-core::control::combat::require::OBJ_SKIP_UNTAP` (CR 502.3,
/// 611.2a), held equal by `gx-scenario`'s `skip_untap_id_is_the_engine_one`
/// test.
pub const OBJ_SKIP_UNTAP: u8 = 17;

/// The `DESIGNATE` object id of the "skip your next untap" mark, its value the
/// player: `gx-core::control::combat::require::OBJ_SKIP_YOUR_UNTAP` (CR 109.5,
/// 502.3), held equal by the same test.
pub const OBJ_SKIP_YOUR_UNTAP: u8 = 24;

/// Compiles `Effect::SkipNextUntap(s)`, or with `your`
/// `Effect::SkipYourNextUntap(s)`.
pub(super) fn line(
    s: &ObjSet,
    your: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if *s == ObjSet::EventGroup {
        return super::evmember::each(c, t, |_, t, o| {
            mark(o, your, t);
            Ok(())
        });
    }
    // CR 611.2c, 608.2h: a set read once, as the effect resolves.
    if matches!(s, ObjSet::Zone { .. } | ObjSet::Affected(_)) && !your {
        let marked = !crate::toggle::on("untap-next-unmarked");
        return super::each_obj::each_obj_ops(s, (t.batched, false, false), t, c, |o, lines| {
            if marked {
                lines.push(format!("DESIGNATE {o}, #{OBJ_SKIP_UNTAP}, #0"));
            }
        });
    }
    let ObjSet::One(o @ (ObjRef::Source | ObjRef::Target(_))) = s else {
        return Err("engine:untap next set".into());
    };
    let o = resolve_obj(*o, t)?;
    mark(&o, your, t);
    Ok(())
}

/// The mark on the object of operand `o`.
fn mark(o: &str, your: bool, t: &mut Text<'_>) {
    // Scoped wrong compile (CR 502.3): the mark names no seat's untap step.
    if crate::toggle::on("untap-next-unmarked") {
        return;
    }
    // Scoped wrong compile (CR 109.5): "your" is read as "its controller's".
    t.lines.push(
        if your && !crate::toggle::on("your-untap-its-controllers") {
            format!("DESIGNATE {o}, #{OBJ_SKIP_YOUR_UNTAP}, ctx.controller")
        } else {
            format!("DESIGNATE {o}, #{OBJ_SKIP_UNTAP}, #0")
        },
    );
}

/// Compiles `Effect::SkipSeatsNextUntapSnapshot(who, s)` (CR 502.3, 611.2c):
/// marks each permanent in `s` as the effect resolves so it skips `who`'s next
/// untap step; permanents that arrive later or are blinked (CR 400.7) are not marked.
pub(super) fn snapshot_for(
    who: &PlayerRef,
    s: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let p = super::value::player(who, t)?;
    let marked = !crate::toggle::on("untap-next-unmarked");
    super::each_obj::each_obj_ops(s, (t.batched, false, false), t, c, |o, lines| {
        if marked {
            lines.push(format!("DESIGNATE {o}, #{OBJ_SKIP_YOUR_UNTAP}, {p}"));
        }
    })
}

/// Compiles "the permanents of `s` don't untap during that player's next untap step" (CR 502.3, 611.2a):
/// of `who`, or of the player who controls them. CR 611.2c: marking what is there now would miss what
/// comes later, so the types are kept for the player and read in that step.
pub(super) fn types(
    who: Option<&PlayerRef>,
    s: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // Scoped wrong compile (CR 611.2c): what is there now is marked, and nothing else.
    if crate::toggle::on("untap-skip-marks-now") {
        return line(s, false, c, t);
    }
    let refused = || "engine:untap next live set".to_owned();
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = s
    else {
        return Err(refused());
    };
    let (mut of, mut mask) = (None, 0u16);
    if !read(filter, &mut of, &mut mask) {
        return Err(refused());
    }
    let (Some(p), true) = (who.or(of.as_ref()), mask != 0) else {
        return Err(refused());
    };
    if of.is_some_and(|x| x != *p) {
        return Err(refused());
    }
    // Scoped wrong compile (CR 502.3): only the player's own permanents stay tapped.
    let every = of.is_none() && !crate::toggle::on("untap-skip-own-only");
    let v = mask | if every { 0x8000 } else { 0 };
    let p = super::value::player(p, t)?;
    let id = gx_prog::enter::DESIGNATE_UNTAP_SKIP;
    t.lines.push(format!("DESIGNATE {p}, #{id}, #{v}"));
    Ok(())
}

/// Reads "permanents of these card types that this player controls" into `of` and `mask`; false for a
/// filter that says more.
fn read(f: &Filter, of: &mut Option<PlayerRef>, mask: &mut u16) -> bool {
    match f {
        Filter::Permanent => true,
        Filter::AllOf(v) => v.iter().all(|f| read(f, of, mask)),
        Filter::Controller(Relation::You) if of.is_none() => {
            *of = Some(PlayerRef::You);
            true
        }
        Filter::Controller(Relation::TargetPlayer(k)) if of.is_none() => {
            *of = Some(PlayerRef::Target(*k));
            true
        }
        Filter::Controller(Relation::Bound(k)) if of.is_none() => {
            *of = Some(PlayerRef::Bound(*k));
            true
        }
        f if *mask == 0 => {
            *mask = card_types(f).unwrap_or(0);
            *mask != 0
        }
        _ => false,
    }
}

/// The mask of the card types that `f` asks for one of (CR 205.2a), if it asks nothing else.
fn card_types(f: &Filter) -> Option<u16> {
    match f {
        Filter::Type(t) => Some(1 << crate::filter::type_bit(*t)),
        Filter::AnyOf(v) => v.iter().try_fold(0, |m, f| Some(m | card_types(f)?)),
        _ => None,
    }
}
