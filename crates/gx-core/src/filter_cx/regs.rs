//! Routine registers a filter at a routine site reads (CR 608.2h: "the
//! answer is determined only once, when the effect is applied"). The routine
//! computed each value into a register before its op; the filter's operand
//! names that register ([`kind::REG`]), and the site copies it into the
//! context here: operand slot 0 into [`FilterCx::x`], slot 1 into
//! [`FilterCx::x1`].

use gx_prog::filter::operand::kind;
use gx_prog::filter::{Filter, FilterCx, X_DEAD, needs};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use crate::control::{Ctx, FrameKind, GameStore};

/// Fills the register values `f` reads into `fx` from register values `regs`
/// whose bit `i` of `dead` is set when register `i` is dead (CR 608.2b). A
/// dead register is information that does not exist, so its atom fails: it
/// reads [`X_DEAD`], never "holds". A live value is clamped inside `i16`
/// above [`X_DEAD`].
#[inline]
pub(crate) fn fill(fx: &mut FilterCx, f: &Filter, regs: &[u32], dead: u8) {
    if f.needs & needs::OPERANDS == 0 {
        return;
    }
    for (i, o) in f.ops.iter().take(usize::from(f.ops_n)).enumerate() {
        if o.kind != kind::REG {
            continue;
        }
        let v = match regs.get(usize::from(o.reg)) {
            Some(&r) if dead.checked_shr(u32::from(o.reg)).unwrap_or(0) & 1 == 0 => {
                (r as i32).clamp(i32::from(X_DEAD) + 1, i32::from(i16::MAX)) as i16
            }
            _ => X_DEAD,
        };
        if i == 0 {
            fx.x = v;
        } else {
            fx.x1 = v;
        }
    }
}

/// [`fill`] at a `Choose` frame `at`, from the registers of the `Resolve`
/// frame it was posed for (a choice or a search the routine suspended at).
pub(crate) fn fill_frame<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    fx: &mut FilterCx,
    f: &Filter,
    dest: u16,
) {
    if f.needs & needs::TARGETS != 0 {
        // CR 608.2b, 115.3: the targets of the stack object the routine
        // resolves, for a set that excludes one.
        if let Some(d) = cx.frame(dest).filter(|d| d.kind == FrameKind::Resolve) {
            let at = usize::from(d.at);
            let q = cx.read(
                at + core::mem::offset_of!(gx_state::store::d04_control_stack::FrameResolve, obj),
                4,
            ) as u32;
            super::targets::fill_resolving(cx.g, &*cx.d, f, fx, q);
        }
    }
    if f.reads_event_player()
        && let Some(d) = cx.frame(dest).filter(|d| d.kind == FrameKind::Resolve)
    {
        let q = cx.read(
            usize::from(d.at)
                + core::mem::offset_of!(gx_state::store::d04_control_stack::FrameResolve, obj),
            4,
        ) as u32;
        fill_event(cx.g, fx, q);
    }
    if f.held_register().is_some()
        && let Some(d) = cx.frame(dest).filter(|d| d.kind == FrameKind::Resolve)
    {
        // CR 608.2c: the object the routine holds, for a pick or a search it posed.
        let regs = crate::control::resolve::load_regs(cx, usize::from(d.at));
        let (v, prog) = (gx_view::derive::Buffer::view(cx.d), cx.env.derive.prog);
        super::event_ref::fill_held(cx.g, (&v, prog), f, fx, (&regs.r, regs.dead, None));
    }
    if f.needs & needs::OPERANDS == 0 || gx_state::mutant::on("fill-frame-skips-registers") {
        return;
    }
    // Only a routine poses these choices; with no frame to read, every
    // register is dead and the atoms fail.
    let Some(d) = cx.frame(dest).filter(|d| d.kind == FrameKind::Resolve) else {
        return fill(fx, f, &[], u8::MAX);
    };
    let regs = crate::control::resolve::load_regs(cx, usize::from(d.at));
    fill(fx, f, &regs.r, regs.dead);
}

/// Fills the triggering event's seat and object into `fx` for the trigger on
/// the stack at `q`, for a pick a routine poses (CR 603.2, 608.2h): the object
/// is its event group's first member, as `Exec::fill_event` reads it for a
/// routine's own filters. A stack object with no group leaves the object unset.
fn fill_event<G: GameStore>(g: &mut G, fx: &mut FilterCx, q: u32) {
    fx.event_player = crate::trigger::player::event_seat(g, q);
    // Scoped wrong engine (CR 603.2, 608.2h): no object, so every candidate is "other".
    if !gx_state::mutant::on("event-object-unread-pick") {
        fx.event_object = event_object(g, q, false);
    }
}

/// The object of the event group of the trigger on the stack at `q` ([`held::group_object`]), 0 for none.
///
/// [`held::group_object`]: crate::trigger::held::group_object
pub(super) fn event_object<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    q: u32,
    departed: bool,
) -> u32 {
    let r = g.regions();
    gx_state::store::resolve(r.slots, gx_state::store::ObjRef::from_u32(q))
        .and_then(|si| gx_state::event::emit::ability_group(r.slots, r.choices, usize::from(si)))
        .and_then(|(at, _)| crate::trigger::held::group_object(r.targets, at, departed))
        .and_then(|first| crate::exec::Exec::group_member_at(g, first))
        .map_or(0, |o| o.to_u32())
}
