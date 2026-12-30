//! What `end_superseded` reads of the other effects on the board before it
//! lets a repeated record replace its older twin (CR 613.7, 613.8c; 06
//! "Layers").
//!
//! Two records of one effect apply in order: the older one, then whatever was
//! stamped after it (a record, or a static whose source came in later), then
//! the newer one. One record applies at the newer place only. The two agree
//! when nothing in a layer the record writes sits between them and nothing
//! older reads what the record adds (a dependency, CR 613.8a, moves the
//! reader after the writer; 613.8c puts it between the two). So the older
//! record stays when another live effect has a part in one of the record's
//! layers and either is newer than the older record or has a scope that may
//! read a characteristic (a filter that is not the source alone).
//!
//! Known gap: a static that is off now (its ability lost, its source in a
//! zone it does not work in, a control change) and comes back later with its
//! older timestamp is not seen here; the replacement is then one a later
//! layer walk could have ordered another way.

use gx_state::event::EmitStore;
use gx_state::event::emit::ce_scope;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::CeRecord;
use gx_state::zone;
use gx_view::ce::part::{Op, Part, Program, layer};

/// Whether an effect of duration `dur_kind` that lasts for as long as `scope` has a counter of kind `id`
/// finds one now: the counter may never have been put on it (CR 611.2b, 614.17). True for any other
/// duration.
pub(super) fn has_counter<G: EmitStore + ?Sized>(
    g: &mut G,
    dur_kind: u8,
    (scope, id): (u32, u8),
) -> bool {
    dur_kind != gx_state::event::emit::dur::WHILE_COUNTER
        || crate::exec::live_existing(g, scope)
            .is_some_and(|si| crate::exec::counters::counters_on(g, si, id) != 0)
}

/// Whether an effect of duration `dur_kind` that lasts for as long as `scope` remains tapped
/// finds it tapped now on the battlefield (CR 611.2b). True for any other duration.
pub(super) fn affected_tapped<G: EmitStore + ?Sized>(g: &mut G, dur_kind: u8, scope: u32) -> bool {
    dur_kind != gx_state::event::emit::dur::WHILE_AFFECTED_TAPPED
        || crate::exec::live_existing(g, scope).is_some_and(|si| {
            g.regions()
                .slots
                .get(si)
                .is_some_and(|s| s.status & zone::status::TAPPED != 0)
        })
}

/// Duration `(dur_kind, until)` for a "for as long as" continuous effect on
/// its source (CR 611.2b); `None` when the source's status prevents the
/// duration from starting (gone from the battlefield, phased out, or already
/// untapped for `WHILE_TAPPED`).
///
/// `WHILE_COUNTER` needs one scoped object (`lone` is the counter id then):
/// its `until` is the id, and with no counter on the object ([`has_counter`]) the
/// effect never begins (CR 611.2b, 122.1).
pub(super) fn while_until(
    dur_kind: u8,
    (src, lone): (u32, Option<u8>),
    status: Option<u16>,
) -> Option<(u8, u32)> {
    use gx_state::event::emit::dur;
    if dur_kind == dur::WHILE_COUNTER {
        return lone.map(|id| (dur_kind, u32::from(id)));
    }
    if dur_kind == dur::WHILE_AFFECTED_TAPPED {
        return lone.map(|_| (dur_kind, 0));
    }
    let st = status?;
    // CR 702.26b, 702.26f: nothing sees a permanent that is phased out.
    if gx_prog::op::while_kind::of(dur_kind) != 0 && st & zone::status::PHASED_OUT != 0 {
        return None;
    }
    if dur::needs_tapped(dur_kind) && st & zone::status::TAPPED == 0 {
        if !gx_state::mutant::on("while-tapped-begins-untapped") {
            return None;
        }
        return Some((dur::INDEFINITE, src));
    }
    Some((dur_kind, src))
}

/// Whether duration `dur_kind` is a "for as long as" one of an object on the battlefield (CR 611.2b).
#[inline]
pub(super) const fn ends_by_state(dur_kind: u8) -> bool {
    use gx_state::event::emit::dur;
    matches!(
        dur_kind,
        dur::WHILE_ON_BATTLEFIELD
            | dur::WHILE_CONTROLLED
            | dur::WHILE_TAPPED
            | dur::WHILE_CONTROLLED_AND_TAPPED
            | dur::WHILE_COUNTER
            | dur::WHILE_AFFECTED_TAPPED
            | dur::WHILE_PHASED_IN
    )
}

/// Duration `(dur_kind, until)` for "until this card is cast from exile": the card in exile that the
/// source `src` became as its ability's cost was paid (CR 400.7j). A card that has left exile since can't be
/// cast from there as that object, so the effect has no end then (CR 611.2a). `None` for "while this card
/// stays in exile" of a card that is not there: the effect does not begin (CR 611.2b, 702.99c). Any
/// other duration `dur_kind` stays, with no object that ends it; "until the end of your next turn" has
/// the turn it is made in, and "until the next" step the code of that step (`step`).
pub(super) fn in_exile<G: EmitStore + ?Sized>(
    g: &mut G,
    dur_kind: u8,
    (src, step): (u32, u8),
) -> Option<(u8, u32)> {
    use gx_state::event::emit::dur;
    use gx_state::store::ObjRef;
    if !matches!(dur_kind, dur::UNTIL_CAST | dur::WHILE_IN_EXILE) {
        let until = match dur_kind {
            // CR 611.2a: the turn it is made in is not the next one.
            dur::END_OF_YOUR_NEXT_TURN => g.regions().turn_plan.turn_no,
            dur::UNTIL_STEP => u32::from(step),
            _ => 0,
        };
        return Some((dur_kind, until));
    }
    let r = g.regions();
    let o = ObjRef::from_u32(src);
    let now = ObjRef {
        slot: o.slot,
        incarnation: zone::next_incarnation(o.incarnation),
    };
    match gx_state::store::resolve(r.slots, now).and_then(|s| r.slots.get(usize::from(s))) {
        Some(s) if s.zone == zone::exile(r.n) => Some((dur_kind, now.to_u32())),
        _ if dur_kind == dur::WHILE_IN_EXILE => None,
        _ => Some((dur::INDEFINITE, 0)),
    }
}

/// Set register slot of `ADD_EFFECT`'s `a` operand (0 for a live scope, which
/// uses those bits for a resolving seat register instead).
pub(super) const fn set_reg(a: u16, live_scope: bool) -> usize {
    if live_scope {
        0
    } else {
        (a >> super::SET_SHIFT & 0xF) as usize
    }
}

/// Duration code of `ADD_EFFECT`'s `c` operand (`ce::dur::*`, CR 611.2a).
pub(super) fn dur_kind(kind: u16) -> Option<u8> {
    use gx_state::event::emit::dur;
    u8::try_from(kind).ok().filter(|d| {
        matches!(
            *d,
            dur::INDEFINITE
                | dur::END_OF_TURN
                | dur::END_OF_COMBAT
                | dur::UNTIL_YOUR_NEXT_TURN
                | dur::WHILE_ON_BATTLEFIELD
                | dur::WHILE_CONTROLLED
                | dur::WHILE_TAPPED
                | dur::WHILE_CONTROLLED_AND_TAPPED
                | dur::UNTIL_STEP
                | dur::WHILE_COUNTER
                | dur::WHILE_PHASED_IN
                | dur::UNTIL_CAST
                | dur::WHILE_IN_EXILE
                | dur::END_OF_YOUR_NEXT_TURN
                | dur::END_OF_COMBAT_OF
                | dur::UNTIL_PAID
                | dur::DURING_NEXT_TURN_OF
                | dur::DURING_ADDED_COMBAT
                | dur::WHILE_AFFECTED_TAPPED
                | dur::DURING_EXTRA_TURN
        )
    })
}

/// Resolves `ADD_EFFECT` registers: live dynamic scope registers when
/// `live_scope`, else the part's `from_regs` values.
pub(super) fn resolve_regs(
    first: &Part,
    (a, b, live_scope): (u16, gx_prog::op::Arg, bool),
    (seats, bad): (usize, super::super::ExecError),
    read: impl Fn(gx_prog::op::Arg) -> Result<Option<u32>, super::super::ExecError>,
    part_regs: impl FnOnce() -> Result<Option<[i16; 3]>, super::super::ExecError>,
) -> Result<Option<[i16; 3]>, super::super::ExecError> {
    // CR 508.1c: a live check about one player's creatures has the player among the part's registers.
    let own = first.from_regs && first.layer != layer::PLAYER;
    if live_scope && !own {
        live_scope_regs(first, (a, b), (seats, bad), read)
    } else {
        part_regs()
    }
}

/// The number or the name that the record of a player's ability keeps (`gx_prog::player_rule::kept`):
/// `None` for an object without a name or a value that wasn't found, so nothing is made. A number below
/// 0 is 0 (CR 107.1b); one that the register can't hold is the error `bad`, never a smaller one.
fn kept(
    first: &Part,
    bad: super::super::ExecError,
    read: &impl Fn(gx_prog::op::Arg) -> Result<Option<u32>, super::super::ExecError>,
) -> Result<Option<u16>, super::super::ExecError> {
    use gx_prog::player_rule::kept::{NAME, NUMBER, SECOND_NAME};
    let Some(v) = read(gx_prog::op::Arg::Reg(first.p as u8))? else {
        return Ok(None);
    };
    let [one, two] = gx_prog::table::name::each(v);
    let name = |id: u32| u16::try_from(id).ok().filter(|&id| id != 0);
    Ok(match first.t as u8 {
        NUMBER => {
            // Engine point (CR 107.1b): wrong, a number below 0 loses its sign.
            let n = if gx_state::mutant::on("kept-number-loses-its-sign") {
                (v as i32).unsigned_abs()
            } else {
                super::super::amount(v)
            };
            Some(u16::try_from(n).map_err(|_| bad)?)
        }
        NAME => name(one),
        SECOND_NAME => name(two),
        _ => None,
    })
}

/// Dynamic seat and excluded-object registers for a live rules-only effect
/// (`RULE_LIVE_SEAT` into `regs[2]`, `RULE_LIVE_EXCLUDE` into `regs[0..2]`;
/// CR 611.2c, 608.2b, 608.2d, 400.7). Returns `None` when a required target
/// register is dead or out of seat range, so no effect is added.
pub(super) fn live_scope_regs(
    first: &Part,
    (a, b): (u16, gx_prog::op::Arg),
    (seats, bad): (usize, super::super::ExecError),
    read: impl Fn(gx_prog::op::Arg) -> Result<Option<u32>, super::super::ExecError>,
) -> Result<Option<[i16; 3]>, super::super::ExecError> {
    use gx_view::chars::ch_flag::{RULE_LIVE_EXCLUDE, RULE_LIVE_SEAT};
    // CR 611.2a: the player who has the static ability is the operand.
    if first.layer == layer::PLAYER {
        let Some(seat) = read(b)?.filter(|&v| (v as usize) < seats) else {
            return Ok(None);
        };
        // CR 608.2h, 611.2d: what the ability asks about is found once, as the effect is made.
        let kept = match first.from_regs {
            true => kept(first, bad, &read)?,
            false => Some(0),
        };
        return Ok(kept.map(|v| [v as i16, 0, seat as i16]));
    }
    if first.op != Op::Rule {
        return Ok(Some([0; 3]));
    }
    let bits = first.arg as u16;
    let has_seat = bits & RULE_LIVE_SEAT != 0;
    let has_excl = bits & RULE_LIVE_EXCLUDE != 0;
    if !has_seat && !has_excl {
        return Ok(Some([0; 3]));
    }
    let mut regs = [0i16; 3];
    if has_excl {
        let Some(v) = read(b)? else {
            return Ok(None);
        };
        // Fits: split a 32-bit ObjRef across two 16-bit register cells.
        regs[0] = v as u16 as i16;
        regs[1] = (v >> 16) as u16 as i16;
    }
    if has_seat {
        let seat_arg = if has_excl {
            gx_prog::op::Arg::Reg((a >> super::SET_SHIFT & 0xF) as u8)
        } else {
            b
        };
        let Some(seat) = read(seat_arg)? else {
            return Ok(None);
        };
        if (seat as usize) >= seats {
            return Ok(None);
        }
        regs[2] = seat as i16;
    }
    Ok(Some(regs))
}

/// Whether `p` sets a characteristic state independently of prior identical
/// applications (CR 613.7, 613.8c), so a later identical record supersedes it.
pub(super) fn sets_state(p: &Part) -> bool {
    matches!(
        p.op,
        Op::AddTypes
            | Op::SetTypes
            | Op::RemoveTypes
            | Op::AddSubtypes
            | Op::RemoveSubtypes
            | Op::SetSubtypes
            | Op::SetCreatureSubtypes
            | Op::ClearLandSubtypes
            | Op::AddColors
            | Op::SetColors
            | Op::AddKeywords
            | Op::RemoveKeywords
            | Op::SetPt
            | Op::SetPower
            | Op::SetToughness
            | Op::SetName
    ) && !p.cda
        && !p.from_regs
}

/// Whether record `o`, newer than the older twin when `newer`, has a part
/// that stands in the way of a replacement: in a layer of `written` (bit
/// `layer`), and either newer or not limited to its own object.
pub(super) fn in_the_way(prog: &dyn Program, o: &CeRecord, newer: bool, written: u16) -> bool {
    (0..gx_view::ce::RECORD_PARTS)
        .map_while(|i| gx_view::ce::part_of(prog, o.routine, o.part.wrapping_add(i)))
        .any(|p| written >> p.layer & 1 != 0 && (newer || !p.filter.self_only))
}

/// Whether record `o` makes an object a copy (layer 1a), whatever object that
/// is: the copy has the copied card's statics (CR 707.2), which
/// [`static_in_the_way`] does not see, as it reads each slot's own card.
pub(super) fn copies(prog: &dyn Program, o: &CeRecord) -> bool {
    (0..gx_view::ce::RECORD_PARTS)
        .map_while(|i| gx_view::ce::part_of(prog, o.routine, o.part.wrapping_add(i)))
        .any(|p| p.layer == layer::L1A)
}

/// Whether a static ability that functions now has a part in a layer of
/// `written` that could read the record's object, `scope` (a slot's object,
/// or a locked set or no scope: any object). A static limited to its own
/// source counts only when the source is that object. Costs one pass over the
/// slots, only when an older twin exists and `has_statics` holds.
pub(super) fn static_in_the_way(
    slots: &[Slot],
    n: usize,
    prog: &dyn Program,
    scope: u32,
    written: u16,
) -> bool {
    if !prog.has_statics() {
        return false;
    }
    let field = zone::battlefield(n);
    let single = scope >= ce_scope::SET + ce_scope::SETS;
    slots.iter().enumerate().any(|(si, s)| {
        s.zone != zone::NONE
            && prog.statics(s.card, s.face).iter().any(|st| {
                // Zones 0 mean the battlefield only (CR 604.5, 604.6); any
                // other statics are taken to work wherever the card is.
                (st.zones != 0 || s.zone == field)
                    && (0..st.parts).any(|i| {
                        gx_view::ce::part_of(prog, st.routine, i).is_some_and(|p| {
                            written >> p.layer & 1 != 0
                                && (!p.filter.self_only || !single || si == scope as u16 as usize)
                        })
                    })
            })
    })
}
