//! `gx-core::control::activate::question`: a seat's mana abilities, and an activation's own cost,
//! read into a question for the payment judge (CR 602.2b, 605.3a, 118.3).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::op::Opcode;
use gx_prog::spell::{Ability, Leg, Timing, leg};
use gx_prog::spell_legs;
use gx_state::event::{EventKind, mana as unit};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;
use gx_view::derive::Buffer;

use super::super::question::{Asked, Skip, condition, how, left, passive};
use super::costs::{self, pick, tap};
use super::potential::{chosen_ty, each as units, yield_chosen};
use super::{Ctx, FrameRef, GameStore, StepError};
use super::{ability_of, each, flag, flex, frame_ability, mana_mask, try_ready};
use crate::judge::{How, OBJS, Take, Use, Yield};
use crate::mana;

/// The own cost of the activation in frame `f`, at its mana window: nothing of it is paid yet.
pub(in crate::control) fn window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    a: &mut Asked,
) -> Result<(), Skip> {
    let ab = frame_ability(cx, f).ok_or(Skip::Frame)?;
    let flags = cx.read(f.at as usize + super::FLAGS, 1) as u8;
    if ab.mana || flags & flag::COST_ONLY != 0 {
        return Err(Skip::Frame);
    }
    let who = costs::who(cx, f, &ab);
    own(cx, who, &ab, a)
}

/// What the cost of `ab` takes besides mana.
fn own<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: pick::Who,
    ab: &Ability<'_>,
    a: &mut Asked,
) -> Result<(), Skip> {
    let me = Take {
        from: 1 << a.obj(who.1)?,
        n: 1,
        how: How::Tap,
    };
    if ab.tap {
        a.add_own(me)?;
    }
    let s = cx.g.regions().slots.get(usize::from(who.1));
    let away = if s.is_some_and(|s| s.zone == zone::graveyard(usize::from(who.0))) {
        How::Yard
    } else {
        How::Exile
    };
    for l in ab.costs {
        match l.kind {
            leg::SACRIFICE_SELF => a.add_own(Take {
                how: How::Leave,
                ..me
            })?,
            spell_legs::MOVE_SELF | spell_legs::MOVE_SELF_EXILE => {
                a.add_own(Take { how: away, ..me })?
            }
            leg::LIFE => a.owes_life(l.n),
            _ if passive(l) => {}
            k => {
                let how = how(k).ok_or(Skip::Leg(k))?;
                let t = take(cx, who, l, how, a)?;
                a.add_own(t)?;
            }
        }
    }
    Ok(())
}

/// The objects leg `l` may take.
fn take<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: pick::Who,
    l: &Leg,
    how: How,
    a: &mut Asked,
) -> Result<Take, Skip> {
    let (mut from, mut room) = (0u32, Ok(()));
    pick::each_unordered(cx, l, who, |slot| {
        match a.obj(slot) {
            Ok(i) => from |= 1 << i,
            Err(e) => room = Err(e),
        }
        room.is_ok()
    });
    room?;
    Ok(Take {
        from,
        n: u8::try_from(l.n).map_err(|_| Skip::Room)?,
        how,
    })
}

/// The mana abilities `seat` can activate now.
pub(in crate::control) fn sources<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    a: &mut Asked,
) -> Result<(), Skip> {
    // CR 106.12b, 614.1a: a replacement of the mana could take it away.
    if tap::watched(cx, EventKind::AddMana) {
        return Err(Skip::Replaced);
    }
    if super::potential::manatrig::adds_on_tap(cx, seat)? {
        a.left |= left::TRIGGER;
    }
    let mut skip = Ok(());
    each(cx, seat, true, |cx, slot| {
        let mut want = mana_mask(cx, slot)?;
        while want != 0 && skip.is_ok() {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let prog = cx.env.derive.prog;
            if let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) {
                skip = source(cx, (seat, slot, i), &ab, a);
            }
        }
        Ok(skip.is_ok())
    })?;
    skip
}

/// Whether `ab` can be activated only with priority: as a sorcery or as an instant (CR 602.5d,
/// 602.5e). Who pays a cost has none (CR 601.2g, 605.3a) and gets none while paying, so it is no
/// use now or later, though a question asked before the play begins would find it ready.
fn barred(ab: &Ability<'_>) -> bool {
    // Engine point (wrong): an ability activated only as an instant counts in a payment.
    let instant = costs::instant_only(ab) && !gx_state::mutant::on("judge-instant-only-pays");
    instant || ab.effect.timing != Timing::Instant
}

/// Whether `ab` of the object in `slot` can be activated now by a cost the judge holds; what could
/// still help when it cannot is noted.
fn now<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    a: &mut Asked,
) -> Result<bool, Skip> {
    if barred(ab) {
        return Ok(false);
    }
    let costly = ab.cost != [0; 8] || flex::any(ab);
    // Without its mana and the parts of its cost that could be payable later.
    let bare = Ability {
        cost: [0; 8],
        costs: &[],
        ..*ab
    };
    if !try_ready(cx, seat, slot, if costly { &bare } else { ab }, true)? {
        // An untap cost can be paid once the source is tapped (CR 107.6).
        let off = |l: &Leg| condition(l.kind) || l.kind == spell_legs::UNTAP_SELF;
        a.conditions.1 |= ab.costs.iter().any(off);
        // What the payment could still make payable. `finish` knows whether anything fills the
        // graveyard; energy comes from no mana ability the question holds.
        let yard = |k: u8| {
            how(k) == Some(How::Yard)
                || matches!(k, spell_legs::FORAGE | spell_legs::COLLECT_EVIDENCE)
        };
        let known = |l: &Leg| {
            let own = [
                leg::LIFE,
                leg::SACRIFICE_SELF,
                spell_legs::MOVE_SELF,
                spell_legs::MOVE_SELF_EXILE,
                spell_legs::UNTAP_SELF,
                spell_legs::PAY_ENERGY,
            ];
            how(l.kind).is_some() || passive(l) || yard(l.kind) || own.contains(&l.kind)
        };
        let fed = ab.costs.iter().any(|l| yard(l.kind));
        let other = !ab.costs.iter().all(known);
        if (fed || other) && try_ready(cx, seat, slot, &bare, true)? {
            a.unfed |= fed;
            a.left |= if other { left::LEG } else { 0 };
        }
        return Ok(false);
    }
    if costly {
        a.left |= left::COSTS_MANA;
        return Ok(false);
    }
    // Counters put on could pay for another ability, and an effect could read any.
    let counted = |k| ab.costs.iter().any(|l| l.kind == k);
    if counted(leg::ADD_COUNTERS_SELF)
        || counted(leg::REMOVE_COUNTERS_SELF) && gx_view::ce::count(&cx.d.view()) != 0
    {
        a.left |= left::OFF;
    }
    Ok(true)
}

/// Mana ability `ab`, number `i`, of the object in `slot`, if it can be activated.
fn source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, i): (u8, u16, u8),
    ab: &Ability<'_>,
    a: &mut Asked,
) -> Result<(), Skip> {
    if !ab.mana {
        return Ok(());
    }
    // Engine point (wrong): a source that taps others is left out, and nothing says so.
    if gx_state::mutant::on("judge-tapping-source-left-out")
        && ab.costs.iter().any(|l| l.kind == leg::TAP_UNTAPPED)
    {
        return Ok(());
    }
    if !now(cx, (seat, slot), ab, a)? {
        return Ok(());
    }
    let Some(add) = amount(cx, slot, ab)? else {
        a.left |= left::AMOUNT;
        return Ok(());
    };
    let who = (seat, slot, costs::removes_self(ab), None, None);
    let mut u = Use {
        obj: a.obj(slot)?,
        tag: i,
        tap: ab.tap,
        most: u8::from(ab.tap),
        add,
        ..Use::default()
    };
    let mut parts = 0;
    for l in ab.costs {
        match l.kind {
            leg::SACRIFICE_SELF | spell_legs::MOVE_SELF | spell_legs::MOVE_SELF_EXILE => {
                (u.leaves, u.most) = (true, 1);
            }
            leg::ONCE_PER_TURN | spell_legs::ONCE_EVER | spell_legs::MAX_PER_TURN => u.most = 1,
            leg::LIFE => u.life = u.life.saturating_add(l.n),
            // CR 602.5b: one that reads a tap could change with every tap.
            leg::REQUIRES_CONTROL if l.n & leg::SOURCE_MATCHES != 0 => return Err(Skip::Condition),
            k if condition(k) => a.conditions.0 = true,
            // Counters to put on or remove: with `{T}` it is one activation all the same.
            leg::ADD_COUNTERS_SELF | leg::REMOVE_COUNTERS_SELF if ab.tap => {}
            k => {
                let (Some(how), Some(t)) = (how(k), u.takes.get_mut(parts)) else {
                    a.left |= left::LEG;
                    return Ok(());
                };
                // What is returned to the hand could be discarded there.
                if k == leg::MOVE {
                    a.left |= left::LEG;
                }
                *t = take(cx, who, l, how, a)?;
                parts += 1;
            }
        }
    }
    if u.most == 0 {
        u.most = times(&u, a);
    }
    if u.most == 0 {
        a.left |= left::LEG;
        return Ok(());
    }
    a.add_use(u)
}

/// How often what `u` takes and the life let it be activated; 0 when neither limits it.
fn times(u: &Use, a: &Asked) -> u8 {
    let by = |have: u32, need: u32| have.checked_div(need).map(|n| n.clamp(1, 255) as u8);
    let life = by(a.question().life, u32::from(u.life));
    let takes = u.takes.iter();
    // The payment can fill the graveyard: no limit the judge does not find itself.
    let have = |t: &Take| match t.how {
        How::Yard => OBJS as u32,
        _ => t.from.count_ones(),
    };
    let takes = takes.filter_map(|t| by(have(t), u32::from(t.n)));
    takes.chain(life).min().unwrap_or(0)
}

/// The mana one activation of `ab` adds; `None` when its amount is not a constant, or it does
/// something else that could help to pay.
fn amount<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
) -> Result<Option<Yield>, StepError> {
    let snow = mana::slot_is_snow(&*cx.d, slot);
    if let Some(e) = units::shape(ab, snow) {
        return Ok(Some(Yield {
            key: e.key,
            mask: e.mask,
            n: e.n,
            ..Yield::default()
        }));
    }
    let src = (chosen_ty(cx, slot), snow);
    let mut cells = [0u32; unit::CELLS];
    for &op in ab.effect.ops {
        let harmless = [Opcode::Ret, Opcode::DealDamage, Opcode::LoseLife];
        match yield_chosen(op, ab.effect.consts, src) {
            Some(w) => mana::merge(&mut cells, w),
            None if harmless.iter().any(|&o| op.is(o)) => {}
            None => return Ok(None),
        }
    }
    let [a, b, rest @ ..] = cells;
    let whole = a != 0 && rest.iter().all(|&c| c == 0);
    Ok(whole.then_some(Yield {
        words: [a, b],
        ..Yield::default()
    }))
}
