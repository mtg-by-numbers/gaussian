//! Computed operands (reads of game state a filter compares against), filled
//! once per scan (CR 601.2c, 602.2b, 603.3d, 608.2b, 509.1b): the value does
//! not depend on the candidate, so the context carries it. A target spec
//! reads it as targets are chosen, again as legality is rechecked on
//! resolution (the game now), and a blocking restriction reads it as
//! blockers are declared.

use gx_prog::filter::operand::kind;
use gx_prog::filter::{Filter, FilterCx, Operand, atom};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{self, ObjRef};
use gx_view::chars::count::{self, Whose};
use gx_view::derive::{Buffer, ViewId};

use crate::control::{Ctx, GameStore, StepError};
use crate::exec::SEAT_LIMIT;

/// The number of what isn't there: the atom that asks for it fails.
const NO_NUMBER: i32 = i32::MIN;

/// Fills the operand values `f` reads into `fx`: operand slot 0 into
/// [`FilterCx::x`], slot 1 into [`FilterCx::x1`]. A routine register is
/// filled by its routine, and the announced X by [`super::prepare`]; neither
/// is read here. A value is never left [`gx_prog::filter::X_UNANNOUNCED`],
/// which would make its atom hold: it is clamped inside `i16`.
pub(crate) fn fill<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: &Filter,
    fx: &mut FilterCx,
    q: u32,
) -> Result<(), StepError> {
    for (i, o) in f.ops.iter().take(usize::from(f.ops_n)).enumerate() {
        // An earlier target's property is set with the targets ([`super::targets::set_targets`]).
        if matches!(o.kind, kind::NONE | kind::X | kind::REG | kind::SET) || o.of_target().is_some()
        {
            continue;
        }
        let v = read(cx, fx, o, q)?;
        let v = if v == NO_NUMBER {
            gx_prog::filter::X_DEAD
        } else {
            v.clamp(i32::from(gx_prog::filter::X_DEAD) + 1, i32::from(i16::MAX)) as i16
        };
        if i == 0 {
            fx.x = v;
        } else {
            fx.x1 = v;
        }
    }
    Ok(())
}

/// The number `o` as it is now, with `ctl` as "you" and `src` as the source (CR 109.5).
pub(crate) fn number<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: &Operand,
    (ctl, src): (u8, ObjRef),
) -> Result<i32, StepError> {
    let source = src.to_u32();
    let fx = FilterCx {
        controller: ctl,
        source,
        ..FilterCx::EMPTY
    };
    read(cx, &fx, o, source)
}

/// The value of computed operand `o` for the scan whose source is
/// `fx.source`, controlled by `fx.controller`, and whose stack object is `q`.
fn read<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    fx: &FilterCx,
    o: &Operand,
    q: u32,
) -> Result<i32, StepError> {
    cx.pull(ViewId::Chars)?;
    Ok(match o.kind {
        // CR 107.1a, 604.3: the number of objects, now.
        kind::COUNT => {
            if gx_state::mutant::on("count-operand-reads-zero") {
                return Ok(0);
            }
            let who = whose(cx.g.regions().slots, fx);
            let (prog, facts, view) = (cx.env.derive.prog, cx.g.facts(), cx.d.view());
            count::count(prog, &facts, &view, o.arg, o.ext, who)
        }
        // CR 608.2f: the greatest value over the battlefield permanents.
        kind::MOST => {
            let who = whose(cx.g.regions().slots, fx);
            let (prog, facts, view) = (cx.env.derive.prog, cx.g.facts(), cx.d.view());
            count::most(prog, &facts, &view, o.arg, o.ext, o.prop, who)
        }
        // CR 119.1: the controller's life total.
        kind::LIFE => {
            cx.g.regions()
                .seats
                .get(usize::from(fx.controller))
                .map_or(0, |s| s.life)
        }
        // CR 500.4, 608.2h: the controller's this-turn tally, now.
        kind::TALLY => {
            if gx_state::mutant::on("tally-operand-reads-zero") {
                return Ok(0);
            }
            crate::exec::tally::read(cx.g, usize::from(fx.controller), o.arg as u16)
                .map_or(0, |n| n.min(i32::MAX as u32) as i32)
        }
        // CR 601.2h, 105.4: the mana spent to cast the source, as recorded
        // when it was cast (it carries onto the permanent it becomes).
        kind::MANA_SPENT => {
            crate::mana::spent::read(cx.g, None, fx.source, o.arg as u8).min(i32::MAX as u32) as i32
        }
        // CR 122.1, 608.2h: counters of kind `arg` on the source.
        kind::COUNTERS_OF if o.reg == kind::YOU => {
            i32::from(seat_counters(cx.g, fx.controller, o.arg as u8))
        }
        kind::COUNTERS_OF => source_counters(cx, fx.source, o.arg as u8),
        // CR 301.5, 303.4: attached to nothing, there is no such object, and no number.
        // Engine point: wrong, the source's own number.
        kind::PROP_OF if o.of_host() && !gx_state::mutant::on("host-number-of-the-source") => {
            let host = crate::trigger::attached_of(cx.g.regions().slots, fx.source);
            if host < SEAT_LIMIT {
                return Ok(NO_NUMBER);
            }
            source_prop(cx, host, host, o.prop)
        }
        kind::PROP_OF => source_prop(cx, fx.source, q, o.prop),
        // CR 603.2c, 608.2h: the total over the trigger's event group.
        kind::SUM_GROUP => group_sum(cx, o.prop, q),
        // CR 603.2, 608.2h: "that much", as `ctx.event_n` reads it (`control::resolve`).
        kind::EVENT_AMOUNT => event_amount(cx.g, q),
        // The kinds filled elsewhere: compile never stores them here, and 0 is
        // a value, never "not yet announced".
        _ => 0,
    })
}

/// Whom a count is for: the scan's controller, its source and the object the
/// source is attached to, as slots.
pub(crate) fn whose(
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    fx: &FilterCx,
) -> Whose {
    let slot = |o: u32| (o >= SEAT_LIMIT).then(|| store::resolve(slots, ObjRef::from_u32(o)));
    let source = slot(fx.source).flatten().map(usize::from);
    let attached = slot(crate::trigger::attached_of(slots, fx.source))
        .flatten()
        .map(usize::from);
    Whose {
        ctl: fx.controller,
        source,
        attached,
    }
}

/// Characteristic `prop` of the ability's source `src` (CR 113.7a, 608.2h):
/// its current characteristics while it is the object it was, else the last
/// known information the stack object `q` holds. An object that is neither
/// has no value (CR 208.5): 0.
fn source_prop<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    src: u32,
    q: u32,
    prop: u8,
) -> i32 {
    if src < SEAT_LIMIT {
        return 0;
    }
    let live = crate::act::lki::source_here(cx.g, (None, q), src);
    let entry = match live {
        Some(si) => gx_view::chars::get(&cx.d.view(), si),
        None if gx_state::mutant::on("prop-of-drops-lki") => None,
        // CR 603.3d, 603.10a: the ability the scan serves may not be on the
        // stack yet (a pending trigger's targets are checked before it is
        // put), so its source's last known information is the pending row's.
        None => store::resolve(cx.g.regions().slots, ObjRef::from_u32(q))
            .and_then(|si| crate::act::ability_source_lki(cx.g, usize::from(si), src))
            .or_else(|| {
                (!gx_state::mutant::on("pending-target-test-drops-source-lki"))
                    .then(|| crate::act::pending_source_lki(cx.g, src))
                    .flatten()
            }),
    };
    entry.map_or(0, |e| count::prop_of(&e, prop))
}

fn counters_zeroed() -> bool {
    gx_state::mutant::on("counter-operand-reads-zero")
}

/// Counters of kind `kind` (`ANY_COUNTER` for every kind) on live slot `si` (CR 122.1).
pub(crate) fn live_counters<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    si: Option<usize>,
    kind: u8,
) -> i16 {
    if counters_zeroed() {
        return 0;
    }
    let r = g.regions();
    si.and_then(|i| r.slots.get(i)).map_or(0, |s| {
        gx_view::sba_cand::filter_count(r.counter_spill, s, kind)
    })
}

/// Counters of seat kind `kind` on `seat` (CR 122.1).
pub(crate) fn seat_counters<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    seat: u8,
    kind: u8,
) -> i16 {
    if counters_zeroed() {
        return 0;
    }
    let n = crate::exec::counters::seat_counter(g, usize::from(seat), kind);
    n.min(i16::MAX as u32) as i16
}

/// Fills every [`kind::COUNTERS_OF`] operand of `f` on live `source` into `fx`.
pub(crate) fn fill_counters<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    f: &Filter,
    fx: &mut FilterCx,
    source: ObjRef,
) {
    let si = store::resolve(g.regions().slots, source).map(usize::from);
    for (i, o) in f.ops.iter().take(usize::from(f.ops_n)).enumerate() {
        if o.kind == kind::COUNTERS_OF {
            *(if i == 0 { &mut fx.x } else { &mut fx.x1 }) = if o.reg == kind::YOU {
                seat_counters(g, fx.controller, o.arg as u8)
            } else {
                live_counters(g, si, o.arg as u8)
            };
        }
    }
}

/// Counters of kind `kind` (`ANY_COUNTER` for every kind) on `src`, live or LKI (CR 122.1, 608.2h).
fn source_counters<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    src: u32,
    kind: u8,
) -> i32 {
    if src < SEAT_LIMIT || counters_zeroed() {
        return 0;
    }
    if let Some(si) = crate::act::lki::here(cx.g, None, src) {
        return i32::from(live_counters(cx.g, Some(si), kind));
    }
    let id = if kind == atom::ANY_COUNTER { 0 } else { kind };
    crate::act::held_lki_counters(cx.g, None, src, id).map_or(0, |n| n.min(i32::MAX as u32) as i32)
}

/// The amount of the event that triggered the ability on the stack `q`; 0 for anything else.
fn event_amount<G: GameStore>(g: &mut G, q: u32) -> i32 {
    let r = g.regions();
    if gx_state::mutant::on("event-amount-operand-reads-zero") {
        return 0;
    }
    store::resolve(r.slots, ObjRef::from_u32(q))
        .and_then(|si| r.slots.get(usize::from(si)))
        .map_or(0, |s| (s.counters_1 & 0xFFFF) as i32)
}

/// The total of characteristic `prop` over the event group the stack ability
/// `q` holds (CR 603.2c, 603.10a): a member still in the game is read as it is
/// now, one that has left or phased out as it last was (CR 608.2h, 702.26b). An object that is not an ability holding a
/// group has no total: 0.
fn group_sum<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prop: u8,
    q: u32,
) -> i32 {
    let Some(si) = store::resolve(cx.g.regions().slots, ObjRef::from_u32(q)).map(usize::from)
    else {
        return 0;
    };
    let group = {
        let r = cx.g.regions();
        gx_state::event::emit::ability_group(r.slots, r.choices, si)
    };
    let Some((at, _)) = group else {
        return 0;
    };
    let Some((first, count)) = crate::trigger::held::group_run(cx.g.regions().targets, at) else {
        return 0;
    };
    let mut total = 0i32;
    for pos in first..first + count {
        let Some(m) = crate::exec::Exec::group_member_at(cx.g, pos) else {
            continue;
        };
        let raw = m.to_u32();
        let live = crate::act::lki::here(cx.g, Some(at), raw);
        let v = match live {
            Some(l) => {
                let r = cx.g.regions();
                if r.slots
                    .get(l)
                    .is_none_or(|s| s.status & gx_state::zone::status::PHASED_OUT != 0)
                {
                    continue;
                }
                gx_view::chars::get(&cx.d.view(), l).map_or(0, |e| count::prop_of(&e, prop))
            }
            // Mutant: a member that has left counts nothing.
            None if gx_state::mutant::on("group-sum-drops-departed") => 0,
            None => crate::act::group_lki_row(cx.g, at, raw).map_or(0, |l| {
                count::prop_of(&gx_view::chars::from_bytes(&l.chars_copy), prop)
            }),
        };
        total = total.saturating_add(v);
    }
    total
}
