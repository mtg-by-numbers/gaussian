//! `gx-core::control::cast::paid_cost`: records what a spell's `RECORD_PAID` records ask of the
//! object its additional cost takes, a number of it or whether it passes a filter
//! (`spell_legs::MATCHES`), as the object is paid (CR 400.7j, 608.2h): the first into `cast_x`
//! (`StackWord` pool `X`), a second number into word 0 of the choice run (pool `CHOICES`).
//!
//! A number keeps its sign ([`number`]): a comparison takes a power below 0 as it is, and only the
//! effect that does something so many times takes it as 0 (CR 107.1b). [`recorded_x`] reads it back.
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
use gx_state::store::d01_store_identity_zones::Slot;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, ViewId};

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

/// The characteristic `code` (a `prop` code) of the object in `si`, as `chars` has it now: layer 7's
/// number with its sign, 0 where there is no such object (CR 107.1b, 208.5, 608.2h).
pub(in crate::control) fn number<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    si: usize,
    code: u8,
) -> i16 {
    let v = cx.d.view();
    let n = match code {
        pf::prop::TOUGHNESS => chars::toughness(&v, si).unwrap_or(0),
        pf::prop::MANA_VALUE => chars::get(&v, si).map_or(0, |e| {
            i16::try_from(u32::from(e.mana_value)).unwrap_or(i16::MAX)
        }),
        pf::prop::STATION_POWER => {
            crate::control::player_rules::station_power(cx.env.derive.prog, &*cx.g, &v, si)
        }
        _ => chars::power(&v, si).unwrap_or(0),
    };
    // Engine point (CR 107.1b): wrong, a number below 0 is recorded as 0.
    if gx_state::mutant::on("paid-number-below-zero-is-zero") {
        return n.max(0);
    }
    n
}

/// `n` as word X of a stack object holds it, which is 16 bits wide.
pub(crate) const fn x_word(n: i16) -> u16 {
    n.cast_unsigned()
}

/// Word X of stack object `s`, a spell or an activated ability: the number it announced, 0 or more (CR
/// 107.3a), or the one a cost recorded of the object it took, which may be below 0 ([`x_word`]; CR
/// 107.1b, 400.7j). None is both. An ability announces no X above 255 (`activate::xcost`), a spell that
/// records says so in its casting records.
pub(crate) fn recorded_x(prog: &dyn Program, s: &Slot) -> i32 {
    let signed = s.cast_x.cast_signed();
    let recorded = || {
        s.stack_source != 0
            || (prog.casting(s.card, s.face).iter())
                .any(|c| c.flags == 0 && c.alt.kind == spell_legs::RECORD_PAID)
    };
    // Engine point (CR 107.1b): wrong, a number below 0 is read as a very great one.
    let great = gx_state::mutant::on("paid-number-below-zero-is-great");
    if signed < 0 && !great && recorded() {
        i32::from(signed)
    } else {
        i32::from(s.cast_x)
    }
}

/// [`recorded_x`] as a number of things, and as every player sees it: one below 0 is 0 (CR 107.1b).
/// With no program at hand, a word that only a number below 0 fills is 0 too.
pub fn shown_x(prog: Option<&dyn Program>, s: &Slot) -> u16 {
    let x = prog.map_or(i32::from(s.cast_x.cast_signed()), |p| recorded_x(p, s));
    x.max(0) as u16
}

/// Writes the pre-move property or filter match (`0`/`1`) that each matching `RECORD_PAID` record
/// asks for onto `o`, inside the cast's undo mark: the first into its `cast_x`, a second number into
/// word 0 of its choice run (CR 400.7j, 608.2h).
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
    let prog = cx.env.derive.prog;
    let named = prog.casting(card, face).iter().filter(|c| {
        c.flags == 0 && c.alt.kind == spell_legs::RECORD_PAID && c.alt.n >> 8 == u16::from(l.kind)
    });
    let mut any = false;
    for rec in named {
        cx.pull(ViewId::Chars)?;
        let code = (rec.alt.n & 0xFF) as u8;
        let second = code & spell_legs::SECOND != 0;
        let (word, x) = if code == spell_legs::OBJECT {
            // Engine point (CR 400.7j, 608.2h): wrong, the paid object is not recorded on the spell.
            if gx_state::mutant::on("spell-paid-object-unrecorded") {
                continue;
            }
            let Some(incarnation) = cx.g.regions().slots.get(si).map(|s| s.incarnation) else {
                continue;
            };
            let paid = ObjRef {
                slot: si as u16,
                incarnation,
            };
            (stack_word::CHOICES, paid.to_u32())
        } else {
            let n = if code == spell_legs::MATCHES {
                paid_matches(cx, o, seat, &rec.alt.filter, si) as i16
            } else {
                number(cx, si, code & !spell_legs::SECOND)
            };
            // The first number is X, a second one word 0 of the choice run, as an ability's are.
            // Engine point (CR 400.7j): wrong, the second is not written.
            if second && gx_state::mutant::on("spell-second-number-unwritten") {
                continue;
            }
            if second {
                (stack_word::CHOICES, i32::from(n).cast_unsigned())
            } else {
                (stack_word::X, u32::from(x_word(n)))
            }
        };
        let b = cx.batch()?;
        let ev = Event::new(K::StackWord, b)
            .with_a(o.to_u32())
            .with_b(x)
            .with_c(stack_word::c(word, 0, 1));
        cx.emit_with(&ev, &[])?;
        any = true;
    }
    if any {
        super::paid_object::write(cx, o, si)?;
    }
    Ok(())
}
