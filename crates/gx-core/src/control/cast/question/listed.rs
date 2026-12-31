//! `gx-core::control::cast::question::listed`: a cast that is not begun yet, its total and its own
//! cost read into a question for the payment judge (CR 601.2b, 601.2f, 118.8).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::casting::flag as record;
use gx_prog::spell::{Leg, Spell};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::super::question::{Asked, Skip, left};
use super::super::super::{Ctx, GameStore, admit, commander};
use super::super::costmods::eased::Price;
use super::super::{convoke, costmods, mode_cost, on_stack, origin, required_cost, total};

/// Casting records that are another way to cast the card: they only add to what can be paid.
const OTHER_WAY: u32 = record::FLASHBACK
    | record::ALTERNATIVE
    | record::RETRACE
    | record::JUMP_START
    | record::ESCAPE
    | record::YARD_COST;

/// The cast of face `face` of the card in `slot`, where it is, its cost paid the `way`-th way, at
/// the price that targets like `price` make, if the caller says; with `moved`, what its own cost
/// takes is read once the card is on the stack (CR 601.2a, 601.2h); `told`, the caller knows the total,
/// the cost of a mode in it (CR 700.2h).
pub(in crate::control) fn listed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    ((slot, face), way, (moved, told)): ((u16, u8), u8, (bool, bool)),
    price: Option<Price>,
    a: &mut Asked,
) -> Result<(), Skip> {
    let prog = cx.env.derive.prog;
    let s = cx.g.regions().slots.get(usize::from(slot)).copied();
    let s = s.ok_or(Skip::NoPlay)?;
    let (card, (hand, _, command)) = (s.card, super::cast_from(cx.g, seat, slot, a));
    if !hand && !command && cx.env.cost_for.is_none() && super::elsewhere_unasked() {
        return Err(Skip::Special);
    }
    let recs = prog.casting(card, face);
    let spell = prog.spell(card, face).ok_or(Skip::NoPlay)?;
    let special = record::FLASH_FOR | record::PER_TARGET;
    if recs.iter().any(|c| c.flags & special != 0)
        || (cx.env.has_mode_costs
            && mode_cost::face(prog, card, face)
            && !(told && prog.flex_pips(card, face).is_empty()))
        || prog.face(card, face).no_cost
    {
        return Err(Skip::Special);
    }
    if recs.iter().any(|c| c.flags & OTHER_WAY != 0) {
        a.left |= left::WAY;
    }
    let mut spell = spell;
    a.add_symbols(prog.flex_pips(card, face).iter().copied(), &mut spell.cost)?;
    // CR 601.2b, 118.8: a choice of costs is paid one way, and there is one way without a choice.
    match required_cost::nth_way(recs, way) {
        Some(c) => {
            for (p, m) in spell.additional.iter_mut().zip(c.pips) {
                *p = p.saturating_add(m);
            }
        }
        None if way == 0 => {}
        None => return Err(Skip::NoPlay),
    }
    let own = required_cost::leg_of(prog, cx.g, (slot, face), way);
    let tax = if command {
        commander::tax(cx.g, slot)
    } else {
        0
    };
    priced(
        cx,
        seat,
        (slot, card, face),
        (&spell, tax, price),
        (&[own], moved),
        a,
    )
    .map(|_| ())
}

/// The cast of `spell`, face `face` of the card in `slot`, whose cost is that of the way it is cast, with
/// the additional cost that is paid beside it (CR 118.8, 118.9d; `way` as [`required_cost::leg_of`] has
/// it), at the price `price` that targets make. Says what the board grants it to help to pay with
/// ([`beside`]).
pub(in crate::control) fn spell<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    (spell, price, way): (&Spell<'_>, Price, u8),
    a: &mut Asked,
) -> Result<u8, Skip> {
    let own = required_cost::leg_of(cx.env.derive.prog, cx.g, (slot, face), way);
    let id = (slot, card, face);
    // A creature spell with none of its card's costs: what the board helps it with is not read (CR 708.4).
    if way == required_cost::DOWN {
        let down = Some(cx.env.derive.prog.face_down_profile(card));
        let grants = total_of(cx, seat, id, (spell, 0, Some(price)), down, a)?;
        return if grants == 0 {
            Ok(0)
        } else {
            Err(Skip::Special)
        };
    }
    priced(cx, seat, id, (spell, 0, Some(price)), (&[own], false), a)
}

/// The prices that targets could make of a cast of face `face` of the card in `slot`, and whether one could
/// make it cost more (CR 601.2c, 601.2f); `None` where they are not all known.
pub(in crate::control) fn prices<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
) -> Result<Option<(impl Iterator<Item = Price> + use<J, L, G, C>, bool)>, Skip> {
    let mut mods = costmods::Active::NONE;
    costmods::Active::collect(cx, seat, &mut mods)?;
    let all = costmods::eased::prices(cx, &mods, (seat, slot, card, face));
    Ok(all.map(|p| (p.into_iter().flatten(), mods.by_targets().0)))
}

/// What the spell in `slot`, now on the stack, takes and has beside mana: its additional cost, and the
/// permanents that help to pay (CR 601.2h, 702.51a, 702.126a); `grants` and `way` as [`spell`] has them.
pub(in crate::control) fn beside<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (id, way): ((u16, u16, u8, u8), u8),
    a: &mut Asked,
) -> Result<(), Skip> {
    let own = required_cost::leg_of(cx.env.derive.prog, cx.g, (id.0, id.2), way);
    let o = at(cx.g, id.0);
    for l in [own, origin::ruled::beside(cx, id.0)].iter().flatten() {
        super::own(cx, seat, o, l, a)?;
    }
    if way == required_cost::DOWN {
        return Ok(());
    }
    helped(cx, seat, id, &[own], a)
}

/// Adds the permanents that help to pay for the spell in `slot` (CR 702.51a,
/// 702.126a, 701.67a): `grants` as [`spell`] says, `own` the parts of its cost that are no mana.
fn helped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face, grants): (u16, u16, u8, u8),
    own: &[Option<Leg>],
    a: &mut Asked,
) -> Result<(), Skip> {
    let tp = convoke::TapPay::of(cx.env.derive.prog, (card, face), true, grants);
    let tp = own.iter().fold(tp, |t, l| t.with(l.as_ref()));
    super::help(cx, seat, (slot, tp), a)
}

/// The total of `spell`, `tax` more, as `costmods::pays_with` locks it (CR 601.2f, 903.8, 118.7),
/// the parts `own` of its cost, read with the card on the stack if `moved`, and what helps to pay it; says
/// what the board grants it for that.
pub(super) fn priced<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    (spell, tax, price): (&Spell<'_>, u8, Option<Price>),
    (own, moved): (&[Option<Leg>], bool),
    a: &mut Asked,
) -> Result<u8, Skip> {
    let id = (slot, card, face);
    let grants = total_of(cx, seat, id, (spell, tax, price), None, a)?;
    let more = origin::ruled::beside(cx, slot);
    if more.is_some() || own.iter().any(Option::is_some) {
        let mut read = |cx: &mut Ctx<'_, '_, J, L, G, C>| {
            let o = at(cx.g, slot);
            let mut legs = own.iter().flatten().chain(more.as_ref());
            legs.try_for_each(|l| super::own(cx, seat, o, l, a))
        };
        // Engine point (wrong): what the cost takes is read with the card still in the hand.
        if moved && !gx_state::mutant::on("listing-judge-own-cost-in-hand") {
            let there = on_stack::with(cx, (slot, seat, face), read)?;
            there.ok_or(Skip::NoPlay)??;
        } else {
            read(cx)?;
        }
    }
    helped(cx, seat, (slot, card, face, grants), own, a).map(|()| grants)
}

/// The total alone of [`priced`], for a face-down spell of profile `down` too; says what the board grants the spell.
fn total_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    (spell, tax, price): (&Spell<'_>, u8, Option<Price>),
    down: Option<u8>,
    a: &mut Asked,
) -> Result<u8, Skip> {
    let mut mods = costmods::Active::NONE;
    costmods::Active::collect(cx, seat, &mut mods)?;
    let (more, less) = mods.by_targets();
    if more && !a.spares {
        return Err(Skip::Special);
    }
    if less && price.is_none() {
        a.left |= left::TARGET;
    }
    let (hits, by) = price.unwrap_or_default();
    mods.hits = hits;
    // CR 107.3a: X once for each `{X}`.
    let more = tax.saturating_add(a.x.saturating_mul(spell.x));
    let base = total::with_generic(spell.cost, more);
    let off = if let Some(by) = by {
        by
    } else if cx.env.has_casting {
        origin::listed_reduction(cx, seat, slot, (card, face))?
    } else {
        [0; 8]
    };
    let id = (slot, card, face);
    let (inc, red, only, grants) = costmods::apply_active(cx, Some(&mods), seat, id, down, off);
    let t = crate::cost::total_any(&base, &[spell.additional], &inc, (&only, &red));
    // CR 609.4b: other mana may pay for some of it.
    let any = origin::top_permit::how(cx, seat, (slot, face))?;
    a.set_total(
        t,
        admit::spell_to_be(cx, seat, (slot, card, face), down) | any.admit(),
    );
    Ok(grants)
}

/// The object in `slot`.
fn at<G: GameStore>(g: &mut G, slot: u16) -> ObjRef {
    let s = g.regions().slots.get(usize::from(slot));
    let incarnation = s.map_or(0, |s| s.incarnation);
    ObjRef { slot, incarnation }
}
