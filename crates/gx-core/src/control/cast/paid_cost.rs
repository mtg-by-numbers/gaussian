//! `gx-core::control::cast::paid_cost`: records a spell's `RECORD_PAID`
//! additional-cost object property or pre-move filter match (`spell_legs::MATCHES`)
//! into `cast_x` (`StackWord` pool `X`, CR 400.7j, 608.2h).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::spell::Leg;
use gx_prog::spell_legs;
use gx_state::event::emit::stack_word;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use super::super::{Ctx, GameStore, StepError};

/// Whether the object in `si` passes `filter` for `seat` and the source `o`
/// before it is paid (0 or 1; CR 400.7j, 608.2h).
pub(in crate::control) fn paid_matches<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
    filter: &pf::Filter,
    si: usize,
) -> u32 {
    let Some(inc) = cx.g.regions().slots.get(si).map(|s| s.incarnation) else {
        return 0;
    };
    let paid = ObjRef {
        slot: si as u16,
        incarnation: inc,
    };
    let v = cx.d.view();
    let Some(e) = chars::get(&v, si) else {
        return 0;
    };
    let r = cx.g.regions();
    let mut cand = chars::candidate(
        cx.env.derive.prog,
        &e,
        paid.to_u32(),
        filter,
        r.slots.get(si),
    );
    crate::facts::fill_turn_history(&mut cand, filter, &r, si);
    let mut fx = FilterCx {
        controller: seat,
        source: o.to_u32(),
        protector: crate::chosen::protector_cx(cx.g, filter, o.to_u32()),
        ..FilterCx::default()
    };
    crate::chosen::fill_resolving(cx.g, filter, &mut fx, 0);
    let r = cx.g.regions();
    cand.defender = crate::control::combat::defender_code(&r, &v, si, seat, filter);
    cand.blocked_by = crate::control::combat::blocked_by_bits(&r, filter, paid.to_u32(), &fx, 0);
    u32::from(pf::test(filter, &cand, &fx))
}

fn paid_number<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    si: usize,
    code: u8,
) -> u32 {
    let v = cx.d.view();
    let n = match code {
        pf::prop::TOUGHNESS => chars::toughness(&v, si).unwrap_or(0),
        pf::prop::MANA_VALUE => chars::get(&v, si).map_or(0, |e| {
            i16::try_from(u32::from(e.mana_value)).unwrap_or(i16::MAX)
        }),
        _ => chars::power(&v, si).unwrap_or(0),
    };
    u32::from(u16::try_from(n.max(0)).unwrap_or(0))
}

/// Writes a matching `RECORD_PAID` record's pre-move property or filter-match
/// (`0`/`1`) into `o`'s `cast_x` inside the cast's undo mark (CR 400.7j, 608.2h).
pub(super) fn record<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
    l: &Leg,
    si: usize,
) -> Result<(), StepError> {
    let Some((card, face)) =
        cx.g.regions()
            .slots
            .get(usize::from(o.slot))
            .map(|s| (s.card, s.face))
    else {
        return Ok(());
    };
    let Some(rec) = cx
        .env
        .derive
        .prog
        .casting(card, face)
        .iter()
        .find(|c| {
            c.flags == 0
                && c.alt.kind == spell_legs::RECORD_PAID
                && c.alt.n >> 8 == u16::from(l.kind)
        })
        .copied()
    else {
        return Ok(());
    };
    cx.pull(ViewId::Chars)?;
    let code = (rec.alt.n & 0xFF) as u8;
    let x = if code == spell_legs::MATCHES {
        paid_matches(cx, o, seat, &rec.alt.filter, si)
    } else {
        paid_number(cx, si, code)
    };
    let b = cx.batch()?;
    let ev = Event::new(K::StackWord, b)
        .with_a(o.to_u32())
        .with_b(x)
        .with_c(stack_word::c(stack_word::X, 0, 1));
    cx.emit_with(&ev, &[])?;
    super::paid_object::write(cx, o, si)
}
