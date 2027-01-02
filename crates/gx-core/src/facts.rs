//! `gx-core::facts`: the facts word of an object, live or departed (D-ARCH1).
//!
//! Design: [01-store-identity-zones.md](../../../docs/hld/01-store-identity-zones.md)
//! ("Facts word and seat facts"); the registry is [`gx_state::facts`]. A live
//! object's word is `facts[slot]`. A departed one keeps it as the kick bits are
//! kept (CR 608.2h): the `Lki` row the resolving object holds.

pub use gx_state::facts::{Field, get};

use gx_state::event::EmitStore;

// What a copy of a spell does not have (CR 707.10), as the store names it and as a cast writes it.
const _: () = {
    use {gx_prog::casting::alt, gx_state::facts::cast_by};
    assert!(alt::PLAIN as u64 == cast_by::PLAIN);
    assert!(alt::ESCAPE as u64 == cast_by::ESCAPE);
    assert!(alt::FORETELL as u64 == cast_by::FORETELL);
    assert!(alt::OWN_YARD as u64 == cast_by::OWN_YARD);
};

/// The facts word of `obj` (CR 400.7, 608.2h): its live word, else the word it
/// had when it left, else 0.
pub fn of<G: EmitStore + ?Sized>(g: &mut G, group: Option<u16>, obj: u32) -> u64 {
    if obj == 0 {
        return 0;
    }
    {
        let r = g.regions();
        let found = gx_state::store::resolve(r.slots, gx_state::store::ObjRef::from_u32(obj));
        if let Some(si) = found {
            return r.facts.get(usize::from(si)).copied().unwrap_or(0);
        }
    }
    crate::act::lki::held_lki_facts(g, group, obj)
        .filter(|&w| w != 0)
        .unwrap_or(0)
}

/// Where the spell that `obj` is or was came from, as "you cast it from your hand" asks for the player
/// `you` ([`gx_state::facts::cast_from`]; CR 601.2a, 608.2h).
pub(crate) fn cast_from<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
    you: u8,
) -> u64 {
    let w = of(g, group, obj);
    gx_state::facts::cast_from(w, you, || {
        let r = g.regions();
        let si = gx_state::store::resolve(r.slots, gx_state::store::ObjRef::from_u32(obj));
        match si.and_then(|si| r.slots.get(usize::from(si))) {
            Some(s) => Some(s.owner()),
            None => crate::act::held_lki_owner(g, group, obj).map(|o| o as u8),
        }
    })
}

/// `GET` of a gift, renowned or monstrous flag of a facts word, or of which alternative cost
/// was paid (CR 702.174, 118.9, 702.112b, 701.37b).
pub fn flag_prop(w: u64, p: u8) -> u32 {
    use gx_prog::filter::prop;
    match p {
        // Engine point (CR 702.174k): wrong, the promise is never read.
        prop::GIFT_PROMISED => u32::from(
            get(w, gx_state::facts::GIFT) != 0 && !gx_state::mutant::on("gift-promise-unread"),
        ),
        // Engine point (CR 702.96c): an overloaded spell reads as not cast for
        // its alternative cost, so its printed text, "target", is the one used.
        prop::ALT_PAID if gx_state::mutant::on("overload-text-unchanged") => 0,
        // Engine point (CR 702.185a): however it was cast, it was for the warp cost.
        prop::ALT_PAID if gx_state::mutant::on("any-cast-reads-as-warped") => {
            u32::from(gx_prog::casting::alt::WARP)
        }
        prop::ALT_PAID => get(w, gx_state::facts::ALT) as u32,
        prop::MONSTROUS => u32::from(get(w, gx_state::facts::MONSTROUS) != 0),
        _ => renowned(w),
    }
}

/// `GET #GIFTED` of a facts word (CR 702.174a): the chosen seat, or
/// `SEAT_NONE` when no gift was promised, among `n` seats.
pub fn gifted(w: u64, n: u32) -> u32 {
    match get(w, gx_state::facts::REF_SEAT) {
        0 => u32::from(gx_state::event::SEAT_NONE),
        // Engine point (CR 702.174i): the gift goes to the seat after the
        // chosen player.
        s if gx_state::mutant::on("gifted-seat-is-next") => (s as u32) % n,
        s => (s - 1) as u32,
    }
}

/// `GET #RENOWNED` of a facts word (CR 702.112b): 1 when it carries the
/// renowned designation. Engine point: the read is 0, so a re-test of "if it
/// isn't renowned" on resolution always passes.
pub fn renowned(w: u64) -> u32 {
    u32::from(
        get(w, gx_state::facts::RENOWNED) != 0 && !gx_state::mutant::on("renown-recheck-unseen"),
    )
}

/// The graveyard arrival code of live slot `si` (`gx_state::facts::ARRIVED`,
/// CR 400.7, 404.1) in the bits of `Candidate::blocked_by` the
/// `ARRIVED_THIS_TURN` atom reads; a site that fills `turn_history` ORs it in.
#[inline]
pub(crate) fn arrived_of<B: ?Sized>(r: &gx_state::event::emit::Regions<'_, B>, si: usize) -> u8 {
    r.facts.get(si).map_or(0, |&w| arrived_bits(w))
}

/// [`arrived_of`] of facts word `w`.
#[inline]
const fn arrived_bits(w: u64) -> u8 {
    gx_prog::filter::blocked_by::arrived(get(w, gx_state::facts::ARRIVED) as u8)
}

/// Fills [`Candidate::turn_history`](gx_prog::filter::Candidate::turn_history)
/// and the arrival code ([`arrived_of`]) for live slot `si` when `f` reads
/// `needs::DEFENDER`.
#[inline]
pub(crate) fn fill_turn_history<B: ?Sized>(
    c: &mut gx_prog::filter::Candidate,
    f: &gx_prog::filter::Filter,
    r: &gx_state::event::emit::Regions<'_, B>,
    si: usize,
) {
    if f.reads_defender() {
        fill_object_facts(c, r, si);
    }
}

/// The parts of candidate `c` read from the facts word and the slot of live slot `si`: what
/// it did and what was done to it this turn, its graveyard arrival and its designations.
#[inline]
pub(crate) fn fill_object_facts<B: ?Sized>(
    c: &mut gx_prog::filter::Candidate,
    r: &gx_state::event::emit::Regions<'_, B>,
    si: usize,
) {
    c.blocked_by |= arrived_of(r, si);
    if let (Some(&w), Some(s)) = (r.facts.get(si), r.slots.get(si)) {
        gx_view::chars::fill_facts(c, w, gx_view::chars::paid_options(s));
    }
}

/// Fills [`Candidate::turn_history`](gx_prog::filter::Candidate::turn_history)
/// for optional live slot `si` when `f` reads `needs::DEFENDER`.
#[inline]
pub(crate) fn fill_turn_history_opt<B: ?Sized>(
    c: &mut gx_prog::filter::Candidate,
    f: &gx_prog::filter::Filter,
    r: &gx_state::event::emit::Regions<'_, B>,
    si: Option<usize>,
) {
    if let Some(si) = si {
        fill_turn_history(c, f, r, si);
    }
}

/// Fills what `f` reads of the candidate that the link rows hold: the damage pairs of
/// `c.turn_history` (CR 120.3, 603.10a), what crewed what, its seat rows, its pair and what exiled it.
/// One bit test when `f` reads none.
#[inline(always)]
pub(crate) fn fill_damage_pair<B: ?Sized>(
    c: &mut gx_prog::filter::Candidate,
    f: &gx_prog::filter::Filter,
    r: &gx_state::event::emit::Regions<'_, B>,
    cx: &gx_prog::filter::FilterCx,
    cand: u32,
) {
    if f.reads_mark() {
        fill_from_rows(c, f, r, cx, cand);
    }
}

/// [`fill_damage_pair`] for a filter that reads a mark: each kind of row its atoms name.
#[cold]
#[inline(never)]
fn fill_from_rows<B: ?Sized>(
    c: &mut gx_prog::filter::Candidate,
    f: &gx_prog::filter::Filter,
    r: &gx_state::event::emit::Regions<'_, B>,
    cx: &gx_prog::filter::FilterCx,
    cand: u32,
) {
    if f.reads_damage_pair() {
        fill_damage_pair_slow(c, f, r, cx, cand);
    }
    if let Some(value) = f.combat_history() {
        crate::control::combat::history::fill(c, value, r, cx, cand);
    }
    if f.reads_crewed() {
        fill_crewed(c, f, r, cx, cand);
    }
    if f.reads_seat_history() {
        fill_seat_history(c, f, r, (cand, cx.controller));
        fill_pair(c, f, r, (cand, cx.source, cx.controller));
        fill_exiled_with(c, f, r, (cand, cx.source, cx.origin));
    }
}

/// Fills [`Candidate::seat_history`](gx_prog::filter::Candidate::seat_history), as `you` reads
/// it, from `cand`'s per-turn seat rows (CR 120.3a, 510.2, 122.6): one pass over the used link
/// rows, none when the pool holds none. A departed candidate's rows stay until the turn sweep
/// (CR 608.2h).
#[cold]
#[inline(never)]
fn fill_seat_history<B: ?Sized>(
    c: &mut gx_prog::filter::Candidate,
    f: &gx_prog::filter::Filter,
    r: &gx_state::event::emit::Regions<'_, B>,
    (cand, you): (u32, u8),
) {
    use crate::marks::link::{COUNTERS_PUT, DAMAGE_SEAT, DAMAGE_SEAT_ANY};
    use gx_prog::filter::atom::seat_history::{COMBAT_DAMAGED, DAMAGED, bits};
    if cand == 0 || crate::control::step::none_used(r.links_free, r.links.len()) {
        return;
    }
    // Engine point (CR 510.2): wrong, a combat-only read counts any damage.
    let combat_id = if gx_state::mutant::on("damage-seat-combat-reads-any") {
        DAMAGE_SEAT_ANY
    } else {
        DAMAGE_SEAT
    };
    for rec in crate::marks::used_rows(r.links_free, r.links.len()).filter_map(|i| r.links.get(i)) {
        if rec.owner != cand {
            continue;
        }
        if rec.link == DAMAGE_SEAT_ANY {
            c.seat_history |= bits(DAMAGED, rec.value as u8, you);
        }
        if rec.link == combat_id && f.reads_combat_seats() {
            c.seat_history |= bits(COMBAT_DAMAGED, rec.value as u8, you);
        }
        if rec.link == COUNTERS_PUT {
            c.seat_history |= gx_prog::spell::tally::counters_put_bits(rec.value, you);
        }
    }
}

/// Fills the bits of [`Candidate::worn`](gx_prog::filter::Candidate::worn) that say whether `cand`
/// is paired, and whether with `source` (CR 702.95b), or that it attacked in the last turn of its
/// controller or of `you` (CR 508.1), when `f` asks.
#[cold]
fn fill_pair<B: ?Sized>(
    c: &mut gx_prog::filter::Candidate,
    f: &gx_prog::filter::Filter,
    r: &gx_state::event::emit::Regions<'_, B>,
    (cand, source, you): (u32, u32, u8),
) {
    if f.reads_pair() {
        c.worn |= gx_view::chars::pairs::bits(pair_cells(r), cand, source);
    }
    // CR 508.1.
    if let Some(of) = f.last_attack() {
        let links = (&*r.links, &*r.links_free);
        let hot = (c.sig >> gx_prog::filter::sig::CTL) as u8;
        let seats = (hot.trailing_zeros() as u8, you);
        c.worn |= gx_view::chars::last_attack::bit(links, cand, of, seats);
    }
    // CR 120.2a.
    if f.has_dealt() != 0 {
        c.worn |=
            gx_view::chars::last_attack::dealt((&*r.links, &*r.links_free), cand, f.has_dealt());
    }
    // CR 509.1g.
    if f.done_this_turn() != 0 {
        let links = (&*r.links, &*r.links_free);
        c.worn |= gx_view::chars::last_attack::done(links, cand, f.done_this_turn());
    }
    // CR 123.4.
    if f.stickers() != 0 {
        let rows = (&*r.stickers, &*r.stickers_free);
        c.worn |= gx_view::ce::sticker::worn(rows, cand, f.stickers());
    }
}

/// Fills the bit of [`Candidate::worn`](gx_prog::filter::Candidate::worn) that says whether
/// `source`, still there or gone, exiled `cand` under the link `f` names (CR 607.2a, 400.7) by the
/// asking ability or one linked to it (`origin`, CR 607.5).
#[cold]
fn fill_exiled_with<B: ?Sized>(
    c: &mut gx_prog::filter::Candidate,
    f: &gx_prog::filter::Filter,
    r: &gx_state::event::emit::Regions<'_, B>,
    (cand, source, origin): (u32, u32, u32),
) {
    let Some(link) = f.exiled_with() else {
        return;
    };
    let card = gx_state::store::ObjRef::from_u32(cand);
    let Some(slot) = gx_state::store::resolve(r.slots, card) else {
        return;
    };
    let by = gx_state::store::ObjRef::from_u32(source);
    // Engine point (CR 607.2a, 113.7a): wrong, a source that is gone exiled nothing.
    let there = gx_state::store::resolve(r.slots, by).is_some()
        || !gx_state::mutant::on("exiled-with-source-must-be-there");
    let asks = gx_view::ce::linked::Asker {
        source,
        link,
        origin,
    };
    let by_it = there && crate::exec::exiled_by(pair_cells(r), asks, slot);
    // Engine point (CR 607.2c): wrong, every token was created with the source.
    let any_token =
        link == gx_prog::enter::CREATED_WITH_LINK && gx_state::mutant::on("created-with-any-token");
    // Engine point (CR 607.2a): wrong, every card in exile was exiled with the source.
    if by_it
        || any_token
        || gx_state::mutant::on("exiled-with-any")
            && r.slots
                .get(usize::from(slot))
                .is_some_and(|s| s.zone == gx_state::zone::exile(r.n))
    {
        c.worn |= gx_prog::filter::atom::worn::EXILED_WITH;
    }
}

/// What a pair is read from.
pub(crate) fn pair_cells<'a, B: ?Sized>(
    r: &'a gx_state::event::emit::Regions<'_, B>,
) -> gx_view::chars::pairs::Cells<'a> {
    (&*r.slots, &*r.links, &*r.links_free, r.n)
}

#[cold]
#[inline(never)]
fn fill_damage_pair_slow<B: ?Sized>(
    c: &mut gx_prog::filter::Candidate,
    f: &gx_prog::filter::Filter,
    r: &gx_state::event::emit::Regions<'_, B>,
    cx: &gx_prog::filter::FilterCx,
    cand: u32,
) {
    use gx_prog::filter::{atom, turn_history as th};
    for a in f.atoms.iter().take(f.atoms_n.into()) {
        // (the damager, the object it damaged, the bit the pair sets, any recipient)
        let (by, to, bit, any_to) = match a.kind {
            atom::WAS_DEALT_DAMAGE_BY_SOURCE => (cx.source, cand, th::DAMAGED_BY_SOURCE, false),
            // Engine point (CR 120.3): wrong, the pair is read the other way round.
            atom::DEALT_DAMAGE_TO_EVENT_OBJECT
                if gx_state::mutant::on("damage-pair-event-reversed") =>
            {
                (cx.event_object, cand, th::DEALT_TO_EVENT, false)
            }
            // Engine point (CR 120.3): wrong, damage to any object counts.
            atom::DEALT_DAMAGE_TO_EVENT_OBJECT => (
                cand,
                cx.event_object,
                th::DEALT_TO_EVENT,
                gx_state::mutant::on("damage-pair-ignores-recipient"),
            ),
            _ => continue,
        };
        if damage_pair_row(r, (by, to), any_to) {
            c.turn_history |= bit;
        }
    }
}

/// Sets [`CREWED`](gx_prog::filter::turn_history::CREWED) when the pair `f` asks for has a row
/// (`marks::link::CREWED` or `SADDLED`; CR 702.122c, 702.171c): one pass over the used link rows. The one that was tapped is matched
/// as a whole reference (CR 400.7); what it was tapped for may have left since (CR 608.2h).
#[cold]
#[inline(never)]
fn fill_crewed<B: ?Sized>(
    c: &mut gx_prog::filter::Candidate,
    f: &gx_prog::filter::Filter,
    r: &gx_state::event::emit::Regions<'_, B>,
    cx: &gx_prog::filter::FilterCx,
    cand: u32,
) {
    use crate::marks::link;
    use gx_prog::filter::atom::{self, crewed};
    let atoms = f.atoms.iter().take(f.atoms_n.into());
    for a in atoms.filter(|a| a.kind == atom::CREWED) {
        // CR 702.122c, 702.171c: what crewed a permanent did not saddle it.
        let link = if a.value & crewed::SADDLED == 0 {
            link::CREWED
        } else {
            link::SADDLED
        };
        let (by, of) = match a.value & !crewed::SADDLED {
            crewed::SOURCE => (cand, cx.source),
            crewed::EVENT_OBJECT => (cand, cx.event_object),
            _ => (cx.source, cand),
        };
        // Engine point (CR 702.122c): wrong, the pair is read the other way round.
        let (by, of) = if gx_state::mutant::on("crewed-pair-reversed") {
            (of, by)
        } else {
            (by, of)
        };
        if by == 0 || of == 0 || crate::control::step::none_used(r.links_free, r.links.len()) {
            continue;
        }
        let want = crate::trigger::link::tag(of);
        // Engine point (CR 702.122c): wrong, a creature that crewed anything counts.
        let any = gx_state::mutant::on("crewed-ignores-the-vehicle");
        // Engine point (CR 702.171c): wrong, one that crewed it saddled it, and the reverse.
        let both = gx_state::mutant::on("crewed-is-saddled");
        if crate::marks::used_rows(r.links_free, r.links.len())
            .filter_map(|i| r.links.get(i))
            .any(|l| {
                (l.link == link || both && matches!(l.link, link::CREWED | link::SADDLED))
                    && l.owner == by
                    && (any || l.value == want)
            })
        {
            c.turn_history |= gx_prog::filter::turn_history::CREWED;
        }
    }
}

/// Whether `by` dealt damage to `to` this turn (CR 120.3, 603.10a): bit 54 on
/// a live `to` before any scan of the links pool, then one pass over its used
/// rows. Both are object references (`ObjRef::to_u32`), 0 for none.
fn damage_pair_row<B: ?Sized>(
    r: &gx_state::event::emit::Regions<'_, B>,
    (by, to): (u32, u32),
    any_to: bool,
) -> bool {
    if by == 0 || to == 0 {
        return false;
    }
    if let Some(si) = gx_state::store::resolve(r.slots, gx_state::store::ObjRef::from_u32(to))
        && r.facts
            .get(usize::from(si))
            .is_none_or(|&w| get(w, gx_state::facts::WAS_DEALT_DAMAGE_THIS_TURN) == 0)
    {
        return false;
    }
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return false;
    }
    let want = crate::trigger::link::tag(to);
    let any_src = gx_state::mutant::on("damage-pair-ignores-source");
    let any_inc = gx_state::mutant::on("damage-pair-ignores-incarnation");
    crate::marks::used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .any(|rec| {
            rec.link == crate::marks::link::DAMAGE_PAIR
                && (any_src || rec.owner == by)
                && if any_to {
                    true
                } else if any_inc {
                    rec.value & 0x0FFF == want & 0x0FFF
                } else {
                    rec.value == want
                }
        })
}

/// Fills [`Candidate::turn_history`](gx_prog::filter::Candidate::turn_history)
/// (when `reads_defender`) and departed LKI [`Candidate::attached_to`](gx_prog::filter::Candidate::attached_to)
/// (when `reads_attached`, CR 301.5, 303.4) for live or departed `obj` (CR 608.2h).
#[inline]
pub(crate) fn fill_turn_history_obj<G: EmitStore + ?Sized>(
    c: &mut gx_prog::filter::Candidate,
    f: &gx_prog::filter::Filter,
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) {
    if f.reads_defender() {
        let w = of(g, group, obj);
        c.blocked_by |= arrived_bits(w);
        let live = {
            let r = g.regions();
            gx_state::store::resolve(r.slots, gx_state::store::ObjRef::from_u32(obj))
                .and_then(|si| r.slots.get(usize::from(si)))
                .map(gx_view::chars::paid_options)
        };
        // CR 608.2h: a departed object keeps the facts it had as it left.
        let paid = live.or_else(|| crate::act::lki::held_lki_kicks(g, group, obj));
        gx_view::chars::fill_facts(c, w, paid.unwrap_or(0));
    }
    if f.reads_attached()
        && c.attached_to == 0
        && gx_state::store::resolve(g.regions().slots, gx_state::store::ObjRef::from_u32(obj))
            .is_none()
    {
        c.attached_to = crate::act::lki::held_lki_host(g, group, obj).unwrap_or(0);
    }
}

/// The five per-object this-turn history flags and their designation ids
/// (`gx_state::facts`: bits 53 to 57, ids 46 to 50).
const TURN_HISTORY_FLAGS: [(Field, u8); 5] = [
    (
        gx_state::facts::ENTERED_THIS_TURN,
        gx_state::facts::id::ENTERED_THIS_TURN,
    ),
    (
        gx_state::facts::WAS_DEALT_DAMAGE_THIS_TURN,
        gx_state::facts::id::WAS_DEALT_DAMAGE_THIS_TURN,
    ),
    (
        gx_state::facts::ATTACKED_THIS_TURN,
        gx_state::facts::id::ATTACKED_THIS_TURN,
    ),
    (
        gx_state::facts::DEALT_DAMAGE_THIS_TURN,
        gx_state::facts::id::DEALT_DAMAGE_THIS_TURN,
    ),
    (
        gx_state::facts::ACTIVATED_THIS_TURN,
        gx_state::facts::id::ACTIVATED_THIS_TURN,
    ),
];

/// Clears the four per-object this-turn history flags (CR 120.2a, 120.3,
/// 403.4, 508.6, 514.2) on every live battlefield slot that carries one, as
/// the next turn begins. Fast path walks only the battlefield segment
/// (`At::Battlefield`, cleared on any zone move by CR 400.7) and emits
/// nothing when no permanent carries a bit: `TurnBegin`'s fold has cleared them.
#[inline]
pub fn clear_turn_history<
    J: gx_state::journal::Journal,
    L: gx_state::journal::FullLog + ?Sized,
    G: crate::control::GameStore,
    C: gx_state::rng::ChanceSource,
>(
    cx: &mut crate::control::Ctx<'_, '_, J, L, G, C>,
) -> Result<(), crate::control::StepError> {
    let first = {
        let r = cx.g.regions();
        let bf = gx_state::zone::battlefield(r.n);
        let seg = gx_state::zone::segment(r.order, r.zones, r.index, bf);
        if seg.is_empty() {
            None
        } else {
            let mask = gx_state::facts::TURN_HISTORY.mask();
            seg.iter()
                .position(|&si| r.facts.get(usize::from(si)).is_some_and(|&x| x & mask != 0))
        }
    };
    if let Some(start) = first {
        clear_turn_history_slow(cx, start)?;
    }
    if cx.env.derive.prog.reads_arrivals() && !gx_state::mutant::on("arrivals-never-cleared") {
        clear_arrivals(cx)?;
    }
    Ok(())
}

#[cold]
#[inline(never)]
fn clear_turn_history_slow<
    J: gx_state::journal::Journal,
    L: gx_state::journal::FullLog + ?Sized,
    G: crate::control::GameStore,
    C: gx_state::rng::ChanceSource,
>(
    cx: &mut crate::control::Ctx<'_, '_, J, L, G, C>,
    start: usize,
) -> Result<(), crate::control::StepError> {
    let mask = gx_state::facts::TURN_HISTORY.mask();
    let mut batch: Option<u16> = None;
    let len = {
        let r = cx.g.regions();
        let bf = gx_state::zone::battlefield(r.n);
        gx_state::zone::segment(r.order, r.zones, r.index, bf).len()
    };
    for k in start..len {
        let found = {
            let r = cx.g.regions();
            let bf = gx_state::zone::battlefield(r.n);
            gx_state::zone::segment(r.order, r.zones, r.index, bf)
                .get(k)
                .and_then(|&si| {
                    let j = usize::from(si);
                    let w = r.facts.get(j).copied().unwrap_or(0);
                    if w & mask == 0 {
                        None
                    } else {
                        r.slots.get(j).map(|s| {
                            (
                                w,
                                gx_state::store::ObjRef {
                                    slot: si,
                                    incarnation: s.incarnation,
                                },
                            )
                        })
                    }
                })
        };
        let Some((w, obj)) = found else {
            continue;
        };
        let b = match batch {
            Some(id) => id,
            None => {
                let id = cx.batch()?;
                batch = Some(id);
                id
            }
        };
        for &(field, id) in &TURN_HISTORY_FLAGS {
            if get(w, field) != 0 {
                let ev = gx_state::event::Event::new(gx_state::event::EventKind::Undesignate, b)
                    .with_a(obj.to_u32())
                    .with_c(u32::from(id));
                cx.emit_with(&ev, &[])?;
            }
        }
    }
    Ok(())
}

/// Clears the saddled designation (CR 702.171b) on every battlefield permanent
/// that has it, as the cleanup step ends "until end of turn" effects (CR 514.2).
/// Emits nothing when no permanent is saddled.
#[inline]
pub fn clear_saddled<
    J: gx_state::journal::Journal,
    L: gx_state::journal::FullLog + ?Sized,
    G: crate::control::GameStore,
    C: gx_state::rng::ChanceSource,
>(
    cx: &mut crate::control::Ctx<'_, '_, J, L, G, C>,
) -> Result<(), crate::control::StepError> {
    use gx_state::facts::{self, id};
    // Engine point (CR 701.64b): wrong, it is a harnessed permanent that stops being one.
    let (mask, ends) = if gx_state::mutant::on("harnessed-ends-with-the-turn") {
        (facts::HARNESSED.mask(), id::HARNESSED)
    } else {
        (facts::SADDLED.mask(), id::SADDLED)
    };
    let any = {
        let r = cx.g.regions();
        let bf = gx_state::zone::battlefield(r.n);
        gx_state::zone::segment(r.order, r.zones, r.index, bf)
            .iter()
            .any(|&si| r.facts.get(usize::from(si)).is_some_and(|&x| x & mask != 0))
    };
    if any {
        clear_saddled_slow(cx, mask, ends)?;
    }
    Ok(())
}

#[cold]
#[inline(never)]
fn clear_saddled_slow<
    J: gx_state::journal::Journal,
    L: gx_state::journal::FullLog + ?Sized,
    G: crate::control::GameStore,
    C: gx_state::rng::ChanceSource,
>(
    cx: &mut crate::control::Ctx<'_, '_, J, L, G, C>,
    mask: u64,
    ends: u8,
) -> Result<(), crate::control::StepError> {
    let len = {
        let r = cx.g.regions();
        let bf = gx_state::zone::battlefield(r.n);
        gx_state::zone::segment(r.order, r.zones, r.index, bf).len()
    };
    let mut batch: Option<u16> = None;
    for k in 0..len {
        let found = {
            let r = cx.g.regions();
            let bf = gx_state::zone::battlefield(r.n);
            gx_state::zone::segment(r.order, r.zones, r.index, bf)
                .get(k)
                .and_then(|&si| {
                    let j = usize::from(si);
                    if r.facts.get(j).copied().unwrap_or(0) & mask == 0 {
                        return None;
                    }
                    r.slots.get(j).map(|s| gx_state::store::ObjRef {
                        slot: si,
                        incarnation: s.incarnation,
                    })
                })
        };
        let Some(obj) = found else {
            continue;
        };
        let b = match batch {
            Some(id) => id,
            None => {
                let id = cx.batch()?;
                batch = Some(id);
                id
            }
        };
        let ev = gx_state::event::Event::new(gx_state::event::EventKind::Undesignate, b)
            .with_a(obj.to_u32())
            .with_c(u32::from(ends));
        cx.emit_with(&ev, &[])?;
    }
    Ok(())
}

/// Clears [`gx_state::facts::ARRIVED`] (bits 61-63, id 53, `At::Graveyard`) on
/// every card in every seat's graveyard as the next turn begins (CR 500.4,
/// 514.2). Called only when [`Program::reads_arrivals`](gx_view::derive::Program::reads_arrivals)
/// holds, and emits nothing when no graveyard card carries a non-zero code.
#[cold]
#[inline(never)]
fn clear_arrivals<
    J: gx_state::journal::Journal,
    L: gx_state::journal::FullLog + ?Sized,
    G: crate::control::GameStore,
    C: gx_state::rng::ChanceSource,
>(
    cx: &mut crate::control::Ctx<'_, '_, J, L, G, C>,
) -> Result<(), crate::control::StepError> {
    let mask = gx_state::facts::ARRIVED.mask();
    let n = cx.g.regions().n;
    let mut batch: Option<u16> = None;
    for seat in 0..n {
        let gy = gx_state::zone::graveyard(seat);
        let len = {
            let r = cx.g.regions();
            gx_state::zone::segment(r.order, r.zones, r.index, gy).len()
        };
        for k in 0..len {
            let obj = {
                let r = cx.g.regions();
                gx_state::zone::segment(r.order, r.zones, r.index, gy)
                    .get(k)
                    .and_then(|&si| {
                        let j = usize::from(si);
                        (r.facts.get(j).copied().unwrap_or(0) & mask != 0)
                            .then(|| {
                                r.slots.get(j).map(|s| gx_state::store::ObjRef {
                                    slot: si,
                                    incarnation: s.incarnation,
                                })
                            })
                            .flatten()
                    })
            };
            let Some(obj) = obj else {
                continue;
            };
            let b = match batch {
                Some(id) => id,
                None => {
                    let id = cx.batch()?;
                    batch = Some(id);
                    id
                }
            };
            let ev = gx_state::event::Event::new(gx_state::event::EventKind::Undesignate, b)
                .with_a(obj.to_u32())
                .with_c(u32::from(gx_state::facts::id::ARRIVED));
            cx.emit_with(&ev, &[])?;
        }
    }
    Ok(())
}

/// How many permanents were tapped to crew `of` this turn (CR 702.122b): one row for each pair, which
/// stays when the creature leaves (CR 608.2h).
#[cold]
#[inline(never)]
fn crewed_by<B: ?Sized>(r: &gx_state::event::emit::Regions<'_, B>, of: u32) -> u32 {
    let rows = crate::marks::used_rows(r.links_free, r.links.len()).filter_map(|i| r.links.get(i));
    let tag = crate::trigger::link::tag(of);
    let theirs = rows.filter(|x| x.link == crate::marks::link::CREWED && x.value == tag);
    // Engine point (CR 608.2h): wrong, a creature that has left is not counted.
    let here = gx_state::mutant::on("crewed-by-those-still-there");
    let there = |x: &&gx_state::store::d05_cast_resolve::LinkedAbilityRecord| {
        !here
            || gx_state::store::resolve(r.slots, gx_state::store::ObjRef::from_u32(x.owner))
                .is_some()
    };
    theirs.filter(there).count() as u32
}

/// How many creatures `of` devoured as it entered (CR 702.82b): the mark goes at the next turn once the
/// permanent has left, so an ability still on the stack reads it (CR 608.2h).
#[cold]
#[inline(never)]
fn devoured<G: EmitStore + ?Sized>(g: &mut G, of: u32) -> u32 {
    let there = gx_state::store::ObjRef::from_u32(of);
    // Engine point (CR 608.2h): wrong, a permanent that has left devoured nothing.
    if gx_state::mutant::on("devoured-of-a-gone-one-is-none")
        && gx_state::store::resolve(g.regions().slots, there).is_none()
    {
        return 0;
    }
    crate::marks::link_value(g, of, crate::marks::link::DEVOUR).into()
}

/// `GET`, for the player `you`, of a property the facts word of `v` holds (CR 702.174, 702.112, 702.37,
/// 601.2a): gift promised or given, alternative cost paid, renowned, monstrous and
/// the zone cast from, of what crewed it (CR 702.122b) or it devoured (CR 702.82b), and its unlocked doors (CR 709.5c); `None` for any other property.
pub(crate) fn get_prop<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    v: u32,
    (p, hi): (u8, u8),
    you: u8,
) -> Option<u32> {
    use gx_prog::filter::prop;
    // CR 601.2a, 603.4: the zone the spell was cast from + 1, 0 when never cast
    // (or when `hi != 0` requires the controller to be the caster and `CAST_BY_OTHER` is set).
    if p == prop::CAST_FROM {
        if hi != 0 && gx_state::facts::get(of(g, group, v), gx_state::facts::CAST_BY_OTHER) != 0 {
            return Some(0);
        }
        return Some(cast_from(g, group, v, you) as u32);
    }
    if p == prop::CREWED_BY {
        return Some(crewed_by(&g.regions(), v));
    }
    if p == prop::DEVOURED {
        return Some(devoured(g, v));
    }
    if p == prop::DOORS {
        return Some(gx_state::facts::open_doors(of(g, group, v)));
    }
    let flag = matches!(
        p,
        prop::GIFT_PROMISED | prop::ALT_PAID | prop::RENOWNED | prop::MONSTROUS
    );
    if !flag && p != prop::GIFTED {
        return None;
    }
    let w = of(g, group, v);
    Some(if flag {
        flag_prop(w, p)
    } else {
        gifted(w, g.regions().n as u32)
    })
}
