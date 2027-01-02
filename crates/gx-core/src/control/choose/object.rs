//! `gx-core::control::choose::object`: the object family's `Choose` kind
//! ([`super::kind::OBJECT`]): the permanent a seat picks for `CHOOSE_OBJ`
//! (CR 701.21, 101.4), or the card it picks from its own hand for
//! `CHOOSE_HAND` ([`super::kind::HAND_ZONE`], CR 608.2d), or from its own
//! graveyard ([`super::kind::GRAVE_ZONE`], CR 608.2d, 400.3).
//!
//! `CHOOSE_OBJ` and `CHOOSE_HAND` (`exec::choice`) suspend the `Resolve`
//! frame and `exec::choice::object_resolve` pushes a frame of this kind
//! above it. Like the library kind it keeps a second slot bitset after the
//! pick set, the **candidates**, which [`begin`] marks once, when the choice
//! is posed: every battlefield permanent (or, for a from-hand or from-graveyard choice, every
//! card of the chooser's hand) that passes the filter tested against the
//! spell or ability's controller (`ctx.controller`, CR 109.5: "you" is the
//! spell or ability's controller). [`member`] then restricts each choosing
//! seat to the marked permanents it controls (phased in), or to the marked
//! cards of its own hand.
//!
//! With the frame's APNAP bit every live seat chooses, the active seat
//! first (CR 101.4); the picks are held and delivered once, whole, into set
//! register `reg` of the destination `Resolve` frame ([`deliver_picks`]),
//! so a following batch moves them together. A seat that left delivers no
//! pick (CR 800.4a); a seat with no candidate picks nothing.
//!
//! Cost: one `pf::test` per battlefield slot when the choice is posed.

use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::op::Opcode;
use gx_prog::spell::leg;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, status};
use gx_view::chars;
use gx_view::derive::{Buffer, View, ViewId};

use super::{CKIND, DEST, Pick, REG, SET, byte, set_bytes};
use crate::control::activate::{SLOT_WORDS, costs};
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError};

/// The kind's picks are objects, not answers.
pub(super) const ANSWERS: bool = false;

/// Unused: the table's slot test has no frame. `choose::open_marked` asks
/// [`member`] for this kind instead.
pub(super) fn candidate<G: EmitStore>(g: &mut G, v: &View<'_>, seat: u8, i: usize) -> bool {
    let _ = (g, v, seat, i);
    false
}

/// The seat whose graveyard a from-graveyard choice of `seat` reads: its own.
/// Engine point (CR 702.66a): the next seat's, so delve exiles from the wrong
/// player's graveyard. Debug builds only.
#[inline(always)]
fn yard_seat<G: EmitStore>(g: &mut G, seat: u8) -> usize {
    if gx_state::mutant::on("delve-from-next-graveyard") {
        return (usize::from(seat) + 1) % g.regions().n.max(1);
    }
    usize::from(seat)
}

/// The own zone of a from-hand or from-graveyard choice at `at`
/// ([`kind::HAND_ZONE`], [`kind::GRAVE_ZONE`]) for `seat`: its candidates are
/// cards there, not the permanents it controls. `None` for a permanent choice.
fn own_zone<G: EmitStore>(g: &mut G, at: usize, seat: u8) -> Option<u8> {
    let ck = byte(g, at + CKIND);
    if ck & super::kind::GRAVE_ZONE != 0 {
        Some(zone::graveyard(yard_seat(g, seat)))
    } else if ck & super::kind::HAND_ZONE != 0 {
        Some(zone::hand(usize::from(seat)))
    } else {
        None
    }
}

/// Whether the choice whose kind byte is `ckind` is among the cards a set
/// register holds ([`super::kind::SET_ZONE`]): its candidates are those cards
/// wherever they lie in a graveyard (CR 608.2c, 400.3), not only in the
/// chooser's own, or in exile (the cards exiled with a source, CR 607.2a).
fn among_graveyards(ckind: u8) -> bool {
    // Wrong on purpose under a mutant: only the chooser's own graveyard.
    ckind & super::kind::SET_ZONE == super::kind::SET_ZONE
        && !gx_state::mutant::on("choose-among-own-graveyard")
}

/// Marks the cards of every graveyard and of exile as asked, beside `ask`
/// (CR 400.3, 607.2a).
fn add_graveyards<G: EmitStore>(g: &mut G, ask: &mut [u64]) {
    let n = g.regions().n;
    for z in (0..n).map(zone::graveyard).chain([zone::exile(n)]) {
        let more = asked(g, None, z);
        ask.iter_mut().zip(more).for_each(|(w, m)| *w |= m);
    }
}

/// Whether slot `i` is a candidate of the frame at `at` for `seat`: marked
/// by [`begin`], then either in the seat's hand (a from-hand choice) or on
/// the battlefield, phased in (CR 702.26b) and controlled by `seat` (layer
/// 2's controller from `v`, CR 613.1b).
pub(crate) fn member<G: EmitStore>(g: &mut G, v: &View<'_>, at: usize, seat: u8, i: usize) -> bool {
    let s = g.regions().slots.len();
    let marked = byte(g, at + SET + set_bytes(s) + i / 8) & (1 << (i % 8)) != 0;
    // A source-of-damage choice (CR 609.7a) marked its own zones.
    if super::mixed::is_source(g, at) {
        return marked;
    }
    // A hand-of-owner mixed choice (`CHOOSE_OBJS`, CR 608.2d, 701.9a) offers
    // the marked cards in that owner's hand.
    if let Some((owner, yard)) = super::mixed::hand_owner(g, at) {
        let owner = usize::from(owner);
        return marked
            && g.regions().slots.get(i).is_some_and(|sl| {
                sl.zone == zone::hand(owner) || (yard && sl.zone == zone::graveyard(owner))
            });
    }
    // A mixed choice (`CHOOSE_OBJS`) offers the marked permanents of every
    // controller (CR 701.34a); a sacrifice payment only the payer's own (CR
    // 701.21a).
    if super::mixed::is(g, at) {
        // Engine point (CR 701.21a): wrong, a payer sacrifices a permanent
        // another player controls.
        let own_only =
            super::mixed::is_pay(g, at) && !gx_state::mutant::on("payment-picks-taken-permanent");
        let r = g.regions();
        return marked
            && r.slots.get(i).is_some_and(|sl| {
                sl.zone == zone::battlefield(r.n) && sl.status & status::PHASED_OUT == 0
            })
            && (!own_only || chars::get(v, i).is_some_and(|e| e.controller() == seat));
    }
    if among_graveyards(byte(g, at + CKIND)) {
        let n = g.regions().n;
        return marked
            && g.regions().slots.get(i).is_some_and(|sl| {
                sl.zone == zone::exile(n) || (0..n).any(|s| sl.zone == zone::graveyard(s))
            });
    }
    if let Some(own) = own_zone(g, at, seat) {
        return marked && g.regions().slots.get(i).is_some_and(|sl| sl.zone == own);
    }
    let r = g.regions();
    let Some(sl) = r.slots.get(i).filter(|_| marked) else {
        return false;
    };
    // Marked in the hand too: "behold a Dragon", a permanent they control or a card there (CR 701.4a).
    if sl.zone == zone::hand(usize::from(seat)) {
        return true;
    }
    sl.zone == zone::battlefield(r.n)
        && sl.status & status::PHASED_OUT == 0
        && chars::get(v, i).is_some_and(|e| e.controller() == seat)
}

/// The row an object pick of `seat` becomes at a destination of kind
/// `dest`: none, an object pick is delivered whole ([`deliver_picks`]).
pub(super) fn pick_row(dest: FrameKind, seat: u8, o: ObjRef) -> Result<Event, StepError> {
    let _ = (seat, o);
    Err(StepError::Unbuilt(dest))
}

/// Hands `seat`'s answer to the destination: none, the picks are objects.
pub(super) fn deliver<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    seat: u8,
    reg: u8,
    pick: Pick,
) -> Result<(), StepError> {
    let _ = (seat, reg, pick);
    let d = cx.frame(dest).ok_or(StepError::BadFrame(dest))?;
    Err(StepError::Unbuilt(d.kind))
}

/// The slots a pick list asks its filter of, as a set: the cards of zone
/// `field`, from the zone's own list, or with `sources` (the program) every object of the zones
/// a source of damage is in (CR 120.7, 609.7a).
fn asked<G: EmitStore>(
    g: &mut G,
    sources: Option<&dyn gx_view::derive::Program>,
    field: u8,
) -> [u64; SLOT_WORDS / 2] {
    let mut ask = [0u64; SLOT_WORDS / 2];
    let r = g.regions();
    let mut note = |i: usize| {
        if let Some(w) = ask.get_mut(i / 64) {
            *w |= 1 << (i % 64);
        }
    };
    if let Some(prog) = sources {
        let all = r.slots.iter().enumerate();
        all.filter(|(_, sl)| super::mixed::source_zone(sl, r.n))
            .for_each(|(i, _)| note(i));
        // CR 609.7a: any object an object on the stack refers to, even one
        // that has left the zone it was in.
        let refs = super::mixed::Refs::new(&r, prog);
        super::mixed::referred(&refs).for_each(&mut note);
    } else {
        let held = zone::segment(r.order, r.zones, r.index, field);
        for &i in held {
            // CR 108.2: a copy or token off the battlefield and stack is no card.
            if r.slots
                .get(usize::from(i))
                .is_some_and(|sl| !zone::no_card(sl, r.n))
            {
                note(usize::from(i));
            }
        }
    }
    ask
}

/// Fills what `fcx` reads of a choice for the ability the resolve frame at `dest`
/// resolves (CR 607.2), or for its source when `dest` is no such frame.
fn fill_chosen<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    fcx: &mut FilterCx,
    dest: u16,
) {
    let q = match cx.frame(dest).filter(|d| d.kind == FrameKind::Resolve) {
        Some(d) => cx.read(usize::from(d.at) + super::super::resolve::OBJ, 4) as u32,
        None => 0,
    };
    crate::chosen::fill_ability(cx.g, fcx, q);
}

/// Marks the candidates of the frame at `at`: the battlefield permanents
/// that pass `f`, tested against the spell or ability's controller `ctl`
/// (`ctx.controller`, CR 109.5: "you" is the spell or ability's controller)
/// and `source`, while [`member`] restricts each seat to the permanents it
/// controls, or to its own hand for a from-hand choice.
pub(crate) fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    seat: u8,
    f: &pf::Filter,
    (source, x): (u32, i16),
    ctl: u8,
    own: u8,
) -> Result<(), StepError> {
    cx.pull(ViewId::Chars)?;
    let s = cx.g.regions().slots.len();
    let base = usize::from(at) + SET + set_bytes(s);
    let prog = cx.env.derive.prog;
    let field = field_of(cx.g, seat, own);
    // CR 120.7, 609.7a: a source of damage may be a permanent, a spell on the
    // stack or an object of the command zone.
    let sources = own & super::kind::SOURCE_ZONES != 0;
    let fcx = choice_fcx(cx, at, f, (source, x), ctl);
    let mut ask = asked(cx.g, sources.then_some(prog), field);
    // CR 608.2c, 400.3: a choice among the cards a set register holds reads
    // every graveyard, as its picks may lie in any of them.
    if among_graveyards(own) {
        add_graveyards(cx.g, &mut ask);
    }
    for (k, mut left) in ask.into_iter().enumerate() {
        let mut word = 0u64;
        while left != 0 {
            let i = 64 * k + left.trailing_zeros() as usize;
            left &= left - 1;
            let hit = passes_slot(cx, f, &fcx, prog, i);
            word |= u64::from(hit) << (i % 64);
        }
        // Only a choice of a source is read again (`mixed::again`): its marks go as well.
        if word != 0 || sources && cx.read(base + 8 * k, 8) != 0 {
            cx.set(base + 8 * k, 8, word)?;
        }
    }
    super::departed::mark(cx, at, sources, (f, &fcx))
}

/// The filter context of the choice posed by the resolve frame at `dest`: what
/// [`begin`] and [`posed_offers`] test each slot with.
fn choice_fcx<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    f: &pf::Filter,
    (source, x): (u32, i16),
    ctl: u8,
) -> FilterCx {
    let prog = cx.env.derive.prog;
    let attached = if f.reads_attached() {
        crate::trigger::attached_of(cx.g.regions().slots, source)
    } else {
        0
    };
    let mut fcx = FilterCx {
        controller: ctl,
        // CR 115.1c: the seats in the game, read by a per-seat control test.
        seats: cx.seats() as u8,
        source,
        attached,
        source_card: if f.reads_source_card() {
            crate::act::lki::source_card_for_resolving(cx.g, source)
        } else {
            0
        },
        protector: crate::chosen::protector_cx(cx.g, f, source),
        // CR 510.2: the source's damage seats, read only for the history atom.
        mark: crate::target::mark_of(cx.g, f, source),
        // CR 107.3a: the X the resolving spell or ability announced.
        x,
        ..FilterCx::default()
    };
    crate::filter_cx::fill_names(cx.g, &cx.d.view(), prog, f, &mut fcx, 0);
    let dest = cx.read(at as usize + DEST, 2) as u16;
    // CR 607.2: the ability's source's own choice, read only for an atom that
    // asks for it.
    if f.reads_chosen() {
        fill_chosen(cx, &mut fcx, dest);
    }
    // CR 608.2h: the values the routine computed before the choice.
    crate::filter_cx::regs::fill_frame(cx, &mut fcx, f, dest);
    fcx
}

/// Whether slot `i` passes the choice's filter `f` under `fcx`.
fn passes_slot<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: &pf::Filter,
    fcx: &FilterCx,
    prog: &dyn gx_view::derive::Program,
    i: usize,
) -> bool {
    let v = cx.d.view();
    let shared = crate::filter_cx::shared::bit(f, cx.g, (&v, prog), (i, fcx)); // CR 109.3
    let r = cx.g.regions();
    r.slots.get(i).is_some_and(|sl| {
        let o = ObjRef {
            slot: i as u16,
            incarnation: sl.incarnation,
        };
        chars::get(&v, i).is_some_and(|e| {
            let mut c = chars::candidate(prog, &e, o.to_u32(), f, Some(sl));
            if f.reads_defender() {
                c.defender = crate::control::combat::defender_code(&r, &v, i, fcx.controller, f);
                c.blocked_by = crate::control::combat::blocked_by_bits(&r, f, o.to_u32(), fcx, 0);
            }
            crate::facts::fill_turn_history(&mut c, f, &r, i);
            crate::facts::fill_damage_pair(&mut c, f, &r, fcx, o.to_u32());
            // CR 122.1: the count of counters on the object.
            chars::fill_counters(&mut c, f, r.counter_spill, Some(sl));
            let st = (&*r.slots, &*r.counter_spill);
            chars::fill_worn(&mut c, f, (&v, prog), st, (i, fcx.controller));
            let texts = (v.chars_spill, &*r.patches);
            chars::fill_face(&mut c, f, (texts, prog), Some(sl), &e); // CR 702.29b, 702.51a
            c.worn |= shared;
            pf::test(f, &c, fcx)
        })
    })
}

/// Whether the pending `Choose` frame at `at` offers slot `i` by its own filter: `Some(true)` when
/// the slot passes the filter that marked its candidates, `Some(false)` when it does not, `None`
/// for a frame that is no plain object choice or whose filter cannot be read.
pub(crate) fn posed_offers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    i: usize,
) -> Result<Option<bool>, StepError> {
    let ck = byte(cx.g, usize::from(at) + CKIND);
    if ck & 0x0f != super::kind::OBJECT || ck & super::MIXED != 0 {
        return Ok(None);
    }
    cx.pull(ViewId::Chars)?;
    let dest = cx.read(usize::from(at) + DEST, 2) as u16;
    let Some(res) = cx.frame(dest).filter(|d| d.kind == FrameKind::Resolve) else {
        return Ok(None);
    };
    let Some(last) = res.pc.checked_sub(1) else {
        return Ok(None);
    };
    let posed = crate::exec::choice::posed_filter(cx, res, last, Opcode::ChooseObj)
        .or_else(|| crate::exec::choice::posed_filter(cx, res, last, Opcode::ChooseHand));
    let Some((f, source, ctl, x)) = posed else {
        return Ok(None);
    };
    let fcx = choice_fcx(cx, at, &f, (source, x), ctl);
    let prog = cx.env.derive.prog;
    Ok(Some(passes_slot(cx, &f, &fcx, prog, i)))
}

/// The zone whose cards `seat` chooses among: a from-hand or from-graveyard choice (`own`, the
/// frame's zone bit) marks the chooser's own cards there (CR 608.2d, 400.3).
fn field_of<G: EmitStore>(g: &mut G, seat: u8, own: u8) -> u8 {
    if own & super::kind::GRAVE_ZONE != 0 {
        zone::graveyard(yard_seat(g, seat))
    } else if own & super::kind::HAND_ZONE != 0 {
        zone::hand(usize::from(seat))
    } else {
        zone::battlefield(g.regions().n)
    }
}

/// The kind of cost that makes the move of `cause`, for the test that a cost asks (`activate::costs::pick::cant_give`).
const fn as_cost(cause: Cause) -> Option<u8> {
    match cause {
        Cause::Sacrifice => Some(leg::SACRIFICE),
        Cause::Discard => Some(leg::DISCARD),
        Cause::Exile => Some(leg::MOVE_EXILE),
        _ => None,
    }
}

/// Whether the sacrifice, discard or exile (`cause`) of the object in slot `i` can't happen (CR 614.17b). Expects
/// `Chars` pulled.
pub(crate) fn cant_move<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    cause: Cause,
    i: usize,
) -> bool {
    let owner = cx.g.regions().slots.get(i).map_or(0, |sl| sl.owner());
    as_cost(cause).is_some_and(|k| costs::cant_give(cx, (k, 1), i, (owner, costs::Whose::Now)))
}

/// Takes the mark off each candidate of the frame at `at` for which `drop` returns true.
/// When `keep_if_empty` is true and no candidate would remain, leaves the candidate list as it was.
fn prune_candidates<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    keep_if_empty: bool,
    mut drop: impl FnMut(&mut Ctx<'_, '_, J, L, G, C>, usize) -> Result<bool, StepError>,
) -> Result<(), StepError> {
    let s = cx.g.regions().slots.len();
    let words = s.div_ceil(64);
    let base = usize::from(at) + SET + set_bytes(s);
    let mut kept = [0u64; SLOT_WORDS / 2];
    let mut any = false;
    for (k, cell) in kept.iter_mut().take(words).enumerate() {
        let marked = cx.read(base + 8 * k, 8);
        let (mut left, mut word) = (marked, marked);
        while left != 0 {
            let bit = left.isolate_lowest_one();
            left ^= bit;
            if drop(cx, 64 * k + bit.trailing_zeros() as usize)? {
                word ^= bit;
            }
        }
        any |= word != 0;
        *cell = word;
    }
    if keep_if_empty && !any {
        return Ok(());
    }
    for (k, &word) in kept.iter().take(words).enumerate() {
        if word != cx.read(base + 8 * k, 8) {
            cx.set(base + 8 * k, 8, word)?;
        }
    }
    Ok(())
}

/// Takes the mark off each candidate of the frame at `at` whose sacrifice, discard or exile (`cause`) can't happen
/// (CR 608.2d, 614.17b).
pub(crate) fn leave_out_forbidden<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    cause: Cause,
) -> Result<(), StepError> {
    if !as_cost(cause).is_some_and(|k| costs::gives_watched(cx, k)) {
        return Ok(());
    }
    prune_candidates(cx, at, false, |cx, i| Ok(cant_move(cx, cause, i)))
}

/// Takes the mark off each candidate of the frame at `at` that an effect forbids to enter the
/// battlefield under `seat` with `flags` (CR 608.2d, 101.2, 614.17), and each Aura that could enchant
/// nothing there, or not the host `onto` names (CR 303.4g, 303.4i). When `keep_if_empty` is
/// true and the choice has a minimum above 0, leaving no candidate would divert cards meant for
/// the battlefield into "the rest", so the list is kept as it was.
pub(crate) fn leave_out_cant_enter<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    seat: u8,
    flags: u16,
    (keep_if_empty, onto): (bool, crate::exec::Onto),
) -> Result<(), StepError> {
    let keep_if_empty = keep_if_empty && byte(cx.g, usize::from(at) + super::MIN) > 0;
    prune_candidates(cx, at, keep_if_empty, |cx, i| {
        crate::exec::entering_barred(cx.g, cx.d, &mut cx.env.derive, (i, seat, flags), onto)
            .map_err(|e| crate::control::act_error(e.into(), StepError::Derive))
    })
}

/// Takes the mark off each candidate of the frame at `at` that cannot have counters of `counter_id`
/// put on it (CR 608.2d, 101.2, 614.17b).
pub(crate) fn leave_out_cant_counters<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    counter_id: u8,
) -> Result<(), StepError> {
    if gx_state::mutant::on("cant-have-counters-offered") {
        return Ok(());
    }
    cx.pull(ViewId::ReplIndex)?;
    let has_cant = gx_view::repl_index::read(&*cx.d)
        .map_err(|_| StepError::Derive)?
        .has_cant(gx_state::event::EventKind::AddCounters);
    if !has_cant {
        return Ok(());
    }
    prune_candidates(cx, at, false, |cx, i| {
        let Some(sl) = cx.g.regions().slots.get(i).copied() else {
            return Ok(false);
        };
        let obj = ObjRef {
            slot: i as u16,
            incarnation: sl.incarnation,
        }
        .to_u32();
        let ev = gx_state::event::Event::new(gx_state::event::EventKind::AddCounters, 0)
            .with_a(obj)
            .with_c(u32::from(counter_id) | (1u32 << 8));
        crate::replace::barred(cx.g, cx.d, &mut cx.env.derive, (&ev, &[]))
            .map_err(|e| crate::control::act_error(e.into(), StepError::Derive))
    })
}

/// Marks slot `i` a candidate of the frame at `at`: a pick list a rule poses
/// itself, with no filter (delve's graveyard cards, CR 702.66a).
pub(crate) fn mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    i: u16,
) -> Result<(), StepError> {
    let i = usize::from(i);
    let b = usize::from(at) + SET + set_bytes(cx.g.regions().slots.len()) + i / 8;
    let v = byte(cx.g, b);
    cx.set(b, 1, u64::from(v | 1 << (i % 8)))
}

/// Keeps only the candidates of the frame at `at` that set register `reg` of
/// the `Resolve` frame at `dest` holds (CR 608.2c: "from among the cards
/// milled this way").
pub(crate) fn within_set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    dest: u16,
    reg: u8,
) -> Result<(), StepError> {
    use gx_state::event::emit::set_tail;
    use gx_state::store::d04_control_stack::FrameResolve;
    let s = cx.g.regions().slots.len();
    let base = usize::from(at) + SET + set_bytes(s);
    let held = usize::from(dest) + FrameResolve::SIZE + set_tail::SETS + usize::from(reg) * (s / 8);
    for w in (0..s / 8).step_by(8) {
        let (cand, has) = (cx.read(base + w, 8), cx.read(held + w, 8));
        if cand & !has != 0 {
            cx.set(base + w, 8, cand & has)?;
        }
    }
    Ok(())
}

/// Delivers every seat's picks at once into set register `reg` of the
/// destination `Resolve` frame, or, to a `Cast` frame (delve's pick list,
/// CR 702.66a), stages each picked card's exile row and returns how many, for
/// one batch after the pop; any other destination is `Unbuilt`. A pick
/// of a seat that left since (CR 800.4a) was never a permanent of a live
/// seat: its cards left with it.
pub(super) fn deliver_picks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<usize, StepError> {
    let at = f.at as usize;
    let dest = cx.read(at + DEST, 2) as u16;
    let reg = byte(cx.g, at + REG);
    let to = cx.frame(dest).ok_or(StepError::BadFrame(dest))?;
    let kind = to.kind;
    // A crew, saddle or teamwork list (CR 702.122a, 702.171a, 702.194a): one batch of taps.
    if kind == FrameKind::Activate
        || kind == FrameKind::Cast && to.pc == crate::control::cast::stage::COSTS
    {
        return crate::control::activate::power::rows(cx, at);
    }
    if kind == FrameKind::Cast {
        let (s, n) = (cx.g.regions().slots.len(), cx.g.regions().n);
        let mut rows = 0;
        for i in 0..s {
            if !super::picked_slot(cx.g, at, i) {
                continue;
            }
            let Some(inc) = cx.g.regions().slots.get(i).map(|sl| sl.incarnation) else {
                continue;
            };
            let o = ObjRef {
                slot: i as u16,
                incarnation: inc,
            };
            crate::control::step::stage(cx, rows, crate::control::cast::delve::exile_row(o, n))?;
            rows += 1;
        }
        crate::control::cast::delve::paid(cx, dest, rows as u8)?;
        return Ok(rows);
    }
    // "You may choose not to untap" (CR 502.3): one batch of what does untap.
    if kind == FrameKind::Step {
        return crate::control::step::untap::rows_but(cx, at);
    }
    if kind != FrameKind::Resolve {
        return Err(StepError::Unbuilt(kind));
    }
    // A mixed choice (`CHOOSE_OBJS`) keeps its permanents in set register 0
    // and delivers its seats as a mask into `reg`; a seats-only mixed choice
    // (`CHOOSE_SEAT`) skips set register 0 and delivers only the seat mask.
    if super::mixed::is(cx.g, at) {
        if !super::mixed::is_seats_only(cx.g, at) {
            crate::control::resolve::put_set(cx, dest, super::mixed::SET_REG, Some(at + SET))?;
        }
        return super::mixed::deliver_seats(cx, at, dest, reg).map(|()| 0);
    }
    crate::control::resolve::put_set(cx, dest, reg, Some(at + SET)).map(|()| 0)
}
