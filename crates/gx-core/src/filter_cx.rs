//! `gx-core::filter_cx`: the filter context a scan prepares once.
//!
//! Design: the filters design, section 3 ("Cost").
//!
//! A target scan, a cast candidate scan and a castability check test many
//! objects against one filter. What the filter reads that is not the object
//! (the ability's attached host, its source card, its source's choice, X) is
//! the same for every candidate, so [`prepare`] reads it once per scan and the
//! per-candidate test only reads the candidate. Every lookup here is a pure
//! read of the store; nothing emits.
//!
//! Later lanes fill their own operand kinds in [`read`] (computed operands),
//! [`targets`] (earlier targets) and [`regs`] (routine registers).

use gx_prog::filter::{Filter, FilterCx, needs};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Buffer;

use crate::control::{Ctx, GameStore, StepError};

mod common_colour;
pub(crate) mod event_ref;
mod host;
pub(crate) mod read;
pub(crate) mod regs;
pub(crate) mod shared;
pub(crate) mod source_ref;
pub(crate) mod targets;

/// The name id of the meld partner of the card whose abilities `source` has, the
/// copied one's for a copy (CR 701.42b, 201.2a, 707.2), read through `Program::meld_pair`, for a filter with a meld-partner atom; 0 (no
/// name) for any other filter and a card with no pair. Of a source that has left
/// it is the card the resolving ability last knew it as (CR 113.7a, 608.2h).
pub(crate) fn meld_name<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn gx_view::ce::part::Program,
    f: &Filter,
    source: u32,
) -> u32 {
    if !f.reads_meld_partner() || gx_state::mutant::on("meld-partner-unread") {
        return 0;
    }
    let slots = g.regions().slots;
    gx_state::store::resolve(slots, gx_state::store::ObjRef::from_u32(source))
        .and_then(|si| Some((usize::from(si), slots.get(usize::from(si))?)))
        .map(|(si, sl)| {
            let copies = gx_view::chars::copies(v.ce_orders);
            gx_view::chars::ability_face(prog, copies, sl, v.chars, si).map_or(sl.card, |f| f.0)
        })
        .or_else(|| {
            let held = crate::act::lki::held_source_lki(g, source)?;
            Some(gx_view::ce::part::copy_val::card(held.copy))
        })
        .and_then(|card| prog.meld_pair(card))
        .map_or(0, |(partner, _)| prog.face(partner, 0).name)
}

/// The name id of `source` (CR 201.2a, 201.5, 608.2h): its current `chars`
/// name while live (falling back to its printed face name if 0), else the
/// last-known name held by stack object `q`, the resolving ability, or a
/// pending trigger. Returns 0 when `f` does not read the source's name.
pub(crate) fn source_name<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn gx_view::ce::part::Program,
    f: &Filter,
    source: u32,
    q: u32,
) -> u32 {
    use gx_state::store::{ObjRef, resolve};
    if !f.reads_source_name() || source == 0 {
        return 0;
    }
    if let Some(si) = crate::act::lki::source_here(g, (None, q), source) {
        let name = gx_view::chars::get(v, si).map_or(0, |e| e.name);
        if name != 0 {
            return name;
        }
        return g
            .regions()
            .slots
            .get(si)
            .map_or(0, |sl| prog.face(sl.card, sl.face).name);
    }
    if q != 0
        && let Some(qsi) = resolve(g.regions().slots, ObjRef::from_u32(q))
        && let Some(e) = crate::act::ability_source_lki(g, usize::from(qsi), source)
    {
        return e.name;
    }
    crate::act::lki::held_source_lki(g, source)
        .or_else(|| crate::act::pending_source_lki(g, source))
        .map_or(0, |e| e.name)
}

/// Fills `cx.meld_name` and `cx.source_name` for filter `f` (CR 701.42b, 201.2a, 201.5).
pub(crate) fn fill_names<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn gx_view::ce::part::Program,
    f: &Filter,
    cx: &mut FilterCx,
    q: u32,
) {
    cx.meld_name = meld_name(g, v, prog, f, cx.source);
    cx.source_name = source_name(g, v, prog, f, cx.source, q);
    cx.host = host::fill(g, v, prog, f, cx.source);
    cx.event_ref = event_ref::fill(g, v, prog, f, q);
    cx.source_ref = source_ref::fill(g, v, prog, f, cx.source, q);
    cx.common_colours = common_colour::fill(g, v, f, cx.controller);
    cx.origin = asked_by(g, f, (q, cx.source));
}

/// `FilterCx::origin` for `f`, asked by the ability on the stack as `q` or, for `q` 0, by one that `source` has
/// now: a condition, a trigger's subject, a replacement effect. An ability gained or copied with the one it is
/// linked to reads the cards that one exiled, and no others (CR 607.5). 0 for a filter that names no such cards.
#[inline]
pub(crate) fn asked_by<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    f: &Filter,
    (q, source): (u32, u32),
) -> u32 {
    let of_set = f.reads_attached() && f.shares_with_linked();
    if of_set || f.reads_seat_history() && f.exiled_with().is_some() {
        return crate::exec::origin(crate::chosen::choices(&g.regions()), (q, source));
    }
    0
}

/// The seat whose cards "own" means in `f`, for a spell or ability of seat `by`: `by` (CR 109.5),
/// but for the target of a mutating creature spell, which has the spell's own owner (702.140a), the
/// spell's or, before it is cast, the card's.
#[inline(always)]
fn owner_asked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: &Filter,
    by: u8,
    me: u32,
) -> u8 {
    use gx_prog::filter::patch::OWNER_EQ;
    if f.clauses.first().is_none_or(|c| c.patch != OWNER_EQ) {
        return by;
    }
    mutating_owner(cx, me).unwrap_or(by)
}

#[cold]
#[inline(never)]
fn mutating_owner<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    me: u32,
) -> Option<u8> {
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let si = gx_state::store::resolve(r.slots, gx_state::store::ObjRef::from_u32(me))?;
    let s = r.slots.get(usize::from(si))?;
    // A permanent asks for an ability of its own; a creature card's spell has no other target.
    let spell = s.zone != gx_state::zone::battlefield(r.n) && s.stack_source == 0;
    // Engine point (CR 702.140a): wrong, the creature is one the spell's controller owns.
    (spell
        && prog.layout(s.card) == gx_view::ce::part::layout::MUTATE
        && !gx_state::mutant::on("mutate-target-of-the-caster"))
    .then(|| s.owner())
}

/// [`prepare`] for the filter of the target `spec`, with what its zones say of it.
pub(crate) fn prepare_target<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &gx_prog::spell::Target,
    by: u8,
    source: u32,
    q: u32,
) -> Result<FilterCx, StepError> {
    prepare_with(
        cx,
        &spec.filter,
        by,
        source,
        q,
        spec.zones & (1 << crate::exec::zone_code::BATTLEFIELD) != 0,
    )
}

/// The filter context for testing `f` for a spell or ability controlled by
/// seat `by`, whose source is `source` (an `ObjRef`, 0 for none) and whose
/// stack object is `q` (CR 608.2b): exactly what a per-candidate build would
/// fill. A filter that matches anything reads nothing, so it gets the empty
/// context.
#[inline]
pub(crate) fn prepare<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: &Filter,
    by: u8,
    source: u32,
    q: u32,
) -> Result<FilterCx, StepError> {
    prepare_with(cx, f, by, source, q, false)
}

fn prepare_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: &Filter,
    by: u8,
    source: u32,
    q: u32,
    target_battlefield: bool,
) -> Result<FilterCx, StepError> {
    if f.is_any() {
        return Ok(FilterCx::default());
    }
    // CR 603.2: the object the triggering event is about, read only by a filter that names it.
    let event_object = if f.reads_event_became() {
        crate::act::lki::event_became(cx.g, q)
    } else if f.reads_event_object() {
        regs::event_object(cx.g, q, f.combat_history().is_some())
    } else {
        0
    };
    let mut fx = FilterCx {
        target_battlefield,
        controller: owner_asked(cx, f, by, if source == 0 { q } else { source }),
        event_object,
        seats: cx.seats() as u8,
        source,
        attached: if f.reads_attached() {
            crate::trigger::attached_of(cx.g.regions().slots, source)
        } else {
            0
        },
        source_card: if f.reads_source_card() {
            crate::act::lki::source_card_for_target(cx.g, source, q)
        } else {
            0
        },
        protector: crate::chosen::protector_cx(cx.g, f, source),
        // CR 506.2, 508.5: the source attacker's defending player (of its attack
        // while it attacks, else the one the ability keeps), read only for the
        // defending-player atom.
        defending: if f.reads_defending() {
            // CR 508.5, 603.2: the event's attacker for "defending player" of it.
            let attacker = if f.reads_event_defending() {
                event_object
            } else {
                source
            };
            crate::control::combat::defended::defending_player(cx.g, attacker, q)
        } else {
            gx_prog::filter::NO_DEFENDING
        },
        // CR 510.2: the source's damage seats, read only for the history atom.
        mark: crate::target::mark_of(cx.g, f, source),
        // CR 603.2: the triggering event's player, read only for the
        // event-player atom.
        event_player: if f.reads_event_player() {
            crate::trigger::player::event_seat(cx.g, q)
        } else {
            gx_prog::filter::NO_EVENT_PLAYER
        },
        ..FilterCx::default()
    };
    fill_names(cx.g, &cx.d.view(), cx.env.derive.prog, f, &mut fx, q);
    // CR 607.2: the ability's source's own choice, read only for an atom that
    // asks for it.
    let asker = cx.env.asker;
    if asker != 0 {
        fx.origin = asker;
    } else if f.reads_chosen() {
        crate::chosen::fill_ability(cx.g, &mut fx, q);
    }
    // CR 107.3a, 601.2b: X is announced before targets are chosen, and kept
    // on the stack object `q` through resolution (608.2b).
    if f.reads_x() {
        let n = cx.layout_seats();
        fx.x = crate::target::stack_x(cx.env.derive.prog, cx.g.regions().slots, n, q);
        // CR 608.2h: the X a spell that left the stack had, for a copy of it.
        if q != 0
            && gx_state::store::resolve(cx.g.regions().slots, gx_state::store::ObjRef::from_u32(q))
                .is_none()
            && let Some(x) = crate::act::held_spell_x(cx.g, q)
        {
            fx.x = x;
        }
    }
    if f.needs & needs::OPERANDS != 0 {
        read::fill(cx, f, &mut fx, q)?;
    }
    if f.needs & needs::TARGETS != 0 {
        targets::fill(cx, f, &mut fx, q)?;
    }
    Ok(fx)
}
