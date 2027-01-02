//! `gx-core::control::activate::costs::event`: the event by which a cost part is paid with an object,
//! made in one place from the part's entry (`gx_prog::part`; CR 601.2h, 118.3).
//!
//! The cost stage of an activation and of a cast propose what [`of`] makes, and whether an object can
//! pay at all asks about the same event ([`cant_give`], CR 614.17b), so what is offered and what is
//! paid cannot disagree on it.
//!
//! Not here, since each is more than one event: exerting (`exert`), loyalty counters (`loyalty`), the
//! counters of the ability's own source (`counters`), and what is no object: life, energy, a use.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Cost parts".

use gx_prog::part::{self, Does, Part, To, flag, from};
use gx_prog::spell::{Ability, Leg};
use gx_state::event::emit::{CYCLED, NOT_BY_EFFECT, OWN_COST};
use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::mutant;
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Buffer, ViewId};
use gx_view::sba_cand::counter::MINUS_ONE;

use super::super::super::{Ctx, FrameKind, FrameRef, GameStore, StepError, step};
use super::{OBJ, SEAT, emit_as, kw, tap};

/// Who pays, and for what: what a payment's event names besides the object.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::control) struct By {
    /// The payer.
    pub(in crate::control) seat: u8,
    /// The source or the spell, its `ObjRef`.
    pub(in crate::control) src: u32,
    /// The part is a cycling cost (CR 702.29c).
    pub(in crate::control) cycling: bool,
}

/// The payer and the source of the activation `f` of `ab`.
pub(super) fn by<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
) -> By {
    let at = usize::from(f.at);
    By {
        seat: cx.read(at + SEAT, 1) as u8,
        src: cx.read(at + OBJ, 4) as u32,
        cycling: ab.zone & super::super::hand::CYCLING != 0,
    }
}

/// [`paying`] as it is only asked about, for the cost of an ability of the payer that need not have begun: that
/// ability causes it (CR 601.2h, 602.2b), and not what resolves now.
pub(in crate::control) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    part: (u8, u16),
    o: ObjRef,
    by: By,
) -> Option<Event> {
    paying(cx, part, o, by).map(|ev| {
        let own = ev.kind == EventKind::ZoneMove as u8;
        ev.with_flags(ev.flags() | if own { OWN_COST } else { 0 })
    })
}

/// The event by which a part of kind `kind` and number `n` is paid with `o`; `None` where nothing
/// happens to it, as to a permanent that is only shown (CR 701.4a).
pub(in crate::control) fn paying<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (kind, n): (u8, u16),
    o: ObjRef,
    by: By,
) -> Option<Event> {
    let p = part::of(kind);
    match p.does {
        Does::Tap => Some(Event::tap(0, o.to_u32())),
        Does::Untap => Some(untapping(cx, o)),
        // Engine point (CR 701.3d): wrong, it stays attached.
        Does::Unattach if mutant::on("unattach-cost-does-nothing") => None,
        // CR 701.3d: it stays where it is.
        Does::Unattach => Some(Event::new(EventKind::Unattach, 0).with_a(o.to_u32())),
        Does::Give => moved(cx, p, o, by),
        Does::Put | Does::Take => counted(cx, p, n, o, by),
        // CR 701.20a: a card of a hand; every player knows the others.
        Does::Show if !public(cx, usize::from(o.slot)) => {
            let all = (1u32 << cx.g.regions().n) - 1;
            Some(
                Event::new(EventKind::Reveal, 0)
                    .with_a(o.to_u32())
                    .with_b(all),
            )
        }
        _ => None,
    }
}

/// The event by which `o` untaps as a cost, or loses a stun counter instead (CR 122.1d, 118.11).
pub(super) fn untapping<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Event {
    let r = cx.g.regions();
    match r.slots.get(usize::from(o.slot)) {
        Some(s) if !mutant::on("untap-cost-skips-stun") => {
            crate::stun::untap_or_unstun(o.slot, r.counter_spill, s)
        }
        _ => Event::untap(0, o.to_u32()),
    }
}

/// The object in slot `si` as it is now.
pub(in crate::control) fn object<G: GameStore>(g: &mut G, si: usize) -> ObjRef {
    ObjRef {
        slot: si as u16,
        incarnation: g.regions().slots.get(si).map_or(0, |s| s.incarnation),
    }
}

/// Whether the object in slot `si` is on the battlefield.
pub(super) fn on_battlefield<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
) -> bool {
    let r = cx.g.regions();
    (r.slots.get(si)).is_some_and(|s| s.zone == zone::battlefield(r.n))
}

/// Whether the object in slot `si`, which a part only picks, is a permanent or a card in exile: a warped one, which
/// lies face up (CR 406.3, 702.185b).
fn public<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
) -> bool {
    let r = cx.g.regions();
    (r.slots.get(si)).is_some_and(|s| [zone::battlefield(r.n), zone::exile(r.n)].contains(&s.zone))
}

/// The move that pays the [`Does::Give`] part `p` with `o`, to where the entry says.
fn moved<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: Part,
    o: ObjRef,
    by: By,
) -> Option<Event> {
    let to = match p.to {
        To::Forage if on_battlefield(cx, usize::from(o.slot)) => To::Sacrificed,
        // CR 701.61a: a card of the graveyard.
        To::Forage => To::Exile,
        // Engine points (wrong): another zone than the entry's.
        To::Hand if p.from == from::YARD && mutant::on("yard-return-to-exile") => To::Exile,
        To::Library if mutant::on("put-from-hand-top-discards") => To::Discarded,
        to => to,
    };
    if to == To::Sacrificed && sacrificed_wrongly(cx, o)? {
        let gone = pack_dest(zone::NONE, Pos::Top);
        return Some(Event::zone_move(0, o.to_u32(), gone, Cause::Cease));
    }
    let (owner, n) = {
        let r = cx.g.regions();
        let owner = (r.slots.get(usize::from(o.slot))).map_or(0, |s| s.owner());
        (usize::from(owner), r.n)
    };
    let (to, pos, cause) = match to {
        To::Stays | To::Forage => return None,
        To::Sacrificed => (buried(cx, o, owner), Pos::Top, Cause::Sacrifice),
        // Engine point (CR 701.9a): wrong, a card discarded as a cost is exiled.
        To::Discarded if mutant::on("discard-cost-exiles-the-card") => {
            (zone::exile(n), Pos::Top, Cause::Discard)
        }
        To::Discarded => (zone::graveyard(owner), Pos::Top, Cause::Discard),
        To::Hand => (zone::hand(owner), Pos::Top, Cause::Cost),
        To::Exile => (zone::exile(n), Pos::Top, Cause::Exile),
        To::Library if mutant::on("put-from-hand-top-to-bottom") => {
            (zone::library(owner), Pos::Bottom, Cause::Cost)
        }
        // Engine point (wrong): the source goes to the top.
        To::Bottom if !mutant::on("move-self-bottom-to-top") => {
            (zone::library(owner), Pos::Bottom, Cause::Cost)
        }
        To::Library | To::Bottom => (zone::library(owner), Pos::Top, Cause::Cost),
    };
    let ev = Event::zone_move(0, o.to_u32(), pack_dest(to, pos), cause);
    // CR 702.29c: a discard paid as a cycling cost is marked.
    Some(if by.cycling && p.to == To::Discarded {
        ev.with_flags(CYCLED)
    } else {
        ev
    })
}

/// Where a sacrificed permanent goes: its owner's graveyard (CR 701.21a).
fn buried<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    owner: usize,
) -> u8 {
    // Engine point (CR 701.21a): wrong, its controller's.
    if mutant::on("sacrifice-cost-to-controller") {
        let _ = cx.pull(ViewId::Chars);
        let c = gx_view::chars::get(&cx.d.view(), usize::from(o.slot));
        return zone::graveyard(c.map_or(0, |c| usize::from(c.controller())));
    }
    // Engine point (CR 701.21a): wrong, a permanent sacrificed as a cost is exiled.
    if mutant::on("sacrifice-cost-exiles-the-permanent") {
        return zone::exile(cx.g.regions().n);
    }
    zone::graveyard(owner)
}

/// Engine points of a sacrifice: `None` where the object stays (CR 118.10: the same payment can pay a
/// second cost with it), true where a token ceases to exist on the spot, never put into a graveyard, so
/// no dies ability hears it go (CR 701.21a, 700.4, 111.7).
fn sacrificed_wrongly<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Option<bool> {
    if mutant::on("sacrifice-cost-leaves-object") {
        return None;
    }
    Some(
        mutant::on("cost-sacrificed-token-ceases")
            && (cx.g.regions().slots.get(usize::from(o.slot)))
                .is_some_and(|s| s.status & zone::status::TOKEN != 0),
    )
}

/// The counters that pay a part `p` of number `n` with the picked `o` (CR 118.3): a blight puts `n`
/// -1/-1 counters on it (CR 701.68a), a removal takes the counters `n` names (CR 122.8).
fn counted<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: Part,
    n: u16,
    o: ObjRef,
    by: By,
) -> Option<Event> {
    if p.does == Does::Put {
        // Mutant: the blight puts one counter whatever its count.
        let one = mutant::on("cast-blight-one-counter");
        let word = u32::from(MINUS_ONE) | u32::from(if one { 1 } else { n }) << 8;
        let ev = Event::new(EventKind::AddCounters, 0).with_cause(NOT_BY_EFFECT);
        // Mutant: the blight puts no counter.
        let puts = !mutant::on("blight-cost-no-counters");
        return puts.then(|| ev.with_a(o.to_u32()).with_c(word));
    }
    if takes_none() {
        return None;
    }
    let word = kw::taken(cx, usize::from(o.slot), n)?;
    let ev = Event::new(EventKind::RemoveCounters, 0).with_a(o.to_u32());
    Some(super::counters::named(ev.with_c(word), by))
}

/// Mutant: a removal from a picked permanent takes no counter.
#[inline]
pub(super) fn takes_none() -> bool {
    mutant::on("remove-counters-from-takes-none")
}

/// Pays part `l` of the activation `f` of `ab` with `o`, and says whether that pays ([`emit_as`]).
pub(super) fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (ab, l): (&Ability<'_>, &Leg),
    o: ObjRef,
) -> Result<bool, StepError> {
    pay_as(cx, f, (ab, l), (o, None))
}

/// [`pay`] where paying with `o` is the act `did` as well, in the same batch.
pub(super) fn pay_as<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (ab, l): (&Ability<'_>, &Leg),
    (o, did): (ObjRef, Option<Event>),
) -> Result<bool, StepError> {
    let by = by(cx, f, ab);
    match paying(cx, (l.kind, l.n), o, by) {
        Some(ev) => emit_as(cx, f, &ev, did),
        None => Ok(true),
    }
}

/// Stages the event that pays a part of kind and number `part` with the object in `si` at place `at` of
/// a batch; the next free place.
pub(in crate::control) fn stage<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    part: (u8, u16),
    si: usize,
    by: By,
) -> Result<usize, StepError> {
    let o = object(cx.g, si);
    let Some(ev) = paying(cx, part, o, by) else {
        return Ok(at);
    };
    step::stage(cx, at, ev)?;
    Ok(at + 1)
}

/// The kind of the event that pays the part `p` with an object the payer picks, where whether it can
/// happen is asked ([`cant_give`]).
const fn kind(p: Part) -> Option<EventKind> {
    match p.does {
        _ if p.has(flag::UNASKED) || !p.picked() => None,
        Does::Give => Some(EventKind::ZoneMove),
        Does::Untap => Some(EventKind::Untap),
        Does::Put => Some(EventKind::AddCounters),
        Does::Take => Some(EventKind::RemoveCounters),
        _ => None,
    }
}

/// Whether a part of kind `k` gives up what is picked, or puts or takes its counters, and some effect
/// may say that this can't happen, so that [`cant_give`] has to be asked of each candidate. A program
/// without a card that forbids such an event (`Program::has_cant_move`) does not pull the index for it.
pub(in crate::control) fn gives_watched<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    k: u8,
) -> bool {
    kind(part::of(k))
        .is_some_and(|e| cx.env.derive.prog.has_cant_move() && tap::cant_watched(cx, e))
}

/// Who causes what a cost takes, where whether it can happen is asked (CR 601.2h, 602.2b).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::control) enum Whose {
    /// The spell or ability of the payer that has the cost, though it may not have begun.
    Own,
    /// What causes the events of now (`control::cause`): an instruction that makes the cost or the move.
    Now,
}

/// Whose cost `l`, of an ability of the object in `me`, is part of: an instruction's when the payment it makes
/// (`flag::COST_ONLY`) is about to begin or is the one open now, and else that ability's own, a mana ability
/// asked for that payment too.
pub(super) fn whose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (me, l): (u16, &Leg),
) -> Whose {
    if cx.env.made_cost {
        return Whose::Now;
    }
    let mut f = cx.top();
    while let Some(choice) = f.filter(|f| f.kind == FrameKind::Choose) {
        f = cx.frame(choice.below);
    }
    let made = f
        .filter(|f| f.kind == FrameKind::Activate)
        .is_some_and(|f| {
            let at = f.at as usize;
            cx.read(at + super::super::FLAGS, 1) as u8 & super::super::flag::COST_ONLY != 0
                && ObjRef::from_u32(cx.read(at + super::OBJ, 4) as u32).slot == me
                && super::super::frame_ability(cx, f).is_some_and(|ab| ab.costs.contains(l))
        });
    if made { Whose::Now } else { Whose::Own }
}

/// Whether the event by which `seat` would pay a part of kind `k` and number `n` with the object in `si`
/// can't happen, so that it is no candidate (CR 614.17b, 601.2h). Expects `Chars` pulled.
pub(in crate::control) fn cant_give<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (k, n): (u8, u16),
    si: usize,
    (seat, by): (u8, Whose),
) -> bool {
    let p = part::of(k);
    let Some(kind) = kind(p) else {
        return false;
    };
    // Engine points (CR 614.17b): wrong, such a cost is payable.
    let payable = match p.to {
        To::Discarded => mutant::on("cant-discard-cost-payable"),
        To::Sacrificed => mutant::on("cant-sacrifice-cost-payable"),
        To::Exile => mutant::on("cant-exile-cost-payable"),
        To::Forage => false,
        _ => !super::counters::watched(cx),
    };
    !payable && cant_with(cx, kind, (k, n), si, (seat, by))
}

/// Whether an effect says that the event of kind `kind` that pays a part with the object in `si` can't
/// happen (CR 614.17b, 614.17c). Expects `Chars` pulled.
pub(super) fn cant_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    kind: EventKind,
    part: (u8, u16),
    si: usize,
    (seat, whose): (u8, Whose),
) -> bool {
    if !tap::cant_watched(cx, kind) {
        return false;
    }
    let by = By {
        seat,
        ..By::default()
    };
    let o = object(cx.g, si);
    let ev = match whose {
        Whose::Own => of(cx, part, o, by),
        Whose::Now => paying(cx, part, o, by),
    };
    ev.is_some_and(|ev| tap::forbidden(cx, &ev).unwrap_or(false))
}
