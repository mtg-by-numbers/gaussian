//! `gx-core::control::cast::flash_for`: a card's own permission to be cast as though it had flash for
//! a surcharge (CR 601.3c, 702.8a: "You may cast this spell as though it had
//! flash if you pay {2} more to cast it"), a `FLASH_FOR` casting record.
//!
//! The listing offers such a card outside the window when its total with the
//! surcharge is payable ([`listed`]). The cast's frame remembers that it
//! needed the permission ([`super::flag::FLASH_FOR`], set as the cast begins, while
//! the card is still where it was cast from: by stage `TOTAL` it is on the
//! stack, so the window can no longer be read). Stage `TOTAL` and
//! `announce::x_max` add the surcharge only then ([`add`]): a cast inside
//! the window, or one another permission allows ([`super::flash::ok`]),
//! pays the printed cost.
//!
//! A record can have a part that is no mana instead ("if you behold a Dragon"): [`wanted`] while the card is
//! listed, [`leg`] as stage `COSTS` pays it.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use core::mem::offset_of;

use gx_prog::casting::{Casting, rider};
use gx_prog::spell::{Leg, Pips, Spell, Timing};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_view::derive::Program;

use super::flag::FLASH_FOR;
use super::{FLAGS, Listing, header_byte, main_phase, stack_empty};
use crate::control::{Ctx, FrameRef, GameStore, StepError};

/// The flash-for record of face `face` of `card`, if it has one.
fn record(prog: &dyn Program, (card, face): (u16, u8)) -> Option<&Casting> {
    if !prog.has_casting() {
        return None;
    }
    prog.casting(card, face).iter().find(|c| c.flash_for())
}

/// `p` added to `t`, pip by pip.
fn plus(t: &mut Pips, p: &Pips) {
    for (a, b) in t.iter_mut().zip(p) {
        *a = a.saturating_add(*b);
    }
}

/// Whether the timing of a sorcery-timed face without flash lets `seat` begin
/// it now (CR 117.1a, 601.3, 702.8a): sorcery timing or a permission to cast as
/// though it had flash ([`Listing::sorcery_ok`]; one that names the card in exile,
/// `origin::exile_rule`), else the face's own flash-for
/// record ([`listed`], filling `own`; asked only where `records`). The one
/// question for a cast from hand and from anywhere else.
pub(super) fn timely<
    'p,
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    (seat, slot): (u8, u16),
    card_face: (u16, u8),
    (records, spell): (bool, &Spell<'p>),
    own: &mut Option<Spell<'p>>,
) -> Result<bool, StepError> {
    let asked = super::flash::Asked {
        slot,
        card: card_face.0,
        face: card_face.1,
        down: None,
    };
    Ok(memo.sorcery_ok(cx, seat, asked)?
        || super::origin::exile_rule::flash(cx, seat, (slot, card_face.1))
        || (records && listed(cx, (seat, slot), card_face, spell, own)?))
}

/// Whether `rec` is a permission of this kind with a part that is no mana: few cards have one, and every listing asks.
#[inline]
pub(super) fn beside(rec: &Casting) -> bool {
    rec.flash_for() && rec.alt.kind != 0
}

/// The part, that is no mana, of the record's cost ([`Casting::alt`]), if it has one.
fn part_of(rec: &Casting) -> Option<Leg> {
    Some(rec.alt).filter(|l| l.kind != 0)
}

/// The part, that is no mana, which a cast of the card `(card, face)` in `slot` by `seat` would pay now to be cast as
/// though it had flash: `None` where it needs no such permission, so [`timely`] holds without it.
#[cold]
#[inline(never)]
pub(super) fn wanted<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    (seat, slot, card, face): (u8, u16, u16, u8),
    recs: &[Casting],
) -> Result<Option<Leg>, StepError> {
    let Some(l) = recs.iter().find(|c| c.flash_for()).and_then(part_of) else {
        return Ok(None);
    };
    let asked = super::flash::Asked {
        slot,
        card,
        face,
        down: None,
    };
    let free = memo.sorcery_ok(cx, seat, asked)?
        || super::origin::exile_rule::flash(cx, seat, (slot, face));
    Ok((!free).then_some(l))
}

/// The part, that is no mana, that the cast in frame `f` of the card in `slot` pays for the permission it used
/// (CR 601.2b, 601.2h, 601.3c).
pub(super) fn leg<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    slot: u16,
) -> Option<Leg> {
    // Engine point: the permission costs nothing beside mana.
    if cx.read(f.at as usize + FLAGS, 1) as u8 & FLASH_FOR == 0
        || gx_state::mutant::on("flash-for-part-unpaid")
    {
        return None;
    }
    let s = cx.g.regions().slots.get(usize::from(slot))?;
    let of = (s.card, s.face);
    record(cx.env.derive.prog, of).and_then(part_of)
}

/// The listing outside the sorcery-timing window (CR 601.3c): `true` when
/// face `face` of `card` has a flash-for record whose condition, if it has one
/// (`affinity::holds`), holds for `seat`, with `own` taking `spell`
/// with the surcharge added to its additional cost, so the pay test reads
/// the total the cast will lock.
fn listed<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    card_face: (u16, u8),
    spell: &Spell<'p>,
    own: &mut Option<Spell<'p>>,
) -> Result<bool, StepError> {
    if !cx.env.has_casting {
        return Ok(false);
    }
    let Some(rec) = record(cx.env.derive.prog, card_face) else {
        return Ok(false);
    };
    if !super::affinity::holds(cx, (seat, slot), card_face, rec)? {
        return Ok(false);
    }
    // CR 601.2b, 118.3: a part that cannot be paid cannot be chosen.
    if let Some(l) = part_of(rec) {
        let o = super::required_cost::slot_obj(cx, slot);
        if !super::required_cost::leg_payable(cx, o, seat, &l)?
            && !gx_state::mutant::on("flash-for-part-unasked")
        {
            return Ok(false);
        }
    }
    let mut s = *spell;
    plus(&mut s.additional, &rec.pips);
    *own = Some(s);
    Ok(true)
}

/// The frame flag a cast by `seat` of the card in `slot` as `face` starts
/// with: [`FLASH_FOR`] when it is a sorcery-timed spell without flash, the
/// window is shut, no other permission allows it ([`super::flash::ok`]) and
/// its face has a flash-for record (CR 601.3c, 702.8a); else 0. Read before
/// the card moves (CR 601.2a). `top` says that it is
/// cast by a permission over the library's top card that grants no keyword. A record with a condition was listed only while
/// it held, and is not read again.
pub(super) fn begin_flag<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
    top: bool,
) -> Result<u8, StepError> {
    if !cx.env.has_casting {
        return Ok(0);
    }
    let Some(card) = cx.g.regions().slots.get(usize::from(slot)).map(|s| s.card) else {
        return Ok(0);
    };
    let prog = cx.env.derive.prog;
    let sorcery = prog
        .spell(card, face)
        .is_some_and(|s| s.timing == Timing::Sorcery);
    if !sorcery
        || prog.face(card, face).keywords & gx_view::chars::kw::FLASH != 0
        || record(prog, (card, face)).is_none()
    {
        return Ok(0);
    }
    let open = header_byte(cx.g, offset_of!(SeatHeader, active)) == seat
        && stack_empty(cx.g)
        && main_phase(cx.g);
    // Engine point (CR 601.3): wrong, the card's own permission is used though another allows the cast.
    let alone = gx_state::mutant::on("own-flash-before-another-permission");
    if open
        || !alone
            && (super::flash::ok(cx, seat, (slot, card, face))?
                || super::origin::exile_rule::flash(cx, seat, (slot, face))
                || top && super::origin::top_permit::grant::flash(cx, seat, (slot, card, face))?)
    {
        return Ok(0);
    }
    Ok(FLASH_FOR)
}

/// As the cast of `o` with the frame's flags `fl` commits, the spell keeps that it was cast by its own permission alone
/// (`facts::OWN_FLASH`; CR 601.3), if its face has a rider that asks ([`rider::OWN_FLASH`]).
pub(super) fn note<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: gx_state::store::ObjRef,
    fl: u8,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    // Engine point (CR 307.5a): wrong, a cast at the time of a sorcery is marked too.
    let used = fl & FLASH_FOR != 0 || gx_state::mutant::on("own-flash-marks-every-cast");
    if !used || !prog.has_alt_riders() {
        return Ok(());
    }
    let slots = cx.g.regions().slots;
    let at = slots.get(usize::from(o.slot)).map(|s| (s.card, s.face));
    if at.is_none_or(|(card, face)| prog.alt_rider(card, face) != rider::OWN_FLASH) {
        return Ok(());
    }
    let b = cx.batch()?;
    let ev = Event::new(K::Designate, b)
        .with_a(o.to_u32())
        .with_seat(gx_state::event::SEAT_NONE)
        .with_c(u32::from(gx_state::facts::id::OWN_FLASH));
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// Adds the surcharge to the mana cost `base` of stack object `slot` when its
/// frame's flags `fl` say the cast used the permission (CR 601.2f: an
/// additional cost joins the total; 601.3c).
pub(super) fn add<G: EmitStore>(g: &mut G, prog: &dyn Program, slot: u16, fl: u8, base: &mut Pips) {
    if fl & FLASH_FOR == 0 || gx_state::mutant::on("flash-for-surcharge-unpaid") {
        return;
    }
    let Some(cf) = g
        .regions()
        .slots
        .get(usize::from(slot))
        .map(|s| (s.card, s.face))
    else {
        return;
    };
    if let Some(rec) = record(prog, cf) {
        plus(base, &rec.pips);
    }
}
